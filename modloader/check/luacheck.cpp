// vcs_luacheck.exe <file.lua> <name>: whether Lua takes the file, without running it. What is wrong, such as
// "name:3: '=' expected near 'x'", goes to standard output; the exit code is 1 then. The same Lua as in scripts.cpp.
#include <cstdio>
#include <string>
extern "C" {
#include "lauxlib.h"
#include "lua.h"
}

int wmain(int argc, wchar_t** argv) {
    if (argc < 3) return 2;
    FILE* f = nullptr;
    if (_wfopen_s(&f, argv[1], L"rb") || !f) return 2;
    std::string text, name = "@";
    char part[4096];
    for (size_t n; (n = fread(part, 1, sizeof part, f)) > 0;) text.append(part, n);
    fclose(f);
    for (const wchar_t* c = argv[2]; *c; ++c) name += *c < 128 ? static_cast<char>(*c) : '?';
    lua_State* L = luaL_newstate();
    if (!L) return 2;
    bool good = luaL_loadbufferx(L, text.data(), text.size(), name.c_str(), "t") == LUA_OK;
    if (!good) puts(lua_tostring(L, -1));
    lua_close(L);
    return good ? 0 : 1;
}
