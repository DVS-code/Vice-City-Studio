// winmm.dll stand-in for Darner: starts the mod loader with darner.exe.
//
// Darner has no mods folder (unlike VIctory), so nothing loads %LOCALAPPDATA%\darner\mods\vicerpf_mods.dll.
// darner.exe imports winmm.dll (timeBeginPeriod only) and winmm.dll is not a KnownDLL, so a winmm.dll beside
// darner.exe is the one Windows loads, before darner.exe's own code runs and long before it maps the title.
// This one loads vicerpf_mods.dll from Darner's mods folder (%DARNER_HOME%\mods, otherwise
// %LOCALAPPDATA%\darner\mods) and forwards every winmm export to System32's winmm.dll.
//
// Darner also starts darner.exe again for work of its own (asking the graphics card what it can do, making
// shaders ahead). The game never runs in those, so the loader stays out of them: each would begin its log anew,
// over the one of the game.
//
// Remove it to go back to stock: delete winmm.dll beside darner.exe. Set GTS_NO_MODLOADER=1 to start Darner
// with it in place but without the loader. Log: winmm_proxy.log in the mods folder, one line per process.
#include <windows.h>
#include <cstdio>
#include <string>

#include "winmm_forwards.h"

namespace {

std::wstring env(const wchar_t* name) {
    wchar_t buf[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(name, buf, MAX_PATH);
    return n && n < MAX_PATH ? std::wstring(buf, n) : std::wstring();
}

std::wstring modsFolder() {
    std::wstring home = env(L"DARNER_HOME");
    if (!home.empty()) return home + L"\\mods";
    return env(L"LOCALAPPDATA") + L"\\darner\\mods";
}

void note(const std::wstring& mods, const wchar_t* what, DWORD err) {
    FILE* f = _wfsopen((mods + L"\\winmm_proxy.log").c_str(), L"a, ccs=UTF-8", _SH_DENYNO);
    if (!f) return;
    SYSTEMTIME t;
    GetLocalTime(&t);
    fwprintf(f, L"%04u-%02u-%02u %02u:%02u:%02u pid %lu: %s (error %lu); command line: %s\n", t.wYear, t.wMonth, t.wDay,
             t.wHour, t.wMinute, t.wSecond, GetCurrentProcessId(), what, err, GetCommandLineW());
    fclose(f);
}

// Whether this darner.exe is one that never runs the game, by its command: the first word after the program's
// name, past Darner's language option. A word not known here gets the loader, as the game may run there.
bool helper() {
    static const wchar_t* const kCommands[] = {
        L"warm", L"preload", L"shaders", L"clear-shaders", L"shader-model", L"hardware-rt", L"play-defaults",
        L"upscaler-check", L"nv-profile", L"get-dlss", L"get-fsr", L"get-d3d12", L"get-mfg", L"pads", L"config",
        L"zip-logs", L"repack", L"inspect", L"census", L"lib-exports", L"shader-info", L"translate",
        L"help", L"-h", L"--help", L"-V", L"--version"};
    const wchar_t* at = GetCommandLineW();
    auto word = [&at] {
        std::wstring w;
        bool quoted = false;
        while (*at == L' ' || *at == L'\t') at++;
        for (; *at && (quoted || (*at != L' ' && *at != L'\t')); at++) {
            if (*at == L'"') quoted = !quoted;
            else w += *at;
        }
        return w;
    };
    word();  // the program
    std::wstring w = word();
    for (;; w = word()) {
        if (w == L"--language" || w == L"--lang") word();  // and its value
        else if (w.rfind(L"--language=", 0) != 0 && w.rfind(L"--lang=", 0) != 0) break;
    }
    for (auto c : kCommands)
        if (w == c) return true;
    return false;
}

}  // namespace

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, void*) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(inst);
    std::wstring mods = modsFolder();
    if (env(L"GTS_NO_MODLOADER") == L"1") {
        note(mods, L"GTS_NO_MODLOADER=1: loader not started", 0);
        return TRUE;
    }
    if (helper()) {
        note(mods, L"a helper of Darner's, not the game: loader not started", 0);
        return TRUE;
    }
    // The loader has to be in before the title image is mapped: it watches DLL loads for it.
    HMODULE loader = LoadLibraryW((mods + L"\\vicerpf_mods.dll").c_str());
    note(mods, loader ? L"vicerpf_mods.dll loaded" : L"vicerpf_mods.dll NOT loaded", loader ? 0 : GetLastError());
    return TRUE;
}
