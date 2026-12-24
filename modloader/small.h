// The rebuilt files the game has open, small ones included (small.cpp).
#pragma once
#include <windows.h>
#include <string>

namespace vcs {

// A rebuilt file.
struct Rebuilt;

// The rebuilt file at `file`, whose path below the game folder is `rel` (a backslash first). Reads its map when it is small.
Rebuilt* rebuiltFile(const std::wstring& file, const std::wstring& rel);

// Whether the game can be given it: a small one needs the game's own file, in the folder `root` or where it was when the mods
// were installed, as it was then.
bool rebuiltReady(Rebuilt* f, const std::wstring& root);

bool rebuiltSmall(const Rebuilt* f);

// Hooks what reads files. False when small files can't be served; the others can.
bool hookReads();

// `h` is a handle of `f`. The ones opened by path, reopened or duplicated are found without this.
void rebuiltOpened(HANDLE h, Rebuilt* f);

}  // namespace vcs

// from vicerpf_mods.cpp: a line of the log, a hook, and the log of what is read of rebuilt files
void vcsLog(const wchar_t* fmt, ...);
bool vcsHook(void* target, void* detour, void** original, const wchar_t* what);
// hooks made now that go in together, at `vcsHooksIn`: each time, Windows is asked for every thread there is
bool vcsHookLater(void* target, void* detour, void** original, const wchar_t* what);
bool vcsHooksIn();
void vcsLogRead(int id, const wchar_t* file, unsigned long long off, unsigned long n);
