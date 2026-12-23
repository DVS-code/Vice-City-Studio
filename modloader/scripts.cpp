// Vice City Studio: what the buttons of an edited menu do, and Lua scripts.
//
// Every button of the game's menus can send a named event (ScriptEventOp in a menu's file) to the game's scripts. The
// Menu Editor gives a button a name of its own, VCS_..., and writes beside the mod's files what is to happen:
//   mods\vcs\<mod>\actions.txt    name <tab> url|run|lua <tab> a web address, a program or a script
//   mods\vcs\<mod>\scripts\*.lua  start.lua runs by itself when the game has started
// The function that sends those events is hooked; a name listed here starts what belongs to it, on a thread of its own.
//
// Scripts run on the game's thread, through vcs_gamelink.dll (gamelink/, which brings the game's functions). When that
// DLL doesn't fit the game, scripts still run, without the functions of the game.
#include "scripts.h"

#include <windows.h>
#include <objbase.h>
#include <shellapi.h>
#include <algorithm>
#include <atomic>
#include <cstring>
#include <deque>
#include <memory>
#include <mutex>
#include <vector>

extern "C" {
#include <lauxlib.h>
#include <lua.h>
#include <lualib.h>
}

namespace vcs {
namespace {

std::wstring g_dir;  // mods\vcs

std::wstring wide(const std::string& s) {
    int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    std::wstring w(n, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), n);
    return w;
}

bool readFile(const std::wstring& path, std::string& out) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    LARGE_INTEGER size{};
    GetFileSizeEx(h, &size);
    bool ok = size.QuadPart < (16 << 20);
    if (ok) {
        out.resize(static_cast<size_t>(size.QuadPart));
        DWORD got = 0;
        ok = ReadFile(h, out.data(), static_cast<DWORD>(out.size()), &got, nullptr) && got == out.size();
    }
    CloseHandle(h);
    if (out.size() >= 3 && memcmp(out.data(), "\xEF\xBB\xBF", 3) == 0) out.erase(0, 3);
    return ok;
}

// The game's hash of a name: as written, or of its lower case.
uint32_t joaat(const std::string& s, bool lower) {
    uint32_t h = 0;
    for (unsigned char c : s) {
        if (lower && c >= 'A' && c <= 'Z') c += 32;
        h += c;
        h += h << 10;
        h ^= h >> 6;
    }
    h += h << 3;
    h ^= h >> 11;
    return h + (h << 15);
}

struct Action {
    std::string name, kind, value;
    std::wstring folder;  // the mod's
};

std::vector<std::wstring> modFolders() {
    std::vector<std::wstring> found;
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((g_dir + L"\\*").c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return found;
    do {
        if ((fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && fd.cFileName[0] != L'.') found.push_back(g_dir + L"\\" + fd.cFileName);
    } while (FindNextFileW(h, &fd));
    FindClose(h);
    return found;
}

// Read anew for each press: an action changed in the Menu Editor works without starting the game again.
std::vector<Action> actions() {
    std::vector<Action> all;
    for (auto& folder : modFolders()) {
        std::string text;
        if (!readFile(folder + L"\\actions.txt", text)) continue;
        for (size_t at = 0; at < text.size();) {
            size_t end = text.find('\n', at);
            if (end == std::string::npos) end = text.size();
            std::string line = text.substr(at, end - at);
            at = end + 1;
            if (!line.empty() && line.back() == '\r') line.pop_back();
            size_t a = line.find('\t'), b = a == std::string::npos ? a : line.find('\t', a + 1);
            if (b == std::string::npos) continue;
            all.push_back({line.substr(0, a), line.substr(a + 1, b - a - 1), line.substr(b + 1), folder});
        }
    }
    return all;
}

// ---- what a script can do without the game ----

bool isWebAddress(const std::string& s) {
    return (_strnicmp(s.c_str(), "https://", 8) == 0 || _strnicmp(s.c_str(), "http://", 7) == 0) && s.find_first_of("\r\n\"") == std::string::npos;
}

struct Job {
    enum { Event, Url } kind;
    uint32_t channel, type, name;
    std::string text;
};
std::mutex g_jobLock;
std::deque<Job> g_jobs;
HANDLE g_jobReady = nullptr;

void post(Job job) {
    {
        std::lock_guard<std::mutex> lock(g_jobLock);
        if (g_jobs.size() > 1000) return;
        g_jobs.push_back(std::move(job));
    }
    SetEvent(g_jobReady);
}

// ---- the game side: vcs_gamelink.dll ----

struct Value {
    uint32_t kind, len;
    uint64_t a, b;
};
enum { NIL, INT, NUM, BOOL, TEXT, ENTITY };
using Call = int (*)(const char* name, size_t len, const Value* args, size_t count, Value* out, size_t room);
Call g_call = nullptr;
std::atomic<ULONGLONG> g_lastTick{0};

// ---- Lua ----

struct Script {
    std::wstring folder, file;
    lua_State* co = nullptr;
    int ref = 0;
    ULONGLONG wake = 0;
};
std::mutex g_luaLock;  // one thread at a time: the game's, or the worker while the game side is missing
lua_State* g_lua = nullptr;
std::vector<std::unique_ptr<Script>> g_scripts;
std::mutex g_startLock;
std::vector<std::pair<std::wstring, std::wstring>> g_start;  // (mod's folder, script) to be started
Script* g_current = nullptr;

int entityText(lua_State* L) {
    auto v = static_cast<uint64_t*>(lua_touserdata(L, 1));
    lua_pushfstring(L, "entity %I", static_cast<lua_Integer>(v[0]));
    return 1;
}
int entitySame(lua_State* L) {
    auto a = static_cast<uint64_t*>(luaL_testudata(L, 1, "entity")), b = static_cast<uint64_t*>(luaL_testudata(L, 2, "entity"));
    lua_pushboolean(L, a && b && a[0] == b[0] && a[1] == b[1]);
    return 1;
}

// game_call(name, ...): a function of the game
int gameCall(lua_State* L) {
    size_t len = 0;
    const char* name = luaL_checklstring(L, 1, &len);
    if (!g_call) return luaL_error(L, "the functions of the game aren't available with this version of the game");
    Value args[16]{}, out[8]{};
    int n = lua_gettop(L) - 1;
    if (n > 16) return luaL_error(L, "too many values");
    while (n > 0 && lua_isnil(L, n + 1)) n--;
    for (int i = 0; i < n; i++) {
        Value& v = args[i];
        int at = i + 2;
        switch (lua_type(L, at)) {
            case LUA_TNIL: break;
            case LUA_TBOOLEAN: v.kind = BOOL; v.a = lua_toboolean(L, at); break;
            case LUA_TNUMBER:
                if (lua_isinteger(L, at)) { v.kind = INT; v.a = static_cast<uint64_t>(lua_tointeger(L, at)); }
                else { double d = lua_tonumber(L, at); v.kind = NUM; memcpy(&v.a, &d, 8); }
                break;
            case LUA_TSTRING: {
                size_t size = 0;
                v.a = reinterpret_cast<uint64_t>(lua_tolstring(L, at, &size));
                v.len = static_cast<uint32_t>(size);
                v.kind = TEXT;
                break;
            }
            default: {
                auto e = static_cast<uint64_t*>(luaL_testudata(L, at, "entity"));
                if (!e) return luaL_error(L, "value %d can't be given to the game", i + 1);
                v.kind = ENTITY; v.a = e[0]; v.b = e[1];
            }
        }
    }
    int got = g_call(name, len, args, n, out, 8);
    if (got == -2) return luaL_error(L, "the game isn't running yet");
    if (got == -1) { lua_pushlstring(L, reinterpret_cast<const char*>(out[0].a), out[0].len); return lua_error(L); }
    for (int i = 0; i < got; i++) {
        switch (out[i].kind) {
            case INT: lua_pushinteger(L, static_cast<lua_Integer>(out[i].a)); break;
            case NUM: { double d; memcpy(&d, &out[i].a, 8); lua_pushnumber(L, d); break; }
            case BOOL: lua_pushboolean(L, out[i].a != 0); break;
            case TEXT: lua_pushlstring(L, reinterpret_cast<const char*>(out[i].a), out[i].len); break;
            case ENTITY: {
                auto e = static_cast<uint64_t*>(lua_newuserdatauv(L, 16, 0));
                e[0] = out[i].a; e[1] = out[i].b;
                luaL_setmetatable(L, "entity");
                break;
            }
            default: lua_pushnil(L);
        }
    }
    return got;
}

int waitMs(lua_State* L) {
    lua_Number ms = luaL_optnumber(L, 1, 0);
    if (g_current) g_current->wake = GetTickCount64() + static_cast<ULONGLONG>((std::max)(0.0, (std::min)(ms, 86400000.0)));
    return lua_yield(L, 0);
}

int logLine(lua_State* L) {
    std::string line;
    for (int i = 1; i <= lua_gettop(L); i++) {
        size_t n = 0;
        const char* s = luaL_tolstring(L, i, &n);
        if (i > 1) line += "  ";
        line.append(s, n);
        lua_pop(L, 1);
    }
    vcsLog(L"script %s: %s", g_current ? g_current->file.c_str() : L"", wide(line).c_str());
    return 0;
}

int openWebsite(lua_State* L) {
    std::string address = luaL_checkstring(L, 1);
    if (!isWebAddress(address)) return luaL_error(L, "not a web address: %s", address.c_str());
    post({Job::Url, 0, 0, 0, address});
    return 0;
}

// key_down("F5"), key_down("A"), key_down(0x70): whether a key is held, while the game is in front
int keyDown(lua_State* L) {
    int vk = 0;
    if (lua_isinteger(L, 1)) vk = static_cast<int>(lua_tointeger(L, 1));
    else {
        std::string k = luaL_checkstring(L, 1);
        for (auto& c : k) c = static_cast<char>(toupper(static_cast<unsigned char>(c)));
        static const struct { const char* name; int vk; } named[] = {{"SPACE", VK_SPACE}, {"ENTER", VK_RETURN}, {"TAB", VK_TAB}, {"SHIFT", VK_SHIFT},
            {"CTRL", VK_CONTROL}, {"ALT", VK_MENU}, {"UP", VK_UP}, {"DOWN", VK_DOWN}, {"LEFT", VK_LEFT}, {"RIGHT", VK_RIGHT}, {"INSERT", VK_INSERT},
            {"DELETE", VK_DELETE}, {"HOME", VK_HOME}, {"END", VK_END}, {"PAGEUP", VK_PRIOR}, {"PAGEDOWN", VK_NEXT}, {"BACKSPACE", VK_BACK}};
        if (k.size() == 1 && isalnum(static_cast<unsigned char>(k[0]))) vk = k[0];
        else if (k.size() > 1 && k[0] == 'F' && isdigit(static_cast<unsigned char>(k[1]))) vk = VK_F1 + atoi(k.c_str() + 1) - 1;
        else for (auto& n : named) if (k == n.name) vk = n.vk;
        if (vk <= 0 || vk > 254) return luaL_error(L, "there is no key called %s", k.c_str());
    }
    DWORD pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &pid);
    lua_pushboolean(L, pid == GetCurrentProcessId() && (GetAsyncKeyState(vk) & 0x8000) != 0);
    return 1;
}

// What a script keeps between games: a file of its own name in mods\vcs\<mod>\saved.
std::wstring savedFile(lua_State* L) {
    std::string name = luaL_checkstring(L, 1);
    bool ok = !name.empty() && name.size() < 64;
    for (char c : name) ok = ok && (isalnum(static_cast<unsigned char>(c)) || c == '_' || c == '-');
    if (!ok || !g_current) { luaL_error(L, "a saved name has only letters, digits, - and _"); return {}; }
    std::wstring folder = g_current->folder + L"\\saved";
    CreateDirectoryW(folder.c_str(), nullptr);
    return folder + L"\\" + wide(name) + L".txt";
}
int saveText(lua_State* L) {
    size_t n = 0;
    const char* text = luaL_checklstring(L, 2, &n);
    HANDLE h = CreateFileW(savedFile(L).c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    DWORD put = 0;
    bool ok = h != INVALID_HANDLE_VALUE && WriteFile(h, text, static_cast<DWORD>(n), &put, nullptr);
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    lua_pushboolean(L, ok);
    return 1;
}
int loadText(lua_State* L) {
    std::string text;
    if (readFile(savedFile(L), text)) lua_pushlstring(L, text.data(), text.size());
    else lua_pushnil(L);
    return 1;
}

// donor_of("mycar"): the game's vehicle an add-on car was made of, as its mod says (mods\vcs\<mod>\cars.txt: a line "mycar<tab>zion2"), or nil
int donorOf(lua_State* L) {
    size_t n = 0;
    const char* name = luaL_tolstring(L, 1, &n);
    for (auto& folder : modFolders()) {
        std::string text;
        if (!readFile(folder + L"\\cars.txt", text)) continue;
        for (size_t at = 0; at < text.size();) {
            size_t end = text.find('\n', at);
            if (end == std::string::npos) end = text.size();
            std::string line = text.substr(at, end - at);
            at = end + 1;
            if (!line.empty() && line.back() == '\r') line.pop_back();
            size_t tab = line.find('\t');
            if (tab != n || _strnicmp(line.c_str(), name, n) != 0) continue;
            lua_pushlstring(L, line.data() + tab + 1, line.size() - tab - 1);
            return 1;
        }
    }
    lua_pushnil(L);
    return 1;
}

// include("other.lua"): runs another script of the same mod, and gives what it returns
bool scriptPath(const std::wstring& folder, const std::string& name, std::wstring& path) {
    if (name.empty() || name.find("..") != std::string::npos || name.find(':') != std::string::npos || name[0] == '/' || name[0] == '\\') return false;
    path = folder + L"\\scripts\\" + wide(name);
    return true;
}
int includeFile(lua_State* L) {
    std::string text;
    const char* name = luaL_checkstring(L, 1);
    std::wstring path;
    if (!g_current || !scriptPath(g_current->folder, name, path) || !readFile(path, text)) return luaL_error(L, "there is no script %s", name);
    if (luaL_loadbufferx(L, text.data(), text.size(), ("@" + std::string(name)).c_str(), "t") != LUA_OK) return lua_error(L);
    lua_call(L, 0, LUA_MULTRET);
    return lua_gettop(L) - 1;
}

// A script that never waits would stop the game: it is ended.
void tooLong(lua_State* L, lua_Debug*) { luaL_error(L, "the script ran too long without wait()"); }

const char kPrelude[] = R"lua(
local call, donor_of = game_call, donor_of
game_call, _G.donor_of = nil, nil
local function group(prefix, names)
  local t = {}
  for name in names:gmatch("%S+") do
    local full = prefix .. name
    t[name] = function(...) return call(full, ...) end
  end
  return t
end
game = group("", "notify help subtitle message time freeze_time weather slow_motion traffic explosion waypoint set_waypoint vehicle_names weapon_names")
player = group("player_", "position heading teleport to_waypoint heal invincible wanted weapon vehicle ped enter walk_in outfit wears")
vehicle = group("vehicle_", "repair flip boost speed dirt engine lights door recipe items item shop")
fx = group("fx_", "play list fire")
ped = group("ped_", "spawn outfit")
entity = group("", "position move turn heading delete")
model = group("model_", "info")
types = group("types_", "info keep")
object = group("object_", "spawn near")
camera = group("camera_", "look off")
function native(hash, ...) return call("native", hash, ...) end
function vehicle.spawn_recipe(name, recipe, x, y, z, heading)
  local asked = false
  for _ = 1, 600 do
    asked = asked or call("vehicle_request", name, recipe, x, y, z, heading or 0)
    local car = asked and call("vehicle_made", recipe, x, y, z)
    if car then return car end
    wait(25)
  end
  error("the vehicle didn't come in time", 2)
end
function vehicle.spawn(name, x, y, z, heading)
  local recipe, px, py, pz, way = call("vehicle_plan", name, donor_of(name), x, y, z, heading)
  if recipe then
    local ok, car = pcall(vehicle.spawn_recipe, name, recipe, px, py, pz, way)
    if ok then return car end
    log("vehicle.spawn: " .. tostring(car) .. "; made without a recipe")
  end
  for _ = 1, 400 do
    local car = call("vehicle_spawn", name, px, py, pz, way)
    if car then return car end
    wait(25)
  end
  error("the vehicle didn't load in time", 2)
end
function ped.animation(who, dictionary, clip, again, upper_body, speed)
  if not dictionary then return call("ped_animation", who) end
  for _ = 1, 200 do
    if call("ped_animation", who, dictionary, clip, again or false, upper_body or false, speed or 1.0) then return end
    wait(25)
  end
  error("the animation didn't load in time: " .. tostring(dictionary), 2)
end
function player.animation(...) return ped.animation(call("player_ped"), ...) end
function game.ready()
  local there = 0
  while there < 6 do  -- while the game loads, the player is at the middle of the map
    local ok, x, y = pcall(call, "player_position")
    there = ok and x * x + y * y > 4 and there + 1 or 0
    wait(250)
  end
end
local load_any = load
function load(chunk, name, _, ...) return load_any(chunk, name, "t", ...) end
function to_float(n) return (string.unpack("<f", string.pack("<I4", n & 0xffffffff))) end
)lua";

bool openLua() {
    if (g_lua) return true;
    lua_State* L = luaL_newstate();
    if (!L) return false;
    // no io, os.execute or loading of DLLs: a script that came with a menu has no business on the PC's disk
    const luaL_Reg libs[] = {{LUA_GNAME, luaopen_base}, {LUA_TABLIBNAME, luaopen_table}, {LUA_STRLIBNAME, luaopen_string}, {LUA_MATHLIBNAME, luaopen_math},
                             {LUA_COLIBNAME, luaopen_coroutine}, {LUA_UTF8LIBNAME, luaopen_utf8}, {LUA_OSLIBNAME, luaopen_os}};
    for (auto& lib : libs) {
        luaL_requiref(L, lib.name, lib.func, 1);
        lua_pop(L, 1);
    }
    lua_getglobal(L, LUA_OSLIBNAME);
    for (const char* name : {"execute", "exit", "getenv", "remove", "rename", "setlocale", "tmpname"}) {
        lua_pushnil(L);
        lua_setfield(L, -2, name);
    }
    lua_pop(L, 1);
    for (const char* name : {"dofile", "loadfile"}) {
        lua_pushnil(L);
        lua_setglobal(L, name);
    }
    luaL_newmetatable(L, "entity");
    lua_pushcfunction(L, entityText);
    lua_setfield(L, -2, "__tostring");
    lua_pushcfunction(L, entitySame);
    lua_setfield(L, -2, "__eq");
    lua_pop(L, 1);
    const luaL_Reg own[] = {{"game_call", gameCall}, {"wait", waitMs}, {"log", logLine}, {"print", logLine}, {"open_website", openWebsite},
                            {"key_down", keyDown}, {"donor_of", donorOf}, {"save", saveText}, {"load_saved", loadText}, {"include", includeFile}};
    for (auto& f : own) lua_register(L, f.name, f.func);
    if (luaL_dostring(L, kPrelude) != LUA_OK) {
        vcsLog(L"scripts: %s", wide(lua_tostring(L, -1)).c_str());
        lua_close(L);
        return false;
    }
    g_lua = L;
    return true;
}

void failed(const Script& s, const std::string& why) {
    vcsLog(L"script %s: %s", s.file.c_str(), wide(why).c_str());
    if (!g_call) return;
    std::string text = "Script: " + why.substr(0, 180);
    Value v{TEXT, static_cast<uint32_t>(text.size()), reinterpret_cast<uint64_t>(text.data()), 0}, out[1];
    g_call("notify", 6, &v, 1, out, 1);
}

void startWaiting() {
    std::vector<std::pair<std::wstring, std::wstring>> wanted;
    {
        std::lock_guard<std::mutex> lock(g_startLock);
        wanted.swap(g_start);
    }
    for (auto& [folder, file] : wanted) {
        auto s = std::make_unique<Script>();
        s->folder = folder;
        s->file = file;
        // pressed again while it runs: started anew
        for (auto& old : g_scripts)
            if (old->folder == folder && old->file == file && old->co) {
                luaL_unref(g_lua, LUA_REGISTRYINDEX, old->ref);
                old->co = nullptr;
            }
        std::string text;
        if (!readFile(folder + L"\\scripts\\" + file, text)) {
            failed(*s, "the file can't be read");
            continue;
        }
        s->co = lua_newthread(g_lua);
        s->ref = luaL_ref(g_lua, LUA_REGISTRYINDEX);
        std::string name;
        for (wchar_t c : file) name += c < 127 ? static_cast<char>(c) : '?';
        if (luaL_loadbufferx(s->co, text.data(), text.size(), ("@" + name).c_str(), "t") != LUA_OK) {
            failed(*s, lua_tostring(s->co, -1));
            luaL_unref(g_lua, LUA_REGISTRYINDEX, s->ref);
            continue;
        }
        // globals of its own, over the shared ones
        lua_newtable(s->co);
        lua_newtable(s->co);
        lua_pushglobaltable(s->co);
        lua_setfield(s->co, -2, "__index");
        lua_setmetatable(s->co, -2);
        lua_setupvalue(s->co, -2, 1);
        vcsLog(L"script %s: started", file.c_str());
        g_scripts.push_back(std::move(s));
    }
}

// Runs every script whose time has come. On the game's thread, inside gamelink's tick.
void step() {
    std::lock_guard<std::mutex> lock(g_luaLock);
    {
        std::lock_guard<std::mutex> start(g_startLock);
        if (g_start.empty() && g_scripts.empty()) return;
    }
    if (!openLua()) return;
    startWaiting();
    ULONGLONG now = GetTickCount64();
    for (size_t i = 0; i < g_scripts.size(); i++) {
        Script* s = g_scripts[i].get();
        if (!s->co || s->wake > now) continue;
        s->wake = 0;
        g_current = s;
        lua_sethook(s->co, tooLong, LUA_MASKCOUNT, 50000000);
        int results = 0;
        int state = lua_resume(s->co, nullptr, 0, &results);
        g_current = nullptr;
        if (state == LUA_YIELD) {
            lua_pop(s->co, results);
            continue;
        }
        if (state == LUA_OK) vcsLog(L"script %s: done", s->file.c_str());
        else failed(*s, lua_tostring(s->co, -1) ? lua_tostring(s->co, -1) : "it stopped");
        luaL_unref(g_lua, LUA_REGISTRYINDEX, s->ref);
        s->co = nullptr;
    }
    g_scripts.erase(std::remove_if(g_scripts.begin(), g_scripts.end(), [](auto& s) { return !s->co; }), g_scripts.end());
}

// ---- type files the game must load whole ----
// The game only knows the models of a type file (.ztyp) that it loaded, and it loads one when a map needs it, or at
// start for the ones its data lists; it knows the models maps place without that. A model a mod adds to a type file
// (an own model of the Map Editor) would stay unknown, and the map entity that uses it would be dropped. So the type
// files of the installed mods are asked for and kept, as the game's loader of listed type files does (gamelink's
// types_keep; runs g14 to g17).

std::mutex g_keepLock;
std::vector<std::string> g_keep;  // names without folder or extension, still to be asked for

void findTypeFiles(const std::wstring& dir, std::vector<std::string>& out) {
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((dir + L"\\*").c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        std::wstring name = fd.cFileName;
        if (name == L"." || name == L"..") continue;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            findTypeFiles(dir + L"\\" + name, out);
            continue;
        }
        std::string n(static_cast<size_t>(WideCharToMultiByte(CP_UTF8, 0, name.c_str(), -1, nullptr, 0, nullptr, nullptr)), '\0');
        if (n.empty()) continue;
        WideCharToMultiByte(CP_UTF8, 0, name.c_str(), -1, n.data(), static_cast<int>(n.size()), nullptr, nullptr);
        n.pop_back();  // its NUL
        for (auto& c : n) c = static_cast<char>(tolower(static_cast<unsigned char>(c)));
        for (const char* end : {".ztyp", ".ztyp.xml"}) {
            size_t e = strlen(end);
            if (n.size() > e && n.compare(n.size() - e, e, end) == 0) {
                std::string stem = n.substr(0, n.size() - e);
                if (std::find(out.begin(), out.end(), stem) == out.end()) out.push_back(stem);
            }
        }
    } while (FindNextFileW(h, &fd));
    FindClose(h);
}

// On the game's thread. Tries again on later ticks while the game's store of type files isn't made yet.
void keepTypes() {
    std::lock_guard<std::mutex> lock(g_keepLock);
    if (g_keep.empty() || !g_call) return;
    for (size_t i = 0; i < g_keep.size();) {
        const std::string& name = g_keep[i];
        Value v{TEXT, static_cast<uint32_t>(name.size()), reinterpret_cast<uint64_t>(name.data()), 0}, out[4]{};
        int got = g_call("types_keep", 10, &v, 1, out, 4);
        if (got == -2) return;
        if (got == -1) {
            std::string why(reinterpret_cast<const char*>(out[0].a), out[0].len);
            if (why.find("isn't ready") != std::string::npos) return;
            vcsLog(L"type file %s: not kept: %s", wide(name).c_str(), wide(why).c_str());
        } else {
            vcsLog(L"type file %s: loaded and kept%s", wide(name).c_str(), got > 0 && out[0].a ? L"" : L" (it was already)");
        }
        g_keep.erase(g_keep.begin() + static_cast<std::ptrdiff_t>(i));
    }
}

extern "C" void gameTick() {
    g_lastTick = GetTickCount64();
    keepTypes();
    step();
}

// ---- events of menus ----

using Send = int64_t (*)(void* queue, uint32_t channel, const uint32_t* event);
Send g_send = nullptr;

// event: what happened (a hash), a number, the name (HashParameter)
int64_t hkSend(void* queue, uint32_t channel, const uint32_t* event) {
    if (event && event[2]) post({Job::Event, channel, event[0], event[2], {}});
    return g_send(queue, channel, event);
}

void runJob(const Job& job) {
    static uint32_t lastName = 0;
    static ULONGLONG lastAt = 0;
    static int logged = 0;
    auto open = [](const std::wstring& what, const wchar_t* folder) {
        auto r = reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, L"open", what.c_str(), nullptr, folder, SW_SHOWNORMAL));
        vcsLog(L"  opened %s: %s", what.c_str(), r > 32 ? L"ok" : L"FAILED");
    };
    if (job.kind == Job::Url) {
        open(wide(job.text), nullptr);
        return;
    }
    if (logged++ < 300) vcsLog(L"menu event: channel 0x%08X, 0x%08X, name 0x%08X", job.channel, job.type, job.name);
    for (auto& a : actions()) {
        if (job.name != joaat(a.name, false) && job.name != joaat(a.name, true)) continue;
        ULONGLONG now = GetTickCount64();
        if (job.name == lastName && now - lastAt < 400) return;  // one press can send several events
        lastName = job.name;
        lastAt = now;
        vcsLog(L"button %s: %s %s", wide(a.name).c_str(), wide(a.kind).c_str(), wide(a.value).c_str());
        if (a.kind == "url") {
            if (isWebAddress(a.value)) open(wide(a.value), nullptr);
        } else if (a.kind == "run") {
            std::wstring program = wide(a.value);
            size_t cut = program.find_last_of(L"\\/");
            open(program, cut == std::wstring::npos ? nullptr : program.substr(0, cut).c_str());
        } else if (a.kind == "lua") {
            std::wstring path;
            if (!scriptPath(a.folder, a.value, path)) return;
            std::lock_guard<std::mutex> lock(g_startLock);
            g_start.emplace_back(a.folder, wide(a.value));
        }
        return;
    }
}

DWORD WINAPI worker(void*) {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    for (;;) {
        // without the game side scripts run here
        WaitForSingleObject(g_jobReady, g_call ? INFINITE : 30);
        for (;;) {
            Job job;
            {
                std::lock_guard<std::mutex> lock(g_jobLock);
                if (g_jobs.empty()) break;
                job = std::move(g_jobs.front());
                g_jobs.pop_front();
            }
            runJob(job);
        }
        if (!g_call) step();
    }
}

// Loads vcs_gamelink.dll and gives it the title: its base, and the slots of the title's own imports it calls.
bool linkGame(uint8_t* base, const uint8_t* image, const std::wstring& mods) {
    std::wstring path = mods + L"\\vcs\\vcs_gamelink.dll";
    HMODULE dll = LoadLibraryW(path.c_str());
    if (!dll) {
        vcsLog(L"scripts: %s not loaded (%lu): no functions of the game", path.c_str(), GetLastError());
        return false;
    }
    auto get = [&](const char* name) { return reinterpret_cast<uint8_t*>(GetProcAddress(dll, name)); };
    auto link = get("ZROX_LINK");
    auto fits = reinterpret_cast<int (*)(const uint8_t*, size_t)>(get("vcs_fits"));
    auto import = reinterpret_cast<const char* (*)(size_t)>(get("vcs_import"));
    auto setTick = reinterpret_cast<void (*)(void*)>(get("vcs_set_tick"));
    auto entry = get("zrox_input_hook");
    auto call = reinterpret_cast<Call>(get("vcs_call"));
    if (!link || !fits || !import || !setTick || !entry || !call) return false;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(image + reinterpret_cast<const IMAGE_DOS_HEADER*>(image)->e_lfanew);
    // the link block, as zrox-layout/src/lib.rs has it
    size_t count = 0;
    while (import(count)) count++;
    for (size_t i = 0; i < count; i++) {
        uint32_t slot = vcsImportSlot(image, import(i));
        if (!slot) {
            vcsLog(L"scripts: the game has no %S", import(i));
            return false;
        }
        *reinterpret_cast<uint64_t*>(link + 48 + 8 * i) = reinterpret_cast<uint64_t>(base + slot);
    }
    // it compares memory with the game's own memcmp: after the slots are filled
    if (!fits(image, nt->OptionalHeader.SizeOfImage)) {
        vcsLog(L"scripts: another version of the game: no functions of the game");
        return false;
    }
    *reinterpret_cast<uint64_t*>(link + 16) = reinterpret_cast<uint64_t>(base);
    *reinterpret_cast<uint32_t*>(link + 40) = nt->FileHeader.TimeDateStamp;
    *reinterpret_cast<uint32_t*>(link + 44) = 0 | 1u << 16;
    std::wstring logW = mods + L"\\vcs\\gamelink.log";
    std::string config = "[zrox]\nlog_file = false\nlog_path = \"";
    int n = WideCharToMultiByte(CP_UTF8, 0, logW.c_str(), -1, nullptr, 0, nullptr, nullptr);
    std::string log(n > 0 ? n - 1 : 0, '\0');
    WideCharToMultiByte(CP_UTF8, 0, logW.c_str(), -1, log.data(), n, nullptr, nullptr);
    for (char c : log) { if (c == '\\') config += '\\'; config += c; }
    config += "\"\n";
    if (config.size() < 4096) memcpy(link + 48 + 8 * count, config.data(), config.size());
    // Its tick: the small function around the cheat-code handler, which the game runs each time it reads input. The
    // handler itself is left alone: trainers hook that.
    static const uint8_t kInput[] = {0x48, 0x83, 0xEC, 0x28, 0xE8, 0x07, 0x00, 0x00, 0x00, 0xB0, 0x01, 0x48, 0x83, 0xC4, 0x28, 0xC3,
                                     0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x8B, 0x35};
    uint32_t at = vcsFindCode(image, kInput, sizeof kInput);
    if (!at) {
        vcsLog(L"scripts: the game's input function wasn't found");
        return false;
    }
    void* original = nullptr;
    setTick(reinterpret_cast<void*>(&gameTick));
    *reinterpret_cast<uint32_t*>(link + 12) = 1;  // linked
    // resume is read when the hook runs: no game code runs yet
    if (!vcsHook(base + at, entry, &original, L"input function")) return false;
    *reinterpret_cast<uint64_t*>(link + 24) = reinterpret_cast<uint64_t>(original);
    g_call = call;
    return true;
}

}  // namespace

void start(uint8_t* base, const std::wstring& exe, const std::wstring& dir) {
    static std::atomic<bool> started{false};
    if (started.exchange(true)) return;
    g_dir = dir + L"\\vcs";
    auto folders = modFolders();
    // VCS_KEEP_TYPES=0: not asked for (to test own models that take over placed props without it)
    wchar_t keep[4] = L"";
    if (GetEnvironmentVariableW(L"VCS_KEEP_TYPES", keep, 4) != 1 || keep[0] != L'0') findTypeFiles(dir + L"\\vicerpf\\packages", g_keep);
    if (folders.empty() && g_keep.empty()) return;  // no menu with actions, no scripts, no type files: the game is left as it is
    for (auto& name : g_keep) vcsLog(L"type file %s: to be loaded whole", wide(name).c_str());
    HMODULE mapped = LoadLibraryExW(exe.c_str(), nullptr, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    if (!mapped) {
        vcsLog(L"scripts: the game's executable wasn't read (%lu)", GetLastError());
        return;
    }
    auto image = reinterpret_cast<const uint8_t*>(reinterpret_cast<uintptr_t>(mapped) & ~uintptr_t(3));
    g_jobReady = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    // void send(queue, channel, event): its first instructions
    static const uint8_t kSend[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x78,
                                    0x01, 0x00, 0x00, 0xC5, 0x78, 0x29, 0x84, 0x24, 0x60, 0x01, 0x00, 0x00, 0xC5, 0xF9, 0x7F, 0xBC,
                                    0x24, 0x50, 0x01, 0x00, 0x00, 0xC5, 0xF9, 0x7F, 0xB4, 0x24, 0x40, 0x01, 0x00, 0x00, 0x89, 0xD3};
    uint32_t at = vcsFindCode(image, kSend, sizeof kSend);
    if (at) vcsHook(base + at, reinterpret_cast<void*>(&hkSend), reinterpret_cast<void**>(&g_send), L"menu events");
    else vcsLog(L"menu events: not found in this version of the game");
    linkGame(base, image, dir);
    FreeLibrary(mapped);
    for (auto& folder : folders)
        if (GetFileAttributesW((folder + L"\\scripts\\start.lua").c_str()) != INVALID_FILE_ATTRIBUTES) g_start.emplace_back(folder, L"start.lua");
    vcsLog(L"scripts: %zu mod(s), %zu action(s), functions of the game: %s", folders.size(), actions().size(), g_call ? L"yes" : L"no");
    CloseHandle(CreateThread(nullptr, 0, worker, nullptr, 0, nullptr));
}

}  // namespace vcs
