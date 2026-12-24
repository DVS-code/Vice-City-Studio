// vicerpf_mods: the game opens the rebuilt archives of `vicerpf mod pack` in place of its own.
//
// Vice City Studio copy: identical to vicerpf's tools/modloader (MIT, Copyright (c) 2026 Ethan Aldrich) except that
// it recognises the title image by what is in it, whatever the port calls its copy (victory-image-*.dll,
// darner-image-*.dll, larp-image-*.dll...) and however it maps it, so it works from the mods folder of any port,
// and, with no .exe on the command line, reads game_scarlett_master.exe beside the host program (readLayout),
// and also hooks the host's own file opens (kernelbase CreateFileW/CreateFile2, and ntdll NtReadFile for the read
// log): Darner opens the title's DirectStorage files itself, by their path on the PC (hookHost),
// and starts what the buttons of an edited menu do, and Lua scripts (scripts.cpp). A port that loads mods only once the
// title is mapped and bound (larp-more-better) gets the loader installed before DllMain returns.
//
// Drop vicerpf_mods.dll into VIctory's mods folder (%LOCALAPPDATA%\victory\mods) and the rebuilt archives
// into rpf\ beside it, at their paths in the package: rpf\common.rpf, rpf\pack\story000\story000.rpf.
// When the game opens a file for reading and rpf\ holds one at the same path below the game folder, it
// is given that one: rebuilt archives, and rebuilt texture stores (rpf\data\ttdb\ui\ttdb_ui.ttpf). The
// whole path counts, as one store name is in several places (data\ttdb\ui\ttdb_ui.ttpf and
// pack\core_restofworld\data\ttdb\ui\ttdb_ui.ttpf). The game install is never written to.
//
// How: VIctory maps the title image (LdrRegisterDllNotification sees it), then resolves its imports and
// calls its entry point. A hook on the entry point runs once the imports are in place; it hooks the
// CreateFileW and CreateFile2 the title imports (VIctory's own, which its DirectStorage OpenFile goes
// through too). Log: vicerpf_mods.log beside the DLL, with every .rpf and .ttpf the game opens, and (the
// first 200,000) reads of the rebuilt files: their offsets show which entries the game used.
#include <windows.h>
#include <winternl.h>
#include <MinHook.h>
#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <cwctype>
#include <mutex>
#include <string>
#include <unordered_set>
#include <utility>
#include <vector>
#include "scripts.h"

#define VCS_LOADER_VERSION L"4"  // of this loader, for its log: 2 finds the title by its contents and runs scripts, 3 installs at once when it is mapped, 4 reads without waiting

namespace {

std::wstring g_dir;
FILE* g_log = nullptr;
std::mutex g_lock;
std::vector<std::pair<std::wstring, std::wstring>> g_mods;  // (path below the game folder, rebuilt file)
std::atomic<int> g_seen{0};

void logf(const wchar_t* fmt, ...) {
    if (!g_log) return;
    std::lock_guard<std::mutex> lock(g_lock);
    va_list ap;
    va_start(ap, fmt);
    vfwprintf(g_log, fmt, ap);
    va_end(ap);
    fputwc(L'\n', g_log);
    fflush(g_log);
}

const wchar_t kSep = static_cast<wchar_t>(0x5C);  // backslash

std::wstring lower(std::wstring s) {
    for (auto& c : s) c = c == L'/' ? kSep : static_cast<wchar_t>(towlower(c));
    return s;
}

// Every file under `dir` (recursively), keyed by its path from the rpf folder.
void findMods(const std::wstring& dir, const std::wstring& rel) {
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((dir + kSep + L"*").c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        std::wstring n = fd.cFileName;
        if (n == L"." || n == L"..") continue;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            findMods(dir + kSep + n, rel + kSep + n);
        } else {
            g_mods.emplace_back(lower(rel + kSep + n), dir + kSep + n);
        }
    } while (FindNextFileW(h, &fd));
    FindClose(h);
}

// `path` below the game folder, as the keys are: lowercase, a backslash before each part, "." parts left
// out. VIctory gives the title the game folder as a drive (G:\common.rpf, G:\.\data\ttdb\ui\ttdb_ui.ttpf),
// so a path with a drive is taken from after it; one without is relative to the game folder.
std::wstring belowGame(const wchar_t* path) {
    std::wstring p = lower(path), out;
    size_t at = p.find(L':');
    at = at == std::wstring::npos ? 0 : at + 1;
    while (at < p.size()) {
        size_t end = p.find(kSep, at);
        if (end == std::wstring::npos) end = p.size();
        std::wstring part = p.substr(at, end - at);
        if (!part.empty() && part != L".") out += kSep + part;
        at = end + 1;
    }
    return out;
}

bool endsWith(const std::wstring& s, const wchar_t* tail) {
    size_t n = wcslen(tail);
    return s.size() >= n && s.compare(s.size() - n, n, tail) == 0;
}

// The rebuilt file for `path`, or null.
const wchar_t* modFor(const wchar_t* path, DWORD access) {
    if (!path) return nullptr;
    std::wstring p = belowGame(path);
    if ((endsWith(p, L".rpf") || endsWith(p, L".ttpf")) && g_seen.fetch_add(1) < 400) logf(L"open %s", path);
    if (access & (GENERIC_WRITE | GENERIC_ALL)) return nullptr;
    for (auto& m : g_mods) {
        if (p == m.first) {
            logf(L"  -> %s", m.second.c_str());
            return m.second.c_str();
        }
    }
    return nullptr;
}

using CreateW = HANDLE(WINAPI*)(LPCWSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE);
using Create2 = HANDLE(WINAPI*)(LPCWSTR, DWORD, DWORD, DWORD, void*);
using Read = BOOL(WINAPI*)(HANDLE, LPVOID, DWORD, LPDWORD, LPOVERLAPPED);
CreateW g_createW = nullptr;
Create2 g_create2 = nullptr;
Read g_read = nullptr;
using Close = BOOL(WINAPI*)(HANDLE);
Close g_close = nullptr;

// Handles of rebuilt files, for the read log: reads on them are logged (offset, length), so which
// entries of a rebuilt archive the game read can be told afterwards (vicerpf ls -l gives the offsets).
const int kMaxHandles = 64;
std::atomic<HANDLE> g_handles[kMaxHandles];
const wchar_t* g_handleMod[kMaxHandles];
std::atomic<int> g_nHandles{0};
const size_t kLoggedReads = 100000;
std::unordered_set<unsigned long long> g_reads;  // the places read so far: each is logged once
std::atomic<bool> g_readsFull{false};            // no more are logged: the game's reading threads don't wait for each other then

// One line for each place read. Not flushed every time: a rebuilt map is read thousands of times a minute.
void logRead(int slot, unsigned long long off, unsigned long n) {
    if (!g_log || g_readsFull.load(std::memory_order_relaxed)) return;
    bool flush = false;
    {
        std::lock_guard<std::mutex> lock(g_lock);
        if (!g_reads.insert((static_cast<unsigned long long>(slot) << 48) ^ off).second) return;
        fwprintf(g_log, L"read %s 0x%llX +0x%lX\n", g_handleMod[slot], off, n);
        if (g_reads.size() >= kLoggedReads) g_readsFull = true;
        flush = g_reads.size() % 64 == 0 || g_readsFull;
    }
    if (flush) fflush(g_log);
}

void remember(HANDLE h, const wchar_t* mod) {
    if (!mod || h == INVALID_HANDLE_VALUE) return;
    std::lock_guard<std::mutex> lock(g_lock);
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        HANDLE empty = nullptr;
        if (g_handleMod[i] == mod && g_handles[i].compare_exchange_strong(empty, h)) return;
    }
    if (count >= kMaxHandles) return;
    g_handleMod[count] = mod;
    g_handles[count].store(h);
    g_nHandles.store(count + 1);
}

[[maybe_unused]] BOOL WINAPI hkRead(HANDLE h, LPVOID buf, DWORD n, LPDWORD got, LPOVERLAPPED ov) {
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        if (g_handles[i].load() != h) continue;
        unsigned long long off = 0;
        if (ov) {
            off = (static_cast<unsigned long long>(ov->OffsetHigh) << 32) | ov->Offset;
        } else {
            LARGE_INTEGER zero{}, pos{};
            SetFilePointerEx(h, zero, &pos, FILE_CURRENT);
            off = static_cast<unsigned long long>(pos.QuadPart);
        }
        logRead(i, off, n);
        break;
    }
    return g_read(h, buf, n, got, ov);
}

// a closed handle's value is reused for other files: forget it
BOOL WINAPI hkClose(HANDLE h) {
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        HANDLE cur = h;
        if (g_handles[i].load(std::memory_order_relaxed) == h) g_handles[i].compare_exchange_strong(cur, nullptr);
    }
    return g_close(h);
}

// A rebuilt file listed at load that does not open now (removed or locked since, by an uninstall or a
// rebuild while the game runs): the game gets its own file, and the log says so.
bool fallBack(HANDLE h, const wchar_t* mod, const wchar_t* path) {
    if (!mod || h != INVALID_HANDLE_VALUE) return false;
    logf(L"  %s did not open (error %lu): the game's own %s is opened", mod, GetLastError(), path);
    return true;
}

HANDLE WINAPI hkCreateW(LPCWSTR path, DWORD access, DWORD share, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD flags, HANDLE tmpl) {
    const wchar_t* mod = modFor(path, access);
    // rebuilt archives are shared for writing: vicerpf mod live writes same-size edits into them
    DWORD modShare = mod ? share | FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE : share;
    HANDLE h = g_createW(mod ? mod : path, access, modShare, sa, disp, flags, tmpl);
    if (fallBack(h, mod, path)) return g_createW(path, access, share, sa, disp, flags, tmpl);
    remember(h, mod);
    return h;
}

HANDLE WINAPI hkCreate2(LPCWSTR path, DWORD access, DWORD share, DWORD disp, void* params) {
    const wchar_t* mod = modFor(path, access);
    DWORD modShare = mod ? share | FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE : share;
    HANDLE h = g_create2(mod ? mod : path, access, modShare, disp, params);
    if (fallBack(h, mod, path)) return g_create2(path, access, share, disp, params);
    remember(h, mod);
    return h;
}

// Vice City Studio: the host's own opens. Darner opens the title's DirectStorage files itself, by their path on
// the PC (G:\data.rpf is opened as <game folder>\data.rpf), not through the CreateFileW the title imports. So
// kernelbase's CreateFileW and CreateFile2 are hooked too, and a path below the game folder is matched the same
// way. A path the title's hooks already redirected is under the mods folder and passes through.

// What readLayout learned of the title. Two threads may read it at once (the loading thread and lookForTitle), and the
// hosts' opens use it meanwhile, so each fills one of its own and puts it here whole; an earlier one is never freed. No lock:
// the loading thread holds Windows' loader lock, which readLayout itself needs.
struct Layout {
    std::wstring root;      // the game folder, as lower() makes it, no separator at the end
    std::wstring titleExe;  // the title's executable on disk, when found
    DWORD entryRva = 0, slotW = 0, slot2 = 0, sigRva = 0;
};
const Layout kNoLayout;
std::atomic<const Layout*> g_layout{&kNoLayout};
CreateW g_hostCreateW = nullptr;
Create2 g_hostCreate2 = nullptr;
std::atomic<int> g_hostSeen{0};

const wchar_t* hostModFor(const wchar_t* path, DWORD access) {
    const std::wstring& root = g_layout.load()->root;
    if (!path || root.empty()) return nullptr;
    std::wstring p = lower(path);
    // the long-path and NT forms of the same path: \\?\C:\... and \??\C:\...
    if (p.size() > 4 && p[0] == kSep && (p[1] == kSep || p[1] == L'?') && p[2] == L'?' && p[3] == kSep) p = p.substr(4);
    if (p.size() <= root.size() || p.compare(0, root.size(), root) != 0 || p[root.size()] != kSep) return nullptr;
    std::wstring rel = belowGame(p.c_str() + root.size());
    if ((endsWith(rel, L".rpf") || endsWith(rel, L".ttpf")) && g_hostSeen.fetch_add(1) < 400) logf(L"host open %s", path);
    if (access & (GENERIC_WRITE | GENERIC_ALL)) return nullptr;
    for (auto& m : g_mods) {
        if (rel == m.first) {
            logf(L"  -> %s", m.second.c_str());
            return m.second.c_str();
        }
    }
    return nullptr;
}

HANDLE WINAPI hkHostCreateW(LPCWSTR path, DWORD access, DWORD share, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD flags, HANDLE tmpl) {
    const wchar_t* mod = hostModFor(path, access);
    DWORD modShare = mod ? share | FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE : share;
    HANDLE h = g_hostCreateW(mod ? mod : path, access, modShare, sa, disp, flags, tmpl);
    if (fallBack(h, mod, path)) return g_hostCreateW(path, access, share, sa, disp, flags, tmpl);
    remember(h, mod);
    return h;
}

HANDLE WINAPI hkHostCreate2(LPCWSTR path, DWORD access, DWORD share, DWORD disp, void* params) {
    const wchar_t* mod = hostModFor(path, access);
    DWORD modShare = mod ? share | FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE : share;
    HANDLE h = g_hostCreate2(mod ? mod : path, access, modShare, disp, params);
    if (fallBack(h, mod, path)) return g_hostCreate2(path, access, share, disp, params);
    remember(h, mod);
    return h;
}

// Vice City Studio: reads of rebuilt files, logged at NtReadFile, where ReadFile, ReadFileEx and Darner's
// DirectStorage reads all end. A null offset or FILE_USE_FILE_POINTER_POSITION (-2) reads at the file pointer.
using NtRead = LONG(NTAPI*)(HANDLE, HANDLE, PVOID, PVOID, PVOID, PVOID, ULONG, PLARGE_INTEGER, PULONG);
NtRead g_ntRead = nullptr;

LONG NTAPI hkNtRead(HANDLE h, HANDLE ev, PVOID apc, PVOID ctx, PVOID iosb, PVOID buf, ULONG n, PLARGE_INTEGER at, PULONG key) {
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        if (g_handles[i].load() != h) continue;
        unsigned long long off = 0;
        if (at && at->QuadPart >= 0) {
            off = static_cast<unsigned long long>(at->QuadPart);
        } else {
            LARGE_INTEGER zero{}, pos{};
            SetFilePointerEx(h, zero, &pos, FILE_CURRENT);
            off = static_cast<unsigned long long>(pos.QuadPart);
        }
        logRead(i, off, n);
        break;
    }
    return g_ntRead(h, ev, apc, ctx, iosb, buf, n, at, key);
}

// The RVA of the import table slot for `name` in the image mapped at `hdr`, or 0.
DWORD importSlot(const uint8_t* hdr, const char* name) {
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr);
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + dos->e_lfanew);
    auto& dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!dir.VirtualAddress) return 0;
    for (auto d = reinterpret_cast<const IMAGE_IMPORT_DESCRIPTOR*>(hdr + dir.VirtualAddress); d->Name; d++) {
        DWORD first = d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk;
        auto names = reinterpret_cast<const IMAGE_THUNK_DATA64*>(hdr + first);
        for (DWORD i = 0; names[i].u1.AddressOfData; i++) {
            if (IMAGE_SNAP_BY_ORDINAL64(names[i].u1.Ordinal)) continue;
            auto by = reinterpret_cast<const IMAGE_IMPORT_BY_NAME*>(hdr + names[i].u1.AddressOfData);
            if (strcmp(reinterpret_cast<const char*>(by->Name), name) == 0) return d->FirstThunk + i * 8;
        }
    }
    return 0;
}


// Where the title's entry point and import slots are. VIctory maps a copy of the title with neither in
// its header (so mapping it runs nothing) and fills the slots itself; they are read from the original
// executable, the .exe on VIctory's command line. Without one (a plain image), from the image itself.

const uint8_t kSigCheck[] = {0x8A, 0x42, 0x08, 0xA8, 0x01, 0x0F, 0x94, 0xC2, 0xE9};

// The RVA of the only match of `pat` in the executable sections of the image mapped at `hdr`, or 0.
DWORD findCode(const uint8_t* hdr, const uint8_t* pat, size_t n) {
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr)->e_lfanew);
    auto sec = IMAGE_FIRST_SECTION(nt);
    DWORD found = 0, hits = 0;
    for (WORD i = 0; i < nt->FileHeader.NumberOfSections; i++) {
        if (!(sec[i].Characteristics & IMAGE_SCN_MEM_EXECUTE)) continue;
        DWORD len = (std::min)(sec[i].Misc.VirtualSize, sec[i].SizeOfRawData);
        const uint8_t* p = hdr + sec[i].VirtualAddress;
        for (DWORD j = 0; j + n <= len; j++)
            if (p[j] == pat[0] && memcmp(p + j, pat, n) == 0) { found = sec[i].VirtualAddress + j; hits++; }
    }
    return hits == 1 ? found : 0;
}

// The process's own command line, from its PEB: VIctory answers GetCommandLineW with the title's.
std::wstring processCommandLine() {
    auto peb = reinterpret_cast<PEB*>(NtCurrentTeb()->ProcessEnvironmentBlock);
    if (!peb || !peb->ProcessParameters) return GetCommandLineW();
    const UNICODE_STRING& s = peb->ProcessParameters->CommandLine;
    return std::wstring(s.Buffer, s.Length / sizeof(wchar_t));
}

// The command line's arguments: split on spaces outside double quotes, quotes dropped. Enough for paths
// (shell32's CommandLineToArgvW returns nothing when called during a DLL load notification).
std::vector<std::wstring> splitArgs(const std::wstring& line) {
    std::vector<std::wstring> out;
    std::wstring cur;
    bool quoted = false, any = false;
    for (wchar_t c : line) {
        if (c == L'"') { quoted = !quoted; any = true; }
        else if ((c == L' ' || c == L'\t') && !quoted) {
            if (any || !cur.empty()) out.push_back(cur);
            cur.clear();
            any = false;
        } else cur += c;
    }
    if (any || !cur.empty()) out.push_back(cur);
    return out;
}

void readLayout(const uint8_t* mapped) {
    std::wstring line = processCommandLine();
    logf(L"command line: %s", line.c_str());
    std::vector<std::wstring> args = splitArgs(line);
    const uint8_t* hdr = mapped;
    HMODULE orig = nullptr;
    std::wstring rootExe;  // Vice City Studio: the title's executable, when found
    // the title's executable: an argument after the program's own that names an existing .exe
    for (size_t i = 1; i < args.size() && !orig; i++) {
        const std::wstring& a = args[i];
        if (a.size() > 4 && _wcsicmp(a.c_str() + a.size() - 4, L".exe") == 0 && GetFileAttributesW(a.c_str()) != INVALID_FILE_ATTRIBUTES) {
            orig = LoadLibraryExW(a.c_str(), nullptr, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
            logf(L"original executable %s: %s", a.c_str(), orig ? L"mapped" : L"NOT mapped");
            rootExe = a;
            if (orig) hdr = reinterpret_cast<const uint8_t*>(reinterpret_cast<uintptr_t>(orig) & ~uintptr_t(3));
        }
    }
    // Vice City Studio: no .exe on the command line (Darner started bare, from its menu): darner.exe sits in the
    // game folder, so try game_scarlett_master.exe beside the host program. Darner's copy has no entry point either.
    if (!orig) {
        wchar_t host[MAX_PATH];
        DWORD n = GetModuleFileNameW(nullptr, host, MAX_PATH);
        std::wstring exe(host, n < MAX_PATH ? n : 0);
        size_t cut = exe.find_last_of(L"/\x5C");
        if (cut != std::wstring::npos) {
            exe = exe.substr(0, cut + 1) + L"game_scarlett_master.exe";
            if (GetFileAttributesW(exe.c_str()) != INVALID_FILE_ATTRIBUTES) {
                orig = LoadLibraryExW(exe.c_str(), nullptr, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
                logf(L"original executable beside the host %s: %s", exe.c_str(), orig ? L"mapped" : L"NOT mapped");
                rootExe = exe;
                if (orig) hdr = reinterpret_cast<const uint8_t*>(reinterpret_cast<uintptr_t>(orig) & ~uintptr_t(3));
            }
        }
    }
    // Vice City Studio: the game folder, for the host's own opens: DARNER_GAME_DIR (Darner's switch for it), else
    // the folder of the title's executable when one was found, else the host program's folder.
    wchar_t dirBuf[MAX_PATH];
    DWORD dn = GetEnvironmentVariableW(L"DARNER_GAME_DIR", dirBuf, MAX_PATH);
    std::wstring root = dn && dn < MAX_PATH ? std::wstring(dirBuf, dn) : std::wstring();
    if (root.empty()) {
        if (!rootExe.empty()) {
            root = rootExe;
        } else {
            dn = GetModuleFileNameW(nullptr, dirBuf, MAX_PATH);
            root.assign(dirBuf, dn < MAX_PATH ? dn : 0);
        }
        size_t cut = root.find_last_of(L"/\x5C");
        root = cut == std::wstring::npos ? std::wstring() : root.substr(0, cut);
    }
    auto l = new Layout();
    l->root = lower(root);
    while (!l->root.empty() && l->root.back() == kSep) l->root.pop_back();
    logf(L"game folder %s", l->root.c_str());
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr)->e_lfanew);
    l->entryRva = nt->OptionalHeader.AddressOfEntryPoint;
    l->slotW = importSlot(hdr, "CreateFileW");
    l->slot2 = importSlot(hdr, "CreateFile2");
    logf(L"entry RVA 0x%X, CreateFileW slot 0x%X, CreateFile2 slot 0x%X", l->entryRva, l->slotW, l->slot2);
    l->sigRva = findCode(hdr, kSigCheck, sizeof kSigCheck);
    logf(L"archive signature switch RVA 0x%X", l->sigRva);
    if (orig) FreeLibrary(orig);
    l->titleExe = rootExe;
    g_layout = l;
}

// The archive signature check. Mounting an archive runs `check = !(device->flags & 1)` and, when set,
// fails the open unless chunk 6 verifies; a rebuilt archive keeps the old signature, so it never does.
// The bytes: mov al,[rdx+8]; test al,1; sete dl; jmp <open>. Patching sete dl to xor dl,dl skips the check.
void patchSignatureCheck(uint8_t* base) {
    DWORD sigRva = g_layout.load()->sigRva;
    if (!sigRva) {
        logf(L"archive signature switch not found: rebuilt archives will be refused");
        return;
    }
    uint8_t* at = base + sigRva;
    if (memcmp(at, kSigCheck, sizeof kSigCheck) != 0) {
        logf(L"archive signature switch: unexpected bytes, not patched");
        return;
    }
    DWORD old = 0;
    if (!VirtualProtect(at + 5, 3, PAGE_EXECUTE_READWRITE, &old)) {
        logf(L"archive signature switch: VirtualProtect failed (%lu)", GetLastError());
        return;
    }
    static const uint8_t xorDl[3] = {0x30, 0xD2, 0x90};  // xor dl,dl; nop
    memcpy(at + 5, xorDl, 3);
    VirtualProtect(at + 5, 3, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at + 5, 3);
    logf(L"archive signature check off at %p", at);
}

template <typename F>
void hook(void* target, void* detour, F* orig, const wchar_t* what) {
    if (!target) {
        logf(L"%s: not imported", what);
        return;
    }
    MH_STATUS st = MH_CreateHook(target, detour, reinterpret_cast<void**>(orig));
    if (st == MH_OK) st = MH_EnableHook(target);
    logf(L"%s at %p: %S", what, target, MH_StatusToString(st));
}

uint8_t* g_base = nullptr;
using Entry = void* (*)(void*, void*, void*, void*);
Entry g_entry = nullptr;
std::atomic<bool> g_filesHooked{false};

// The function an import slot of the mapped image holds (filled by now), or null.
void* slotted(DWORD rva) {
    return rva ? *reinterpret_cast<void**>(g_base + rva) : nullptr;
}

void hookFiles() {
    if (g_filesHooked.exchange(true)) return;
    const Layout* l = g_layout;
    hook(slotted(l->slotW), reinterpret_cast<void*>(&hkCreateW), &g_createW, L"CreateFileW");
    hook(slotted(l->slot2), reinterpret_cast<void*>(&hkCreate2), &g_create2, L"CreateFile2");
}

// Vice City Studio: the host's own opens and the read log, hooked as soon as the title image is mapped (the
// title's import slots have to wait for its entry point). Upstream logged reads at kernelbase ReadFile.
void hookHost() {
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    hook(reinterpret_cast<void*>(GetProcAddress(kb, "CreateFileW")), reinterpret_cast<void*>(&hkHostCreateW), &g_hostCreateW, L"host CreateFileW");
    hook(reinterpret_cast<void*>(GetProcAddress(kb, "CreateFile2")), reinterpret_cast<void*>(&hkHostCreate2), &g_hostCreate2, L"host CreateFile2");
    if (!g_mods.empty()) {
        HMODULE nt = GetModuleHandleW(L"ntdll.dll");
        hook(reinterpret_cast<void*>(GetProcAddress(nt, "NtReadFile")), reinterpret_cast<void*>(&hkNtRead), &g_ntRead, L"NtReadFile");
        hook(reinterpret_cast<void*>(GetProcAddress(kb, "CloseHandle")), reinterpret_cast<void*>(&hkClose), &g_close, L"CloseHandle");
    }
}

// The title's entry point: its imports are bound by now.
void* hkEntry(void* a, void* b, void* c, void* d) {
    logf(L"the title's entry point runs");
    hookFiles();
    const std::wstring& exe = g_layout.load()->titleExe;
    if (!exe.empty()) vcs::start(g_base, exe, g_dir);
    return g_entry(a, b, c, d);
}

void install(uint8_t* base) {
    g_base = base;
    logf(L"game image at %p", base);
    readLayout(base);
    if (MH_Initialize() != MH_OK) {
        logf(L"MinHook did not start");
        return;
    }
    hookHost();
    DWORD entryRva = g_layout.load()->entryRva;
    if (!entryRva) {
        logf(L"no entry point found: the title's own opens not hooked, signature check left on");
        return;
    }
    patchSignatureCheck(base);
    void* entry = base + entryRva;
    MH_STATUS st = MH_CreateHook(entry, reinterpret_cast<void*>(&hkEntry), reinterpret_cast<void**>(&g_entry));
    if (st == MH_OK) st = MH_EnableHook(entry);
    logf(L"entry point at %p: %S", entry, MH_StatusToString(st));
}

struct UNICODE_STR { USHORT Length, MaximumLength; PWSTR Buffer; };
struct NotifyData { ULONG Flags; const UNICODE_STR* FullDllName; const UNICODE_STR* BaseDllName; PVOID DllBase; ULONG SizeOfImage; };
using Callback = VOID(CALLBACK*)(ULONG reason, const NotifyData* data, PVOID ctx);
using Register = LONG(NTAPI*)(ULONG flags, Callback cb, PVOID ctx, PVOID* cookie);
std::atomic<bool> g_done{false};

// Vice City Studio: whether the image mapped at `at` is the title: it holds the code that mounts archives, once.
// The port may let go of the memory at any time, so all of it is read with that in mind.
bool isTitle(const uint8_t* at, size_t size) {
    __try {
        auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(at);
        if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x800) return false;
        auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(at + dos->e_lfanew);
        if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_AMD64 || nt->OptionalHeader.SizeOfImage > size) return false;
        return findCode(at, kSigCheck, sizeof kSigCheck) != 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// Whether an executable's file may start at `at`.
bool startsImage(const uint8_t* at) {
    __try {
        return *reinterpret_cast<const uint16_t*>(at) == IMAGE_DOS_SIGNATURE;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

const size_t kTitleSize = 64u << 20;  // the title is far larger than any other DLL of a port

VOID CALLBACK onDll(ULONG reason, const NotifyData* d, PVOID) {
    if (reason != 1 || g_done || !d->BaseDllName || !d->BaseDllName->Buffer || d->SizeOfImage < kTitleSize) return;  // 1: loaded
    size_t len = d->BaseDllName->Length / sizeof(wchar_t);
    // VIctory names its copy of the title victory-image-<hash>.dll, and its forks use their own names; a port may use
    // any other, so what is in it counts as well.
    std::wstring name = lower(std::wstring(d->BaseDllName->Buffer, len));
    bool known = name.find(L"-image-") != std::wstring::npos || isTitle(static_cast<uint8_t*>(d->DllBase), d->SizeOfImage);
    logf(L"%s %.*s, %lu MB", known ? L"title image" : L"not the title:", static_cast<int>(len), d->BaseDllName->Buffer, d->SizeOfImage >> 20);
    if (!known || g_done.exchange(true)) return;
    install(static_cast<uint8_t*>(d->DllBase));
}

// Vice City Studio: a port may also map the title by itself, without the system's loader, which then tells nobody. So
// memory is looked through for it as well, until it is found. The port may hold other copies of the executable, to read
// it: the title is the one whose imports are filled in, which happens just before it runs.
bool bound(const uint8_t* image) {
    const Layout* l = g_layout;
    __try {
        for (DWORD slot : {l->slotW, l->slot2}) {
            if (!slot) continue;
            MEMORY_BASIC_INFORMATION m;
            auto f = *reinterpret_cast<void* const*>(image + slot);
            if (f && VirtualQuery(f, &m, sizeof m) && m.State == MEM_COMMIT && (m.Protect & 0xF0)) return true;  // executable
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return false;
}

// One look through memory: the copies of the executable (`titles`) and the other large images (`others`) not seen before.
void lookThroughMemory(std::vector<const uint8_t*>& titles, std::vector<const uint8_t*>& others) {
    MEMORY_BASIC_INFORMATION m;
    const uint8_t* start = nullptr;
    size_t size = 0;
    auto weigh = [&] {
        if (!start || size < kTitleSize || start == reinterpret_cast<const uint8_t*>(GetModuleHandleW(nullptr))) return;
        for (auto& list : {titles, others})
            if (std::find(list.begin(), list.end(), start) != list.end()) return;
        MEMORY_BASIC_INFORMATION h;
        if (!VirtualQuery(start, &h, sizeof h) || h.State != MEM_COMMIT || (h.Protect & (PAGE_NOACCESS | PAGE_GUARD))) return;
        if (!startsImage(start)) return;  // may become one later
        if (!isTitle(start, size)) { others.push_back(start); return; }
        if (g_done) return;
        if (const Layout* l = g_layout; !l->slotW && !l->slot2) readLayout(start);
        titles.push_back(start);
    };
    for (const uint8_t* at = nullptr; !g_done && VirtualQuery(at, &m, sizeof m) == sizeof m; at = static_cast<uint8_t*>(m.BaseAddress) + m.RegionSize) {
        auto belongs = m.State == MEM_FREE ? nullptr : static_cast<const uint8_t*>(m.AllocationBase);
        if (belongs != start) {
            weigh();
            start = belongs;
            size = 0;
        }
        size += m.RegionSize;
    }
    weigh();
}

// The first of `titles` whose imports are bound is the title: the loader goes in there. Whether it did.
bool installInBound(const std::vector<const uint8_t*>& titles) {
    for (auto t : titles) {
        if (!bound(t) || g_done.exchange(true)) continue;
        logf(L"title image at %p, mapped by the port itself", t);
        install(const_cast<uint8_t*>(t));
        hookFiles();
        return true;
    }
    return false;
}

DWORD WINAPI lookForTitle(void*) {
    std::vector<const uint8_t*> titles;  // copies of the executable found
    std::vector<const uint8_t*> others;
    for (int turn = 0; turn < 12000 && !g_done; turn++) {  // some ten minutes
        Sleep(turn < 2000 ? 5 : 100);
        if (installInBound(titles)) return 0;
        if (turn % 10) continue;
        lookThroughMemory(titles, others);
    }
    if (!g_done) logf(L"the title image was not found: this port maps it in a way this loader doesn't know");
    return 0;
}

}  // namespace

void vcsLog(const wchar_t* fmt, ...) {
    wchar_t line[2048];
    va_list ap;
    va_start(ap, fmt);
    _vsnwprintf_s(line, _TRUNCATE, fmt, ap);
    va_end(ap);
    logf(L"%s", line);
}
uint32_t vcsFindCode(const uint8_t* image, const uint8_t* pattern, size_t size) { return findCode(image, pattern, size); }
uint32_t vcsImportSlot(const uint8_t* image, const char* name) { return importSlot(image, name); }
bool vcsHook(void* target, void* detour, void** original, const wchar_t* what) {
    hook(target, detour, original, what);
    return *original != nullptr;
}

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, void*) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(inst);
    wchar_t path[MAX_PATH];
    GetModuleFileNameW(inst, path, MAX_PATH);
    g_dir = path;
    g_dir.resize(g_dir.find_last_of(L"/\x5C"));
    g_log = _wfsopen((g_dir + kSep + L"vicerpf_mods.log").c_str(), L"w, ccs=UTF-8", _SH_DENYNO);
    findMods(g_dir + kSep + L"rpf", L"");
    wchar_t host[MAX_PATH] = L"";
    GetModuleFileNameW(nullptr, host, MAX_PATH);
    logf(L"mod loader of Vice City Studio, version " VCS_LOADER_VERSION L", in %s", host);
    logf(L"vicerpf_mods: %zu rebuilt files under %s", g_mods.size(), (g_dir + kSep + L"rpf").c_str());
    for (auto& m : g_mods) logf(L"  %s", m.first.c_str());
    // VIctory loads mods before it maps the title image
    auto reg = reinterpret_cast<Register>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "LdrRegisterDllNotification"));
    PVOID cookie = nullptr;
    LONG s = reg ? reg(0, onDll, nullptr, &cookie) : -1;
    logf(L"loader notification: %s", s == 0 ? L"registered" : L"FAILED");
    // larp-more-better loads mods once the title is mapped and its imports bound, just before its first thread starts: the
    // loader has to be in by the time this returns, or the title mounts the rebuilt archives with their signature check on
    std::vector<const uint8_t*> titles, others;
    lookThroughMemory(titles, others);
    if (installInBound(titles)) {
        logf(L"installed before the title runs");
        return TRUE;
    }
    CloseHandle(CreateThread(nullptr, 0, lookForTitle, nullptr, 0, nullptr));
    return TRUE;
}
