// The harness's checks of small rebuilt files (small.cpp): one made here, read in every way a port may.
#pragma once
#include <windows.h>
#include <winioctl.h>
#include <cstdio>
#include <cstring>
#include <cstdio>
#include <ioringapi.h>
#include <string>
#include <thread>
#include <vector>

namespace small_test {

struct Piece { unsigned long long at, from, len; };

inline std::string noise(size_t n, unsigned long long x) {
    std::string s(n, 0);
    for (auto& c : s) { x = x * 6364136223846793005ull + 1442695040888963407ull; c = static_cast<char>(x >> 56); }
    return s;
}

inline bool save(const std::wstring& path, const std::string& b) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    DWORD n = 0;
    bool ok = h != INVALID_HANDLE_VALUE && WriteFile(h, b.data(), static_cast<DWORD>(b.size()), &n, nullptr) && n == b.size();
    CloseHandle(h);
    return ok;
}

// Writes `whole` as a small file of `game` with `pieces` left out of it.
inline bool make(const std::wstring& path, const std::string& whole, const std::wstring& game, const std::vector<Piece>& pieces) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    DWORD n = 0;
    if (!DeviceIoControl(h, FSCTL_SET_SPARSE, nullptr, 0, nullptr, 0, &n, nullptr)) return false;
    LARGE_INTEGER at;
    at.QuadPart = static_cast<LONGLONG>(whole.size());
    SetFilePointerEx(h, at, nullptr, FILE_BEGIN);
    SetEndOfFile(h);
    unsigned long long pos = 0;
    auto own = [&](unsigned long long to) {
        at.QuadPart = static_cast<LONGLONG>(pos);
        SetFilePointerEx(h, at, nullptr, FILE_BEGIN);
        WriteFile(h, &whole[static_cast<size_t>(pos)], static_cast<DWORD>(to - pos), &n, nullptr);
    };
    for (auto& p : pieces) { if (p.at > pos) own(p.at); pos = p.at + p.len; }
    if (pos < whole.size()) own(whole.size());
    CloseHandle(h);
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(game.c_str(), GetFileExInfoStandard, &d)) return false;
    std::string b = "VCSTHIN1", name(game.size() * 3, 0);
    name.resize(WideCharToMultiByte(CP_UTF8, 0, game.c_str(), static_cast<int>(game.size()), &name[0], static_cast<int>(name.size()), nullptr, nullptr));
    auto word = [&](unsigned long long v) { b.append(reinterpret_cast<char*>(&v), 8); };
    word(whole.size());
    word((static_cast<unsigned long long>(d.nFileSizeHigh) << 32) | d.nFileSizeLow);
    word((static_cast<unsigned long long>(d.ftLastWriteTime.dwHighDateTime) << 32) | d.ftLastWriteTime.dwLowDateTime);
    word(pieces.size());
    word(name.size());
    for (auto& p : pieces) { word(p.at); word(p.from); word(p.len); }
    b += name;
    unsigned long long sum = 0xcbf29ce484222325ull;
    for (char c : b) sum = (sum ^ static_cast<unsigned char>(c)) * 0x100000001b3ull;
    word(sum);
    return save(path + L":vcsmap", b);
}

struct Small {
    std::string game = noise(3u << 20, 11), whole;
    std::vector<Piece> pieces{{0x3000, 0x10000, 0x40000}, {0x43000, 0x80000, 0x1000}, {0x50000, 0x100000, 0x180000}};

    // game\<name> and rpf\<name>
    bool put(const std::wstring& dir, const std::wstring& name) {
        whole = noise(0x1D0123, 12);
        for (auto& p : pieces) whole.replace(static_cast<size_t>(p.at), static_cast<size_t>(p.len), game, static_cast<size_t>(p.from), static_cast<size_t>(p.len));
        const std::wstring sep(1, static_cast<wchar_t>(0x5C));
        return save(dir + sep + L"game" + sep + name, game) && make(dir + sep + L"rpf" + sep + name, whole, dir + sep + L"game" + sep + name, pieces);
    }
};

struct Done : OVERLAPPED { DWORD error = 0, bytes = 0; bool called = false; };
inline VOID CALLBACK onDone(DWORD error, DWORD bytes, LPOVERLAPPED ov) {
    auto d = static_cast<Done*>(ov);
    d->error = error, d->bytes = bytes, d->called = true;
}
inline void place(OVERLAPPED& ov, unsigned long long at) {
    ov.Offset = static_cast<DWORD>(at);
    ov.OffsetHigh = static_cast<DWORD>(at >> 32);
}

// Reads `path` through I/O rings; what went wrong. Nothing when Windows has none.
inline std::string checkRing(const std::wstring& path, const Small& s, const std::vector<std::pair<unsigned long long, DWORD>>& spots) {
    HMODULE k = GetModuleHandleW(L"kernelbase.dll");
#define RING(name) auto name##_ = reinterpret_cast<decltype(&name)>(GetProcAddress(k, #name))
    RING(CreateIoRing); RING(SubmitIoRing); RING(PopIoRingCompletion); RING(CloseIoRing); RING(BuildIoRingReadFile); RING(BuildIoRingRegisterFileHandles); RING(BuildIoRingRegisterBuffers); RING(BuildIoRingReadFileScatter);
#undef RING
    if (!CreateIoRing_) return printf("I/O rings: none in this Windows\n"), "";
    const std::string& w = s.whole;
    std::string wrong;
    auto expect = [&](const std::string& what, bool ok) { if (!ok) wrong += ", ring: " + what; };
    int reads = 0;
    // way: 0 by handle, 1 by number, 2 by number into a registered buffer
    for (int way = 0; way < 3; way++) for (DWORD flags : {0ul, (DWORD)FILE_FLAG_OVERLAPPED, (DWORD)(FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING)}) {
        std::string what = "way " + std::to_string(way) + " flags " + std::to_string(flags);
        HIORING ring = nullptr;
        HRESULT hr = CreateIoRing_(IORING_VERSION_1, {}, 64, 128, &ring);
        if (FAILED(hr)) { char b[32]; snprintf(b, sizeof b, " 0x%08lX", hr); expect("none made" + std::string(b), false); return wrong; }
        HANDLE plain = CreateFileW((path + L".plain").c_str(), GENERIC_READ | GENERIC_WRITE, 7, nullptr, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, nullptr);
        HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, flags, nullptr);
        const size_t each = 0x101000;
        auto buf = static_cast<char*>(VirtualAlloc(nullptr, each * spots.size(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
        IORING_CQE c{};
        UINT32 in = 0;
        if (way) {
            HANDLE both[2] = {plain, h};
            expect(what + " files", SUCCEEDED(BuildIoRingRegisterFileHandles_(ring, 2, both, 900)));
            IORING_BUFFER_INFO info{buf, static_cast<UINT32>(each * spots.size())};
            if (way == 2) expect(what + " buffers", SUCCEEDED(BuildIoRingRegisterBuffers_(ring, 1, &info, 901)));
            expect(what + " registered", SUCCEEDED(SubmitIoRing_(ring, way, 5000, &in)));
            for (int i = 0; i < way; i++) expect(what + " registered, done", PopIoRingCompletion_(ring, &c) == S_OK && SUCCEEDED(c.ResultCode));
        }
        // all in the ring at once
        for (size_t i = 0; i < spots.size(); i++) {
            IORING_BUFFER_REF to = way == 2 ? IORING_BUFFER_REF(0u, static_cast<UINT32>(each * i)) : IORING_BUFFER_REF(static_cast<void*>(buf + each * i));
            expect(what + " build", SUCCEEDED(BuildIoRingReadFile_(ring, way ? IORING_HANDLE_REF(1u) : IORING_HANDLE_REF(h), to, (spots[i].second + 0xFFF) & ~0xFFFu, spots[i].first, 100 + i, IOSQE_FLAGS_NONE)));
        }
        expect(what + " submit", SUCCEEDED(SubmitIoRing_(ring, static_cast<UINT32>(spots.size()), 5000, &in)) && in == spots.size());
        size_t seen = 0;
        for (; PopIoRingCompletion_(ring, &c) == S_OK; seen++) {
            size_t i = c.UserData - 100;
            bool ok = i < spots.size() && SUCCEEDED(c.ResultCode) && c.Information >= spots[i].second && spots[i].first + c.Information <= w.size() && memcmp(buf + each * i, &w[static_cast<size_t>(spots[i].first)], c.Information) == 0;
            expect(what + " read " + std::to_string(i), ok);
            reads += ok;
        }
        expect(what + " one completion for each", seen == spots.size());
        if (!way && flags & FILE_FLAG_NO_BUFFERING && BuildIoRingReadFileScatter_) {
            HIORING r3 = nullptr;
            if (SUCCEEDED(CreateIoRing_(IORING_VERSION_4, {}, 8, 16, &r3))) {
                for (unsigned long long at : {0x4000ull, 0x42000ull}) {
                    FILE_SEGMENT_ELEMENT seg[3]{};
                    seg[0].Buffer = buf + 0x3000, seg[1].Buffer = buf;
                    bool ok = SUCCEEDED(BuildIoRingReadFileScatter_(r3, IORING_HANDLE_REF(h), 2, seg, 0x2000, at, 7, IOSQE_FLAGS_NONE)) && SUCCEEDED(SubmitIoRing_(r3, 1, 5000, &in)) && PopIoRingCompletion_(r3, &c) == S_OK && SUCCEEDED(c.ResultCode);
                    expect("scatter", ok && !memcmp(buf + 0x3000, &w[static_cast<size_t>(at)], 0x1000) && !memcmp(buf, &w[static_cast<size_t>(at) + 0x1000], 0x1000));
                    reads += ok;
                }
                CloseIoRing_(r3);
            } else printf("I/O rings: no scatter reads in this Windows\n");
        }
        CloseIoRing_(ring);
        CloseHandle(h);
        CloseHandle(plain);
        VirtualFree(buf, 0, MEM_RELEASE);
    }
    printf("I/O rings: %d reads right\n", reads);
    return wrong;
}

// Reads `path` (whose bytes are to be `s.whole`) in every way; returns what went wrong.
inline std::string check(const std::wstring& path, const Small& s) {
    std::string wrong;
    const std::string& w = s.whole;
    auto expect = [&](const char* what, bool ok) { if (!ok) wrong += std::string(wrong.empty() ? "" : ", ") + what; };
    auto same = [&](const char* buf, unsigned long long at, size_t n) { return at + n <= w.size() && memcmp(buf, &w[static_cast<size_t>(at)], n) == 0; };
    auto open = [&](DWORD flags) { return CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, flags, nullptr); };
    // (offset, length): inside one stretch, across two, in what is its own, over the end
    const std::vector<std::pair<unsigned long long, DWORD>> spots{{0x4000, 0x8000}, {0x2000, 0x3000}, {0x0, 0x2000}, {0x42000, 0x10000}, {0x1CF000, 0x1123}, {0x30000, 0x100000}};
    auto buf = static_cast<char*>(VirtualAlloc(nullptr, 0x200000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
    DWORD n = 0;

    HANDLE h = open(0);
    LARGE_INTEGER size{}, pos{}, to{};
    expect("size", GetFileSizeEx(h, &size) && size.QuadPart == static_cast<LONGLONG>(w.size()));
    std::string all;
    while (ReadFile(h, buf, 77777, &n, nullptr) && n) all.append(buf, n);
    expect("one read after another", all == w);
    to.QuadPart = 0x42FF0;
    SetFilePointerEx(h, to, nullptr, FILE_BEGIN);
    expect("a read from the file pointer", ReadFile(h, buf, 0x2000, &n, nullptr) && n == 0x2000 && same(buf, 0x42FF0, n));
    SetFilePointerEx(h, LARGE_INTEGER{}, &pos, FILE_CURRENT);
    expect("the file pointer after it", pos.QuadPart == 0x44FF0);
    for (auto& p : spots) {
        OVERLAPPED ov{};
        place(ov, p.first);
        expect("a read at an offset, synchronous", ReadFile(h, buf, p.second, &n, &ov) && n == p.second && same(buf, p.first, n));
    }
    OVERLAPPED past{};
    place(past, w.size());
    expect("the end of the file", !ReadFile(h, buf, 16, &n, &past) && GetLastError() == ERROR_HANDLE_EOF);
    wrong += checkRing(path, s, spots);
    HANDLE map = CreateFileMappingW(h, nullptr, PAGE_READONLY, 0, 0, nullptr);
    expect("a mapping is refused", !map);
    if (map) CloseHandle(map);

    auto events = [&](HANDLE f, const char* what) {
        std::vector<OVERLAPPED> ov(spots.size());
        std::vector<char*> to2;
        for (size_t i = 0; i < spots.size(); i++) {
            to2.push_back(static_cast<char*>(VirtualAlloc(nullptr, spots[i].second + 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)));
            place(ov[i], spots[i].first);
            ov[i].hEvent = CreateEventW(nullptr, TRUE, TRUE, nullptr);
            // unbuffered reads are of whole sectors, over the end too
            if (!ReadFile(f, to2[i], (spots[i].second + 0xFFF) & ~0xFFFu, nullptr, &ov[i]) && GetLastError() != ERROR_IO_PENDING) expect(what, false);
        }
        for (size_t i = 0; i < spots.size(); i++) {
            DWORD got = 0;
            bool ok = WaitForSingleObject(ov[i].hEvent, 5000) == WAIT_OBJECT_0 && GetOverlappedResult(f, &ov[i], &got, FALSE) && got >= spots[i].second;
            expect(what, ok && same(to2[i], spots[i].first, got));
            CloseHandle(ov[i].hEvent);
            VirtualFree(to2[i], 0, MEM_RELEASE);
        }
    };
    HANDLE a = open(FILE_FLAG_OVERLAPPED);
    events(a, "reads with events");
    HANDLE ro = ReOpenFile(h, GENERIC_READ, FILE_SHARE_READ, FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING);
    expect("ReOpenFile", ro != INVALID_HANDLE_VALUE);
    events(ro, "unbuffered reads of a reopened handle");
    HANDLE dup = nullptr;
    DuplicateHandle(GetCurrentProcess(), ro, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS);
    CloseHandle(ro);
    events(dup, "reads of a duplicated handle");
    // the source closed with it: the new handle may have the same number
    for (int i = 0; i < 3; i++) {
        HANDLE moved = nullptr;
        expect("DUPLICATE_CLOSE_SOURCE", DuplicateHandle(GetCurrentProcess(), dup, GetCurrentProcess(), &moved, 0, FALSE, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE));
        dup = moved;
        events(dup, "reads of a handle that took its source's place");
    }
    CloseHandle(dup);
    for (auto& p : spots) {
        Done d{};
        place(d, p.first);
        bool ok = ReadFileEx(a, buf, p.second, &d, onDone);
        for (int i = 0; ok && i < 50 && !d.called; i++) SleepEx(100, TRUE);
        expect("ReadFileEx", ok && d.called && !d.error && d.bytes == p.second && same(buf, p.first, p.second));
        OVERLAPPED ov{};
        place(ov, p.first);
        ok = ReadFile(a, buf, p.second, nullptr, &ov) || GetLastError() == ERROR_IO_PENDING;
        expect("a wait for the handle itself", ok && WaitForSingleObject(a, 5000) == WAIT_OBJECT_0 && GetOverlappedResult(a, &ov, &n, TRUE) && n == p.second && same(buf, p.first, n));
    }
    HANDLE c = open(FILE_FLAG_OVERLAPPED);
    HANDLE port = CreateIoCompletionPort(c, nullptr, 77, 0);
    for (auto& p : spots) {
        OVERLAPPED ov{}, *back = nullptr;
        ULONG_PTR key = 0;
        place(ov, p.first);
        bool ok = ReadFile(c, buf, p.second, nullptr, &ov) || GetLastError() == ERROR_IO_PENDING;
        ok = ok && GetQueuedCompletionStatus(port, &n, &key, &back, 5000);
        expect("a completion port", ok && back == &ov && key == 77 && n == p.second && same(buf, p.first, n));
    }
    CloseHandle(c);
    CloseHandle(port);
    // the port is the opened file's: set through one handle, it is that of its duplicates, also once the first is closed
    for (int way = 0; way < 3; way++) for (auto& p : spots) {
        HANDLE one = open(FILE_FLAG_OVERLAPPED), two = nullptr;
        if (way == 2) port = CreateIoCompletionPort(one, nullptr, 78, 0);
        DuplicateHandle(GetCurrentProcess(), one, GetCurrentProcess(), &two, 0, FALSE, DUPLICATE_SAME_ACCESS);
        if (way < 2) port = CreateIoCompletionPort(way ? one : two, nullptr, 78, 0);
        if (way == 2) CloseHandle(one);
        HANDLE from = way ? two : one;
        OVERLAPPED ov{}, *back = nullptr;
        ULONG_PTR key = 0;
        place(ov, p.first);
        bool ok = ReadFile(from, buf, p.second, nullptr, &ov) || GetLastError() == ERROR_IO_PENDING;
        ok = ok && GetQueuedCompletionStatus(port, &n, &key, &back, 2000);
        expect("a completion port and duplicated handles", ok && back == &ov && key == 78 && n == p.second && same(buf, p.first, n));
        if (way < 2) CloseHandle(one);
        CloseHandle(two);
        CloseHandle(port);
    }
    HANDLE u = open(FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING);
    std::vector<FILE_SEGMENT_ELEMENT> seg(17);
    memset(seg.data(), 0, seg.size() * sizeof seg[0]);
    for (size_t i = 0; i < 16; i++) seg[i].Buffer = PtrToPtr64((buf + (15 - i) * 0x1000));
    OVERLAPPED sc{};
    place(sc, 0x3E000);
    sc.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    bool ok = ReadFileScatter(u, seg.data(), 0x10000, nullptr, &sc) || GetLastError() == ERROR_IO_PENDING;
    ok = ok && GetOverlappedResult(u, &sc, &n, TRUE) && n == 0x10000;
    for (size_t i = 0; ok && i < 16; i++) ok = same(buf + (15 - i) * 0x1000, 0x3E000 + i * 0x1000, 0x1000);
    expect("ReadFileScatter", ok);
    CloseHandle(sc.hEvent);
    CloseHandle(u);
    // threads that open, read and close at once: handle values are used again
    std::vector<std::thread> all8;
    std::vector<int> bad(8);
    for (int t = 0; t < 8; t++) all8.emplace_back([&, t] {
        std::string b(0x9000, 0);
        unsigned long long x = t + 1;
        for (int i = 0; i < 400; i++) {
            x = x * 6364136223846793005ull + 1442695040888963407ull;
            unsigned long long at = (x >> 20) % (w.size() - b.size());
            HANDLE f = open(i & 1 ? FILE_FLAG_OVERLAPPED : 0);
            OVERLAPPED ov{};
            place(ov, at);
            ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            DWORD got = 0;
            bool r = ReadFile(f, &b[0], static_cast<DWORD>(b.size()), nullptr, &ov) || GetLastError() == ERROR_IO_PENDING;
            r = r && GetOverlappedResult(f, &ov, &got, TRUE);
            if (!r || got != b.size() || memcmp(b.data(), &w[static_cast<size_t>(at)], got) != 0) bad[t]++;
            CloseHandle(ov.hEvent);
            CloseHandle(f);
        }
    });
    for (auto& t : all8) t.join();
    int failed = 0;
    for (int b : bad) failed += b;
    expect("eight threads at once", !failed);
    CloseHandle(a);
    CloseHandle(h);
    VirtualFree(buf, 0, MEM_RELEASE);
    return wrong;
}

}  // namespace small_test
