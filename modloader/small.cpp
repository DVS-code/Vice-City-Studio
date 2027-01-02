// Vice City Studio: small rebuilt files, and which handles are of rebuilt files.
//
// A small rebuilt file (third_party/vicerpf/core/src/thin.rs) is a sparse file of the full size, whose holes stand for
// stretches of the game's own file; its stream `vcsmap` says which. The game's size queries, seeks and handles of it are
// the file's own; only reads are changed here, at NtReadFile, where ReadFile, ReadFileEx and the ports' DirectStorage reads
// all end. A read within one stretch goes to the game's file as it is, asynchronous too; one across two is put together
// from both before it returns. Stretches are whole 4 KiB pages at the same place in a page, so unbuffered reads stay aligned.
//
// Handles are followed from NtCreateFile (ReOpenFile ends there too, with the first handle as its folder) to NtClose.
// Nothing here waits for another thread: a handle's record stays in its list for good, and is used again for another.
#include "small.h"
#include <winternl.h>
#include <ioringapi.h>
#include <intrin.h>
#include <algorithm>
#include <atomic>
#include <cstring>
#include <mutex>
#include <vector>

namespace vcs {

struct Range { unsigned long long at, from, len; };

struct Rebuilt {
    std::wstring file, rel, nt;  // on the PC; below the game folder; as Windows names it inside
    int id = 0;
    bool small = false, bad = false;
    unsigned long long len = 0, gameLen = 0, gameTime = 0;
    std::vector<Range> ranges;
    std::wstring game;                     // the game's own file
    HANDLE own = nullptr, gameH = nullptr;  // for the reads put together here, and those of I/O rings
    HANDLE gameDirect = nullptr;            // the same, unbuffered
};

namespace {

using Status = LONG;
const Status kPending = 0x103, kEof = static_cast<Status>(0xC0000011), kNotSupported = static_cast<Status>(0xC00000BB), kNotFound = static_cast<Status>(0xC0000225);

struct Iosb { union { Status status; void* p; }; ULONG_PTR info; };
struct Completion { HANDLE port; void* key; };
using ApcFn = void(NTAPI*)(void*, void*, ULONG);

using CreateFn = Status(NTAPI*)(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, Iosb*, PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, PVOID, ULONG);
using OpenFn = Status(NTAPI*)(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, Iosb*, ULONG, ULONG);
using ReadFn = Status(NTAPI*)(HANDLE, HANDLE, PVOID, PVOID, Iosb*, PVOID, ULONG, PLARGE_INTEGER, PULONG);
using CloseFn = Status(NTAPI*)(HANDLE);
using DupFn = Status(NTAPI*)(HANDLE, HANDLE, HANDLE, PHANDLE, ACCESS_MASK, ULONG, ULONG);
using InfoFn = Status(NTAPI*)(HANDLE, Iosb*, PVOID, ULONG, ULONG);
using SectionFn = Status(NTAPI*)(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PLARGE_INTEGER, ULONG, ULONG, HANDLE);
using SectionExFn = Status(NTAPI*)(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PLARGE_INTEGER, ULONG, ULONG, HANDLE, PVOID, ULONG);
using RingFn = Status(NTAPI*)(PVOID, PVOID, PVOID, PVOID, PVOID);
using CancelExFn = Status(NTAPI*)(HANDLE, Iosb*, Iosb*);
using CancelFn = Status(NTAPI*)(HANDLE, Iosb*);
using PostFn = Status(NTAPI*)(HANDLE, PVOID, PVOID, Status, ULONG_PTR);
using ApcQueueFn = Status(NTAPI*)(HANDLE, PVOID, PVOID, PVOID, PVOID);

CreateFn g_create = nullptr;
OpenFn g_open = nullptr;
ReadFn g_read = nullptr, g_scatter = nullptr;
CloseFn g_close = nullptr;
DupFn g_dup = nullptr;
InfoFn g_setInfo = nullptr, g_query = nullptr;
SectionFn g_section = nullptr;
SectionExFn g_sectionEx = nullptr;
RingFn g_ring = nullptr;
CancelExFn g_cancelEx = nullptr;
CancelFn g_cancel = nullptr;
PostFn g_post = nullptr;
ApcQueueFn g_queueApc = nullptr;

std::vector<Rebuilt*> g_files;  // filled before the hooks go in
std::atomic<bool> g_said{false};
bool g_served = false;  // every hook small files need is in

// What an opened file has, which Windows keeps once for a handle and all its duplicates: a completion port set through one of them is
// the port of all. `twin`: the game's file opened alike, for asynchronous reads of a small one.
struct Shared {
    HANDLE twin = nullptr, port = nullptr;
    void* key = nullptr;
    bool async = false, direct = false, quiet = false;  // direct: unbuffered; quiet: no completion is posted for a read done at once
    int handles = 0;                    // with g_openLock
    Shared* next = nullptr;             // in g_spare, once no handle is left
};
// A handle of a rebuilt file.
struct Open {
    std::atomic<HANDLE> h{nullptr};
    Rebuilt* f = nullptr;
    Shared* of = nullptr;
    Open* next = nullptr;
};
Shared* g_spare = nullptr;
const size_t kBuckets = 4096;
std::atomic<Open*> g_opens[kBuckets];
std::mutex g_openLock;

std::atomic<Open*>& bucket(HANDLE h) { return g_opens[(reinterpret_cast<uintptr_t>(h) >> 2) % kBuckets]; }

Open* find(HANDLE h) {
    if (!h) return nullptr;
    for (Open* o = bucket(h).load(std::memory_order_acquire); o; o = o->next)
        if (o->h.load(std::memory_order_acquire) == h) return o;
    return nullptr;
}

UNICODE_STRING text(const std::wstring& s) {
    UNICODE_STRING u;
    u.Buffer = const_cast<PWSTR>(s.c_str());
    u.Length = u.MaximumLength = static_cast<USHORT>(s.size() * sizeof(wchar_t));
    return u;
}

std::wstring ntPath(const std::wstring& path) {
    const std::wstring sep(1, static_cast<wchar_t>(0x5C));
    std::wstring p = path;
    std::replace(p.begin(), p.end(), L'/', sep[0]);
    if (p.compare(0, 4, sep + sep + L"?" + sep) == 0) p = p.substr(4);
    else if (p.compare(0, 2, sep + sep) == 0) p = L"UNC" + p.substr(1);
    return sep + L"??" + sep + p;
}

// Opens a file for asynchronous reads past the hooks; `extra`: more create options.
HANDLE openPast(const std::wstring& path, ULONG extra) {
    std::wstring nt = ntPath(path);
    UNICODE_STRING name = text(nt);
    OBJECT_ATTRIBUTES oa;
    InitializeObjectAttributes(&oa, &name, 0x40, nullptr, nullptr);  // case-insensitive
    Iosb io{};
    HANDLE h = nullptr;
    Status s = g_create(&h, GENERIC_READ | SYNCHRONIZE, &oa, &io, nullptr, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 1, 0x40 | extra, nullptr, 0);
    return s >= 0 ? h : nullptr;
}

// Puts a handle into the list; `of` counts it already. With g_openLock.
void note(HANDLE h, Rebuilt* f, Shared* of) {
    auto& b = bucket(h);
    Open* o = b.load();
    while (o && o->h.load()) o = o->next;
    bool fresh = !o;
    if (fresh) o = new Open();
    o->f = f;
    o->of = of;
    o->h.store(h, std::memory_order_release);
    if (fresh) {
        o->next = b.load();
        b.store(o, std::memory_order_release);
    }
}

// Follows `h`, a handle of `f`; `like`: the one it is a duplicate of.
void attach(HANDLE h, Rebuilt* f, const Open* like = nullptr) {
    if (!h || h == INVALID_HANDLE_VALUE || find(h)) return;
    HANDLE twin = nullptr;
    bool async = false, direct = false;
    if (!like) {
        ULONG mode = 0;
        Iosb io{};
        if (g_query(h, &io, &mode, sizeof mode, 16) < 0) return;  // FileModeInformation
        async = !(mode & 0x30);
        direct = mode & 0x8;
        if (f->small && async) {
            twin = openPast(f->game, mode & 0x8);  // unbuffered as `h` is
            if (!twin && !g_said.exchange(true)) vcsLog(L"%s did not open beside %s: its reads are done one at a time", f->game.c_str(), f->file.c_str());
        }
    }
    std::lock_guard<std::mutex> lock(g_openLock);
    Shared* of = like ? like->of : g_spare;
    if (like && !of->handles) return;  // closed meanwhile
    if (!like) {
        if (of) g_spare = of->next;
        else of = new Shared();
        of->twin = twin;
        of->port = nullptr;
        of->key = nullptr;
        of->async = async;
        of->direct = direct;
        of->quiet = false;
        of->handles = 0;
    }
    of->handles++;
    note(h, f, of);
}

bool sameText(const UNICODE_STRING* a, const std::wstring& b) {
    return a->Length == b.size() * sizeof(wchar_t) && _wcsnicmp(a->Buffer, b.c_str(), b.size()) == 0;
}

// A file was opened: is it a rebuilt one, or a handle of one opened again?
void opened(HANDLE h, const OBJECT_ATTRIBUTES* oa) {
    if (!oa) return;
    const UNICODE_STRING* n = oa->ObjectName;
    if (oa->RootDirectory) {
        if (!n || !n->Length)
            if (Open* o = find(oa->RootDirectory)) attach(h, o->f);
        return;
    }
    if (!n || !n->Length) return;
    for (Rebuilt* f : g_files)
        if (sameText(n, f->nt)) return attach(h, f);
}

Status NTAPI hkCreate(PHANDLE h, ACCESS_MASK access, POBJECT_ATTRIBUTES oa, Iosb* io, PLARGE_INTEGER size, ULONG attrs, ULONG share, ULONG disp, ULONG opts, PVOID ea, ULONG eaLen) {
    Status s = g_create(h, access, oa, io, size, attrs, share, disp, opts, ea, eaLen);
    if (s >= 0 && h) opened(*h, oa);
    return s;
}

Status NTAPI hkOpen(PHANDLE h, ACCESS_MASK access, POBJECT_ATTRIBUTES oa, Iosb* io, ULONG share, ULONG opts) {
    Status s = g_open(h, access, oa, io, share, opts);
    if (s >= 0 && h) opened(*h, oa);
    return s;
}

// One handle fewer: if it was the last of its opened file, gives back what was opened for it. With g_openLock.
struct Left { HANDLE twin = nullptr, port = nullptr; };
Left fewer(Shared* of) {
    Left l;
    if (!--of->handles) {
        l = {of->twin, of->port};
        of->twin = of->port = nullptr;
        of->next = g_spare;
        g_spare = of;
    }
    return l;
}
// Forgets `h`; what it gives back is to be closed once `h` is.
Left forget(HANDLE h) {
    Left l;
    if (!find(h)) return l;
    std::lock_guard<std::mutex> lock(g_openLock);
    if (Open* o = find(h)) {
        o->h.store(nullptr, std::memory_order_release);
        l = fewer(o->of);
    }
    return l;
}
void drop(const Left& l) {
    if (l.twin) g_close(l.twin);
    if (l.port) g_close(l.port);
}

Status NTAPI hkClose(HANDLE h) {
    Left l = forget(h);
    Status s = g_close(h);
    drop(l);
    return s;
}

Status NTAPI hkDup(HANDLE from, HANDLE h, HANDLE to, PHANDLE out, ACCESS_MASK access, ULONG attrs, ULONG opts) {
    Open* o = find(h);
    bool here = o && GetProcessId(from) == GetCurrentProcessId();
    Rebuilt* f = here ? o->f : nullptr;
    bool there = here && to && GetProcessId(to) == GetCurrentProcessId();
    if (!here || !(opts & DUPLICATE_CLOSE_SOURCE)) {
        Status s = g_dup(from, h, to, out, access, attrs, opts);
        if (s >= 0 && there && out) attach(*out, f, o);
        return s;
    }
    // the source is closed, and Windows may give the new handle its number: the record goes from one to the other, and what was opened for
    // it stays open
    Shared* of = nullptr;
    {
        std::lock_guard<std::mutex> lock(g_openLock);
        if ((o = find(h)) != nullptr) {
            f = o->f;
            of = o->of;
            o->h.store(nullptr, std::memory_order_release);
        }
    }
    Status s = g_dup(from, h, to, out, access, attrs, opts);
    if (!of) return s;
    Left l;
    {
        std::lock_guard<std::mutex> lock(g_openLock);
        if (s >= 0 && there && out && *out && !find(*out)) note(*out, f, of);
        else l = fewer(of);
    }
    drop(l);
    return s;
}

// The completion port of a small file's handle is its twin's too, so a read of the game's file is reported as one of `h`.
Status NTAPI hkSetInfo(HANDLE h, Iosb* io, PVOID info, ULONG n, ULONG what) {
    Status s = g_setInfo(h, io, info, n, what);
    if (s < 0 || (what != 30 && what != 61 && what != 41)) return s;
    Open* o = find(h);
    if (!o || !o->f->small) return s;
    Shared* of = o->of;
    Iosb mine{};
    if (of->twin) g_setInfo(of->twin, &mine, info, n, what);
    if (what == 41) {
        if (n >= 4 && (*static_cast<ULONG*>(info) & 1)) of->quiet = true;
    } else if (n >= sizeof(Completion)) {
        auto c = static_cast<Completion*>(info);
        HANDLE port = nullptr, old = of->port;
        if (c->port) g_dup(GetCurrentProcess(), c->port, GetCurrentProcess(), &port, 0, 0, DUPLICATE_SAME_ACCESS);
        of->key = c->key;
        of->port = port;
        if (old) g_close(old);
    }
    return s;
}

// The range that holds `at`, or the first after it.
const Range* rangeAt(const Rebuilt* f, unsigned long long at) {
    auto r = std::partition_point(f->ranges.begin(), f->ranges.end(), [&](const Range& x) { return x.at + x.len <= at; });
    return r == f->ranges.end() ? nullptr : &*r;
}

// Reads now, from a file opened here.
Status readNow(HANDLE file, HANDLE ev, unsigned long long at, char* to, ULONG n, ULONG& got) {
    Iosb io{};
    LARGE_INTEGER off;
    off.QuadPart = static_cast<LONGLONG>(at);
    got = 0;
    Status s = g_read(file, ev, nullptr, nullptr, &io, to, n, &off, nullptr);
    if (s == kPending) {
        WaitForSingleObject(ev, INFINITE);
        s = io.status;
    }
    if (s >= 0) got = static_cast<ULONG>(io.info);
    return s;
}

// `n` bytes at `at` of a small file, all of them there.
Status gather(const Rebuilt* f, HANDLE ev, unsigned long long at, char* to, ULONG n) {
    while (n) {
        const Range* r = rangeAt(f, at);
        bool game = r && r->at <= at;
        unsigned long long part = n;
        if (r) part = (std::min)(part, game ? r->at + r->len - at : r->at - at);
        ULONG got = 0;
        Status s = readNow(game ? f->gameH : f->own, ev, game ? r->from + (at - r->at) : at, to, static_cast<ULONG>(part), got);
        if (s < 0) return s;
        if (!got) return kEof;
        at += got;
        to += got;
        n -= got;
    }
    return 0;
}

// Says that a read of `h` is done, in every way Windows would.
Status finish(const Shared* of, HANDLE h, HANDLE ev, PVOID apc, PVOID ctx, Iosb* io, unsigned long long end, ULONG n) {
    io->info = n;
    std::atomic_thread_fence(std::memory_order_release);
    io->status = 0;
    if (!of->async) {
        Iosb mine{};
        LARGE_INTEGER pos;
        pos.QuadPart = static_cast<LONGLONG>(end);
        g_setInfo(h, &mine, &pos, sizeof pos, 14);  // FilePositionInformation
    }
    if (ev) SetEvent(ev);
    if (apc) {
        g_queueApc(GetCurrentThread(), apc, ctx, io, nullptr);
    } else if (of->port) {
        if (ctx && !of->quiet) g_post(of->port, of->key, ctx, 0, n);
    } else if (of->async && !ev) {
        // whoever reads this way waits for the handle itself, which only a read of its own signals
        alignas(4096) static char nowhere[4096];
        Iosb mine{};
        LARGE_INTEGER zero{};
        if (g_read(h, nullptr, nullptr, nullptr, &mine, nowhere, sizeof nowhere, &zero, nullptr) == kPending)
            while (*reinterpret_cast<volatile Status*>(&mine.status) == kPending) WaitForSingleObject(h, 100);
    }
    return 0;
}

unsigned long long placeOf(HANDLE h, const LARGE_INTEGER* at) {
    if (at && at->QuadPart >= 0) return static_cast<unsigned long long>(at->QuadPart);
    Iosb io{};
    LARGE_INTEGER pos{};
    g_query(h, &io, &pos, sizeof pos, 14);
    return static_cast<unsigned long long>(pos.QuadPart);
}

// Says that a read of a small file failed at once; the first few only.
void failed(const Rebuilt* f, unsigned long long at, ULONG n, Status s) {
    static std::atomic<int> said{0};
    if (said.fetch_add(1) < 20) vcsLog(L"read of %s 0x%llX +0x%lX FAILED: 0x%08lX", f->file.c_str(), at, n, static_cast<ULONG>(s));
}

Status NTAPI hkRead(HANDLE h, HANDLE ev, PVOID apc, PVOID ctx, Iosb* io, PVOID buf, ULONG n, PLARGE_INTEGER at, PULONG key) {
    Open* o = find(h);
    if (!o) return g_read(h, ev, apc, ctx, io, buf, n, at, key);
    Rebuilt* f = o->f;
    unsigned long long off = placeOf(h, at);
    vcsLogRead(f->id, f->file.c_str(), off, n);
    if (!f->small || off >= f->len || !n) return g_read(h, ev, apc, ctx, io, buf, n, at, key);
    ULONG want = static_cast<ULONG>((std::min)(static_cast<unsigned long long>(n), f->len - off));
    const Range* r = rangeAt(f, off);
    if (!r || r->at >= off + want) return g_read(h, ev, apc, ctx, io, buf, n, at, key);
    const Shared* of = o->of;
    if (of->twin && (ev || apc || of->port) && r->at <= off && off + n <= r->at + r->len) {
        LARGE_INTEGER there;
        there.QuadPart = static_cast<LONGLONG>(r->from + (off - r->at));
        Status s = g_read(of->twin, ev, apc, ctx, io, buf, n, &there, key);
        if (s < 0) failed(f, off, n, s);
        return s;
    }
    if (ev) ResetEvent(ev);
    HANDLE mine = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!mine) return static_cast<Status>(0xC000009A);  // insufficient resources
    Status s = gather(f, mine, off, static_cast<char*>(buf), want);
    CloseHandle(mine);
    if (s < 0) failed(f, off, n, s);
    return s < 0 ? s : finish(of, h, ev, apc, ctx, io, off + want, want);
}

// ReadFileScatter: a page to each place.
Status NTAPI hkScatter(HANDLE h, HANDLE ev, PVOID apc, PVOID ctx, Iosb* io, PVOID segments, ULONG n, PLARGE_INTEGER at, PULONG key) {
    Open* o = find(h);
    if (!o || !o->f->small) return g_scatter(h, ev, apc, ctx, io, segments, n, at, key);
    unsigned long long off = placeOf(h, at);
    if (off >= o->f->len) return g_scatter(h, ev, apc, ctx, io, segments, n, at, key);
    ULONG want = static_cast<ULONG>((std::min)(static_cast<unsigned long long>(n), o->f->len - off));
    vcsLogRead(o->f->id, o->f->file.c_str(), off, n);
    if (ev) ResetEvent(ev);
    HANDLE mine = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!mine) return static_cast<Status>(0xC000009A);
    Status s = 0;
    auto to = static_cast<FILE_SEGMENT_ELEMENT*>(segments);
    for (ULONG done = 0; s >= 0 && done < want; done += 4096, to++) s = gather(o->f, mine, off + done, static_cast<char*>(static_cast<void*>(to->Buffer)), (std::min)(want - done, 4096ul));
    CloseHandle(mine);
    if (s < 0) failed(o->f, off, n, s);
    return s < 0 ? s : finish(o->of, h, ev, apc, ctx, io, off + want, want);
}

// A small file can't be mapped into memory: its holes would be read as zeros. Refused, so that it shows here and not in the game.
bool refused(HANDLE file) {
    Open* o = find(file);
    if (!o || !o->f->small) return false;
    vcsLog(L"%s was to be mapped into memory, which a small file can't be: refused", o->f->file.c_str());
    return true;
}
Status NTAPI hkSection(PHANDLE out, ACCESS_MASK access, POBJECT_ATTRIBUTES oa, PLARGE_INTEGER size, ULONG prot, ULONG attrs, HANDLE file) {
    return refused(file) ? kNotSupported : g_section(out, access, oa, size, prot, attrs, file);
}
Status NTAPI hkSectionEx(PHANDLE out, ACCESS_MASK access, POBJECT_ATTRIBUTES oa, PLARGE_INTEGER size, ULONG prot, ULONG attrs, HANDLE file, PVOID more, ULONG count) {
    return refused(file) ? kNotSupported : g_sectionEx(out, access, oa, size, prot, attrs, file, more, count);
}

// I/O rings read past NtReadFile, so their reads are changed when they are put into the ring (BuildIoRing... of kernelbase). One within
// a stretch goes to the game's file, with a handle that stays open for good. One across two is put together here, into a file of our own which the ring then reads, so that it is still one operation
// with one completion.
using BuildReadFn = HRESULT(STDAPICALLTYPE*)(HIORING, IORING_HANDLE_REF, IORING_BUFFER_REF, UINT32, UINT64, UINT_PTR, IORING_SQE_FLAGS);
using BuildScatterFn = HRESULT(STDAPICALLTYPE*)(HIORING, IORING_HANDLE_REF, UINT32, FILE_SEGMENT_ELEMENT*, UINT32, UINT64, UINT_PTR, IORING_SQE_FLAGS);
using BuildFilesFn = HRESULT(STDAPICALLTYPE*)(HIORING, UINT32, HANDLE const*, UINT_PTR);
using CloseRingFn = HRESULT(STDAPICALLTYPE*)(HIORING);
BuildReadFn g_buildRead = nullptr;
BuildScatterFn g_buildScatter = nullptr;
BuildFilesFn g_buildFiles = nullptr;
CloseRingFn g_closeRing = nullptr;
bool g_rings = false;  // the hooks for them are in

struct RingFile { Rebuilt* f = nullptr; bool direct = false; };
std::mutex g_ringLock;
std::vector<std::pair<HIORING, std::vector<RingFile>>> g_ringFiles;  // the files a ring knows by number

// Where reads across stretches are put together, one after the other and from the start again after 1 GB.
const unsigned long long kPutSize = 1ull << 30;
std::mutex g_putLock;
HANDLE g_put = nullptr, g_putDirect = nullptr;
unsigned long long g_putAt = 0;

bool putReady() {
    if (g_put) return true;
    wchar_t dir[MAX_PATH + 1], file[MAX_PATH + 1];
    if (!GetTempPathW(MAX_PATH, dir) || !GetTempFileNameW(dir, L"vcs", 0, file)) return false;
    const DWORD share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    HANDLE h = CreateFileW(file, GENERIC_READ | GENERIC_WRITE | DELETE, share, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OVERLAPPED, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    HANDLE d = CreateFileW(file, GENERIC_READ, share, nullptr, OPEN_EXISTING, FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING, nullptr);
    g_putDirect = d == INVALID_HANDLE_VALUE ? nullptr : d;
    g_put = h;
    return true;
}

// Puts `n` bytes at `off` of a small file, `want` of them there, into that file; where.
HRESULT putTogether(const Rebuilt* f, unsigned long long off, ULONG n, ULONG want, unsigned long long& at) {
    unsigned long long room = (static_cast<unsigned long long>(n) + 0xFFF) & ~0xFFFull;
    auto buf = room <= kPutSize / 4 ? static_cast<char*>(VirtualAlloc(nullptr, static_cast<size_t>(room), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)) : nullptr;
    HANDLE ev = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    HRESULT hr = buf && ev ? S_OK : E_OUTOFMEMORY;
    if (hr == S_OK) {
        HANDLE one = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        Status s = one ? gather(f, one, off, buf, want) : static_cast<Status>(0xC000009A);
        if (one) CloseHandle(one);
        if (s < 0) failed(f, off, n, s), hr = HRESULT_FROM_NT(s);
    }
    if (hr == S_OK) {
        bool ready;
        {
            std::lock_guard<std::mutex> lock(g_putLock);
            ready = putReady();
            if (g_putAt + room > kPutSize) g_putAt = 0;
            at = g_putAt;
            if (ready) g_putAt += room;
        }
        OVERLAPPED ov{};
        ov.Offset = static_cast<DWORD>(at);
        ov.hEvent = ev;
        DWORD done = 0;
        if (!ready || (!WriteFile(g_put, buf, static_cast<DWORD>(room), nullptr, &ov) && GetLastError() != ERROR_IO_PENDING) || !GetOverlappedResult(g_put, &ov, &done, TRUE) || done != room) {
            hr = HRESULT_FROM_WIN32(GetLastError());
            if (SUCCEEDED(hr)) hr = E_FAIL;
            vcsLog(L"a read across stretches of %s FAILED: nowhere to put it (0x%08lX)", f->file.c_str(), hr);
        }
    }
    if (ev) CloseHandle(ev);
    if (buf) VirtualFree(buf, 0, MEM_RELEASE);
    return hr;
}

RingFile ringFile(HIORING ring, const IORING_HANDLE_REF& ref) {
    if (ref.Kind == IORING_REF_RAW) {
        Open* o = find(ref.Handle.Handle);
        return o ? RingFile{o->f, o->of->direct} : RingFile{};
    }
    std::lock_guard<std::mutex> lock(g_ringLock);
    for (auto& r : g_ringFiles)
        if (r.first == ring) return ref.Handle.Index < r.second.size() ? r.second[ref.Handle.Index] : RingFile{};
    return {};
}

// Where a ring is to read `n` bytes at `off` of what `ref` stands for; all three are changed when that is another place.
HRESULT ringPlace(HIORING ring, IORING_HANDLE_REF& ref, UINT32& n, UINT64& off, bool scatter) {
    RingFile of = ringFile(ring, ref);
    Rebuilt* f = of.f;
    if (!f) return S_OK;
    vcsLogRead(f->id, f->file.c_str(), off, n);
    if (!f->small || off >= f->len || !n) return S_OK;
    ULONG want = static_cast<ULONG>((std::min)(static_cast<unsigned long long>(n), f->len - off));
    const Range* r = rangeAt(f, off);
    if (!r || r->at >= off + want) return S_OK;
    HANDLE game = of.direct || scatter ? f->gameDirect : f->gameH;
    if (r->at <= off && off + n <= r->at + r->len && game) {
        ref = IORING_HANDLE_REF(game);
        off = r->from + (off - r->at);
        return S_OK;
    }
    unsigned long long at = 0;
    HRESULT hr = putTogether(f, off, n, want, at);
    if (FAILED(hr)) return hr;
    if (scatter && !g_putDirect) return E_FAIL;
    ref = IORING_HANDLE_REF(scatter ? g_putDirect : g_put);
    off = at;
    if (!scatter) n = want;  // whole pages only, with zeros after the end, when it goes to several places
    return S_OK;
}

HRESULT STDAPICALLTYPE hkBuildRead(HIORING ring, IORING_HANDLE_REF ref, IORING_BUFFER_REF to, UINT32 n, UINT64 off, UINT_PTR data, IORING_SQE_FLAGS flags) {
    HRESULT hr = ringPlace(ring, ref, n, off, false);
    return FAILED(hr) ? hr : g_buildRead(ring, ref, to, n, off, data, flags);
}
HRESULT STDAPICALLTYPE hkBuildScatter(HIORING ring, IORING_HANDLE_REF ref, UINT32 count, FILE_SEGMENT_ELEMENT* to, UINT32 n, UINT64 off, UINT_PTR data, IORING_SQE_FLAGS flags) {
    HRESULT hr = ringPlace(ring, ref, n, off, true);
    return FAILED(hr) ? hr : g_buildScatter(ring, ref, count, to, n, off, data, flags);
}
// A ring's files can be given to it once and then go by number.
HRESULT STDAPICALLTYPE hkBuildFiles(HIORING ring, UINT32 count, HANDLE const* handles, UINT_PTR data) {
    std::vector<RingFile> files(handles ? count : 0);
    for (size_t i = 0; i < files.size(); i++)
        if (Open* o = find(handles[i])) files[i] = {o->f, o->of->direct};
    HRESULT hr = g_buildFiles(ring, count, handles, data);
    if (FAILED(hr)) return hr;
    std::lock_guard<std::mutex> lock(g_ringLock);
    for (auto& r : g_ringFiles)
        if (r.first == ring) return r.second = std::move(files), hr;
    g_ringFiles.emplace_back(ring, std::move(files));
    return hr;
}
HRESULT STDAPICALLTYPE hkCloseRing(HIORING ring) {
    {
        std::lock_guard<std::mutex> lock(g_ringLock);
        g_ringFiles.erase(std::remove_if(g_ringFiles.begin(), g_ringFiles.end(), [&](auto& r) { return r.first == ring; }), g_ringFiles.end());
    }
    return g_closeRing(ring);
}

// A ring made past kernelbase is filled by the program itself, where nothing can be changed: refused. Whoever does that has to have
// another way to read, as Windows 10 knows no rings.
Status NTAPI hkRing(PVOID a, PVOID b, PVOID c, PVOID d, PVOID e) {
    HMODULE from = nullptr;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, static_cast<LPCWSTR>(_ReturnAddress()), &from);
    bool ok = g_rings && from && from == GetModuleHandleW(L"kernelbase.dll");
    static std::atomic<int> said{0};
    if (said.fetch_add(1) < 4) vcsLog(ok ? L"an I/O ring: its reads of small files are served" : L"an I/O ring was refused: small files are read without");
    return ok ? g_ring(a, b, c, d, e) : kNotSupported;
}

Status NTAPI hkCancelEx(HANDLE h, Iosb* which, Iosb* io) {
    Status s = g_cancelEx(h, which, io);
    Open* o = find(h);
    if (!o || !o->of->twin) return s;
    Iosb mine{};
    Status t = g_cancelEx(o->of->twin, which, &mine);
    return s == kNotFound ? t : s;
}
Status NTAPI hkCancel(HANDLE h, Iosb* io) {
    Status s = g_cancel(h, io);
    Open* o = find(h);
    Iosb mine{};
    if (o && o->of->twin) g_cancel(o->of->twin, &mine);
    return s;
}

template <typename F>
bool hookNt(const char* name, F detour, F* orig, const wchar_t* what) {
    auto at = reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), name));
    return at && vcsHookLater(at, reinterpret_cast<void*>(detour), reinterpret_cast<void**>(orig), what);
}
template <typename F>
bool hookRing(const char* name, F detour, F* orig, const wchar_t* what) {
    auto at = reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), name));
    return at && vcsHookLater(at, reinterpret_cast<void*>(detour), reinterpret_cast<void**>(orig), what);
}
template <typename F>
void take(const char* name, F* f) {
    *f = reinterpret_cast<F>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), name));
}

unsigned long long fnv(const std::string& b, size_t n) {
    unsigned long long h = 0xcbf29ce484222325ull;
    for (size_t i = 0; i < n; i++) h = (h ^ static_cast<unsigned char>(b[i])) * 0x100000001b3ull;
    return h;
}

// The map in the stream `vcsmap` of `f`: `VCSTHIN1`, the file's length, the game file's length and time, how many ranges, the length
// of the game file's path; the ranges; the path; the FNV-1a of it all. False when it can't be used.
bool readMap(Rebuilt* f, HANDLE h) {
    LARGE_INTEGER size{};
    if (!GetFileSizeEx(h, &size) || size.QuadPart < 56 || size.QuadPart > (1 << 28)) return false;
    std::string b(static_cast<size_t>(size.QuadPart), 0);
    DWORD got = 0;
    if (!ReadFile(h, &b[0], static_cast<DWORD>(b.size()), &got, nullptr) || got != b.size() || memcmp(b.data(), "VCSTHIN1", 8) != 0) return false;
    auto word = [&](size_t at) { unsigned long long v; memcpy(&v, &b[at], 8); return v; };
    if (word(b.size() - 8) != fnv(b, b.size() - 8)) return false;
    f->len = word(8), f->gameLen = word(16), f->gameTime = word(24);
    unsigned long long n = word(32), path = word(40);
    if (n > b.size() / 24 || path > b.size() || 48 + 24 * n + path + 8 != b.size()) return false;
    unsigned long long end = 0;
    for (size_t i = 0; i < n; i++) {
        Range r{word(48 + 24 * i), word(56 + 24 * i), word(64 + 24 * i)};
        if (r.at < end || !r.len || r.len > f->len || r.at > f->len - r.len || r.len > f->gameLen || r.from > f->gameLen - r.len) return false;
        end = r.at + r.len;
        f->ranges.push_back(r);
    }
    const char* p = &b[48 + 24 * static_cast<size_t>(n)];
    int chars = MultiByteToWideChar(CP_UTF8, 0, p, static_cast<int>(path), nullptr, 0);
    f->game.resize(chars);
    MultiByteToWideChar(CP_UTF8, 0, p, static_cast<int>(path), &f->game[0], chars);
    return true;
}

bool isGameFile(const Rebuilt* f, const std::wstring& path) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &d)) return false;
    return ((static_cast<unsigned long long>(d.nFileSizeHigh) << 32) | d.nFileSizeLow) == f->gameLen
        && ((static_cast<unsigned long long>(d.ftLastWriteTime.dwHighDateTime) << 32) | d.ftLastWriteTime.dwLowDateTime) == f->gameTime;
}

}  // namespace

Rebuilt* rebuiltFile(const std::wstring& file, const std::wstring& rel) {
    auto f = new Rebuilt();
    f->file = file;
    f->rel = rel;
    f->nt = ntPath(file);
    f->id = static_cast<int>(g_files.size());
    HANDLE h = CreateFileW((file + L":vcsmap").c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h != INVALID_HANDLE_VALUE) {
        f->small = true;
        f->bad = !readMap(f, h);
        CloseHandle(h);
    } else {
        // one copied by something that left its map behind: nothing says what belongs in its holes
        DWORD a = GetFileAttributesW(file.c_str());
        f->small = f->bad = a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_SPARSE_FILE);
    }
    g_files.push_back(f);
    return f;
}

bool rebuiltSmall(const Rebuilt* f) { return f->small; }

bool rebuiltReady(Rebuilt* f, const std::wstring& root) {
    if (!f->small) return true;
    if (f->bad) {
        vcsLog(L"%s is a small file without a map that can be read: not used, install the mods again", f->file.c_str());
        return false;
    }
    if (!g_served) return false;
    if (std::wstring here = root + f->rel; isGameFile(f, here)) f->game = here;
    else if (!isGameFile(f, f->game)) {
        vcsLog(L"the game's %s has changed since the mods were installed: %s is not used, install the mods again", f->rel.c_str(), f->file.c_str());
        return false;
    }
    f->own = openPast(f->file, 0);
    f->gameH = openPast(f->game, 0);
    f->gameDirect = openPast(f->game, 0x8);
    if (!f->own || !f->gameH) {
        vcsLog(L"%s or %s did not open: not used", f->file.c_str(), f->game.c_str());
        return false;
    }
    vcsLog(L"%s is small: %zu stretches come from %s", f->file.c_str(), f->ranges.size(), f->game.c_str());
    return true;
}

bool hookReads() {
    bool small = std::any_of(g_files.begin(), g_files.end(), [](Rebuilt* f) { return f->small; });
    take("NtQueryInformationFile", &g_query);
    take("NtSetIoCompletion", &g_post);
    take("NtQueueApcThread", &g_queueApc);
    take("NtSetInformationFile", &g_setInfo);
    take("NtDuplicateObject", &g_dup);
    take("NtClose", &g_close);
    bool ok = g_query && g_post && g_queueApc;
    ok &= hookNt("NtClose", &hkClose, &g_close, L"NtClose");
    ok &= hookNt("NtDuplicateObject", &hkDup, &g_dup, L"NtDuplicateObject");
    ok &= hookNt("NtReadFile", &hkRead, &g_read, L"NtReadFile");
    if (small) {
        ok &= hookNt("NtSetInformationFile", &hkSetInfo, &g_setInfo, L"NtSetInformationFile");
        ok &= hookNt("NtReadFileScatter", &hkScatter, &g_scatter, L"NtReadFileScatter");
        ok &= hookNt("NtCreateSection", &hkSection, &g_section, L"NtCreateSection");
        hookNt("NtCreateSectionEx", &hkSectionEx, &g_sectionEx, L"NtCreateSectionEx");
        // not on Windows 10; the scatter read came later than the others
        if (GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "CreateIoRing")) {
            g_rings = hookRing("BuildIoRingReadFile", &hkBuildRead, &g_buildRead, L"BuildIoRingReadFile");
            g_rings &= hookRing("BuildIoRingRegisterFileHandles", &hkBuildFiles, &g_buildFiles, L"BuildIoRingRegisterFileHandles");
            g_rings &= hookRing("CloseIoRing", &hkCloseRing, &g_closeRing, L"CloseIoRing");
            if (GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "BuildIoRingReadFileScatter")) g_rings &= hookRing("BuildIoRingReadFileScatter", &hkBuildScatter, &g_buildScatter, L"BuildIoRingReadFileScatter");
        }
        hookNt("NtCreateIoRing", &hkRing, &g_ring, L"NtCreateIoRing");
        hookNt("NtCancelIoFileEx", &hkCancelEx, &g_cancelEx, L"NtCancelIoFileEx");
        hookNt("NtCancelIoFile", &hkCancel, &g_cancel, L"NtCancelIoFile");
    }
    ok &= hookNt("NtOpenFile", &hkOpen, &g_open, L"NtOpenFile");
    ok &= hookNt("NtCreateFile", &hkCreate, &g_create, L"NtCreateFile");
    ok &= vcsHooksIn();
    g_served = ok;
    if (small && !ok) vcsLog(L"small files can't be served here: the game keeps its own");
    return ok;
}

void rebuiltOpened(HANDLE h, Rebuilt* f) {
    if (g_query && g_create) attach(h, f);
}

}  // namespace vcs
