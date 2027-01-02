cmake_minimum_required(VERSION 3.21)
project(vicerpf_mods CXX C)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")  # no VC++ redist needed
add_compile_definitions(NOMINMAX WIN32_LEAN_AND_MEAN)
include(FetchContent)
FetchContent_Declare(minhook GIT_REPOSITORY https://github.com/TsudaKageyu/minhook.git GIT_TAG v1.3.3)
FetchContent_GetProperties(minhook)
if(NOT minhook_POPULATED)
  FetchContent_Populate(minhook)  # v1.3.3 has no CMake build of its own
endif()
add_library(minhook STATIC ${minhook_SOURCE_DIR}/src/buffer.c ${minhook_SOURCE_DIR}/src/hook.c
  ${minhook_SOURCE_DIR}/src/trampoline.c ${minhook_SOURCE_DIR}/src/hde/hde64.c)
target_include_directories(minhook PUBLIC ${minhook_SOURCE_DIR}/include)

# Vice City Studio: Lua (MIT) for the scripts a menu's buttons start (scripts.cpp)
FetchContent_Declare(lua GIT_REPOSITORY https://github.com/lua/lua.git GIT_TAG v5.4.7)
FetchContent_GetProperties(lua)
if(NOT lua_POPULATED)
  FetchContent_Populate(lua)
endif()
file(GLOB LUA_SOURCES ${lua_SOURCE_DIR}/*.c)
list(FILTER LUA_SOURCES EXCLUDE REGEX "/(lua|onelua|ltests)[.]c$")
add_library(lua STATIC ${LUA_SOURCES})
target_include_directories(lua PUBLIC ${lua_SOURCE_DIR})

add_library(vicerpf_mods SHARED vicerpf_mods.cpp scripts.cpp small.cpp)
target_link_libraries(vicerpf_mods PRIVATE minhook lua shell32 ole32 user32)
target_compile_options(vicerpf_mods PRIVATE /W4 /EHsc)

# Vice City Studio: tells what is wrong with a script, before the game runs it (check/luacheck.cpp)
add_executable(vcs_luacheck check/luacheck.cpp)
target_link_libraries(vcs_luacheck PRIVATE lua)
target_compile_options(vcs_luacheck PRIVATE /W4 /EHsc)

# A check without the game: build/Release/harness.exe build/Release (see test/harness.cpp)
add_library(fakegame SHARED test/fakegame.cpp)
set_target_properties(fakegame PROPERTIES OUTPUT_NAME "victory-image-test")
add_executable(harness test/harness.cpp)

# Vice City Studio: winmm.dll beside darner.exe starts vicerpf_mods.dll from Darner's mods folder (proxy/winmm_proxy.cpp)
add_library(winmm_proxy SHARED proxy/winmm_proxy.cpp)
set_target_properties(winmm_proxy PROPERTIES OUTPUT_NAME "winmm")
target_compile_options(winmm_proxy PRIVATE /W4)
