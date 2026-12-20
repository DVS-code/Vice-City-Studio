# Building and running

## The parts

| Folder | What it is | Built with | Output |
|---|---|---|---|
| `app/GTA6TechStudio` | The app (WinUI 3, Windows App SDK 1.8, self-contained, unpackaged). The window title and exe are "Vice City Studio"; the project keeps its old name | .NET 8 SDK | `Vice City Studio.exe` |
| `backend` | `gta6ts-core.exe`: models, cars, characters, outfits, map, sounds. The app runs it as a command-line tool (`Services/Backend.cs`), and as a server for the map (`map-serve`) | Rust stable | `backend/target/release/gta6ts-core.exe` |
| `third_party/vicerpf` | Our fork of vicerpf: reads and rebuilds the game's RPF9 archives, packs and installs mods. Changes from upstream are listed in `third_party/vicerpf/VCS-CHANGES.md`. Its `docs/FORMAT.md` is the main reference on the formats | Rust stable | `vicerpf.exe` |
| `modloader` | `vicerpf_mods.dll`: the mod loader the port loads. Swaps rebuilt archives in, runs Lua scripts (`scripts.cpp`), does menu button actions. `proxy/` builds the `winmm.dll` that starts the loader under Darner | CMake + MSVC, MinHook | `modloader/build/Release/` |
| `gamelink` | `vcs_gamelink.dll`: what Lua scripts can do in the game (player, vehicles, time, weather...). Built on Z-ROX (`third_party/zrox`). Only linked when every address fits the running game version | Rust | `gamelink/target/x86_64-pc-windows-msvc/release/` (its `.cargo/config.toml` sets the target) |
| `savetool` | Save Garage engine (Python, not ours) with our host `techstudio_host.py` | embedded Python 3.11 | copied as is |
| `plugins` | Plugin SDK and an example plugin | | |
| `packaging` | `build.ps1` builds everything and the installer (`Setup/`, .NET) | | `dist/Vice City Studio Setup.exe` |
| `docs` | User docs, shown in the app's Docs page | | |
| `data/names.txt` | Name list for vicerpf: turns 64-bit name hashes back into paths | | |
| `tools` | Python helpers: licence list (`rust_licenses.py`), savetool sync, glTF batch edits | | |

## Prerequisites

.NET 8 SDK, Rust stable (MSVC toolchain), CMake with the MSVC C++ build tools, Python 3.11 with pip, and `gh`
(GitHub CLI) for releases. The game is installed at a folder holding `game_scarlett_master.exe`; on the
development PC that is `C:\Games\GTA6\GTA6`.

## Build everything (the installer)

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "<repo>\packaging\build.ps1"            # all of it
powershell -NoProfile -ExecutionPolicy Bypass -File "<repo>\packaging\build.ps1" -SkipTools # reuse the Rust tools and loader
```

Give the script's full path: a relative path fails when the shell is elsewhere. It takes a few minutes, stages
into `packaging/out/<timestamp>/app` and writes `dist/Vice City Studio Setup.exe` (~116 MB). It fails on
purpose if any file holds a path under the builder's user profile.

## Build one part while working

```bash
cd backend && cargo build --release && cargo test --release           # 49 tests, 4 ignored (2026-12-19)
cd third_party/vicerpf && cargo build --release && cargo test --release -p vicerpf-core
cmake -S modloader -B modloader/build -A x64 && cmake --build modloader/build --config Release
modloader/build/Release/harness.exe                                     # loader checks without the game
dotnet build app/GTA6TechStudio -c Release -o <scratch>/appbuild        # the app alone
```

For an app you can test, lay the tools out as the installer does: `<appbuild>/tools/` holds `gta6ts-core.exe`,
`vicerpf.exe`, `vicerpf_mods.dll`, `winmm.dll` (Darner starter), `vcs_gamelink.dll`, `python/`, `savetool/` and
`plugins/`, and `<appbuild>/data/names.txt` the name list (a newer one in `%LOCALAPPDATA%\vicerpf\names.txt` wins). Copying `packaging/out/<latest>/app` to a scratch folder gives you a complete one.

## How the app runs things

- `Services/ToolRunner.cs` finds the tools in `tools/` beside the exe and runs them, capturing output.
- `Services/Vicerpf.cs` wraps vicerpf. Every call passes `--exe <game exe>` (the keys come from it) and
  `--names <names.txt>`.
- `Services/AppSettings.cs` holds the settings: game folder, host (`RuntimeHost`: Darner, Victory, Custom,
  Vodka), mods folder. Mods folders: Darner `%LOCALAPPDATA%\darner\mods`, VIctory `%LOCALAPPDATA%\victory\mods`,
  VODKA `mods` beside the configured `vodka.exe` (the app's `VODKA_HOME` override may point to that folder), Custom =
  the folder the user picks (Larp users pick Larp's own `mods` folder).
- `Services/GameDetection.cs` guesses the host from `darner.exe`, `victory.exe` or `vodka.exe` in the game folder.
- Environment variables for tests: `VCS_DATA` (settings and data folder in place of `%LOCALAPPDATA%`),
  `VCS_DOCUMENTS` (Documents folder in place of the user's real one), `VCS_TEST` (a file of test commands;
  see TESTING.md) and `VCS_UPDATES` (a URL in place of the GitHub releases API).

## How a mod gets into the game

1. An editor writes the changed files into a mod folder, laid out like the archives:
   `<mod>/levels.rpf/levels/.../x.rpf/file.zdr`, with `vicerpf-mod.json` listing them. Text forms are allowed
   (`.zmt.xml`, `.ztyp.xml`, `.zmap.xml`): vicerpf converts them back.
2. `vicerpf mod install <game folder> <mod> --mods <mods folder>` rebuilds every archive those files go into,
   for all installed mods in load order, into `<mods folder>/rpf/`. It writes `.partial` files and swaps them in.
   A mod in `levels.rpf` means a full rebuilt levels.rpf (~76 GB): about 4 minutes and ~110 GB of disk in total.
3. The app copies `vicerpf_mods.dll` into the mods folder (`Vicerpf.InstallLoader`); under Darner also
   `winmm.dll` beside `darner.exe`. When the game opens one of its archives, the loader hands it the rebuilt one.
4. The loader writes `vicerpf_mods.log` beside itself: each archive opened and each `ReadFile` read of a rebuilt
   archive (offset and length). **It does not see DirectStorage reads, and resources (models) are read that way**,
   so a model missing from that log may still have been loaded.
5. Lua scripts and menu actions of a mod live in `<mods folder>/vcs/<mod>/` (`scripts/*.lua`, `actions.txt`).
