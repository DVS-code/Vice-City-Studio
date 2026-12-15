// Vice City Studio: what the buttons of an edited menu do, and Lua scripts (scripts.cpp).
#pragma once
#include <cstdint>
#include <string>

namespace vcs {

// `base`: the running title. `exe`: its executable on disk (where its import table can be read). `dir`: the mods folder.
// Called when the title's imports are bound, before any of its code runs.
void start(uint8_t* base, const std::wstring& exe, const std::wstring& dir);

}  // namespace vcs

// from vicerpf_mods.cpp
void vcsLog(const wchar_t* fmt, ...);
uint32_t vcsFindCode(const uint8_t* image, const uint8_t* pattern, size_t size);
uint32_t vcsImportSlot(const uint8_t* image, const char* name);
bool vcsHook(void* target, void* detour, void** original, const wchar_t* what);
