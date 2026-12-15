# Testing without touching the user's desktop

The user works on this PC while tests run. **Nothing may appear on their screen, move their mouse, take
focus or make sound.** Everything below runs on a hidden desktop or headless. The scripts are in
[test-kit/](test-kit/); copy them to your scratchpad and run them from there.

## Levels of testing, cheapest first

1. **Unit tests** (seconds): `cargo test --release` in `backend/` and in `third_party/vicerpf/`
   (`-p vicerpf-core`), and `modloader/build/Release/harness.exe` (the loader against a fake game). Run them
   after every change there.
2. **Offline checks with the tools** (seconds to minutes): run `gta6ts-core.exe` and `vicerpf.exe` on real
   game files and read their JSON output. Examples:
   - `vicerpf --exe <game exe> --names data/names.txt ls -l --json <archive>`: entries, offsets, sizes, hashes.
   - `vicerpf ... info <archive>`: columns and counts. `cat`, `extract -p <pattern>`, `diff`, `verify`.
   - `vicerpf ... mod check` / `mod install` on a test mod into a **test** mods folder (`--mods <scratch>`).
   - Never let a nested `add` or `replace` target `levels.rpf` itself: that writes a whole 76 GB archive.
     Extract the nested archive with `extract -p` and work on that copy.
3. **The app, on a hidden desktop** (minutes): a Debug build, driven by a file of test commands.
4. **The game, on a hidden desktop** (5 to 10 minutes a run, plus ~4 minutes to install a levels.rpf mod):
   Larp starts the game muted and captures frames itself; a Lua script in the test mod moves the player
   and logs. You look at the frames and the logs.

## The hidden desktop

`test-kit/hidden.ps1 -Script <driver.ps1> -TimeoutSec <n> -Own <app folder>` creates a desktop called
`vcstest`, which is never switched to, and runs the driver there. Anything the driver starts opens on that
desktop. When it ends, it prints the driver's output. It also stops leftover app processes, but only those
whose exe lies under `-Own`, so the user's own copy of the app is left alone. UI automation and
`PrintWindow` in `lib.ps1` are allowed **only** inside that desktop.

## The app with test commands

- Build Debug, because the test hooks (`Views/PartsPage.Test.cs` and each page's `TestAsync`) are `#if DEBUG`:
  `dotnet build app/GTA6TechStudio -c Debug -o <scratch>/appbuild`. Then copy `tools/` and `data/` from a
  `packaging/out/<latest>/app` beside it.
- Write a commands file, one command a line, fields split by `|`. The app runs the commands, then writes
  `<file>.log` with each line's result and `END` at the end. Delete any old log before a run:
  `app-run.ps1` does it.
- Run `powershell -File hidden.ps1 -Script <kit>\app-run.ps1 -Own <appbuild> -TimeoutSec 900`, with
  `KIT_APP`, `KIT_COMMANDS` and `KIT_DATA` set. `KIT_DATA` is a settings folder of the test's own: put a
  `settings.json` there with the game folder and a **test** mods folder, never the user's.
- Useful commands (see the `case "..."` lists in the pages for all of them):
  - `page|MapPage` (any page class) opens a page; `wait|ms`; `shot|name` saves a picture of the window
    beside the commands file.
  - `map|open`, `map|place|x|y|z`, `map|settle|frames`, `map|picture|name`, `map|add|...`,
    `map|own|<file.glb>`, `map|save|<mod>`, `map|reload`, `map|layer|...`, `map|level|...`,
    `map|undo`/`redo`.
  - `outfits|person|...`, `outfits|outfit|...`, `outfits|piece|...`, `outfits|colour|...`,
    `outfits|forza|...`, `outfits|save|...`.
  - `menu|open|...`, `menu|act|...` (button actions), `menu|save|...`; `scripts|new|...`, `scripts|install|...`.
  - `install|<mod>` packages and installs the edit mod; `fopen`/`tset`/`fsave` edit game files.
  - `view|...`, `character|...`, `car|...`, `convert`, `wheel|...`, `uv|...`, `light|...`.
- Look at the pictures with an image viewer tool, and read the `.log`.

## The game

- Use a Larp folder of the test's own (with `bin\larp.exe`), whose mods folder is the test mods folder. Never
  the user's Darner/VIctory/VODKA/Larp setup and never their mods folder.
- Install the test mod: through the app (`install|<mod>`), or directly:
  `vicerpf --exe <game exe> --names data/names.txt mod install <game folder> <mod folder> --mods <test mods>`.
  With a levels.rpf file in the mod this takes ~4 minutes and ~110 GB. Delete `<test mods>/rpf` when done.
- Put the driving script in `<test mods>/vcs/<mod>/scripts/start.lua` (example:
  [test-kit/start.lua](test-kit/start.lua); API in `docs/09-scripts.md`). It waits for `game.ready()`, sets
  noon and sunny weather, makes the player invincible, teleports and turns the player to frame what you test,
  and logs with `log(...)`. Scripts are read from the mods folder at start, so a script change needs no reinstall.
- Run `powershell -File hidden.ps1 -Script <kit>\game-run.ps1 -TimeoutSec 300` with `KIT_LARP` set.
  `game-run.ps1` mutes the game's audio session (`low.cs`), lets Larp write frames to `<larp>\<Shots>`, and
  stops the game process it started when the time is up.
- Frames: `python -I sheet.py <frames folder> <first frame>` makes a 4x3 contact sheet. Look at that rather
  than many single frames.
- Logs: the loader's `vicerpf_mods.log` in the test mods folder has the archives opened, the script log and the
  `ReadFile` reads. `python -I reads.py <log> <listing> <name>` counts reads of given entries. **DirectStorage
  reads are not in it, and models are read that way**: a model with 0 reads may still be loaded. Use frames to
  decide.
- Plan the camera before a run. In past runs the script turned the player away from the objects under test,
  so whole runs showed nothing. The heading is in degrees, with 0 facing north (+y).

## Before you call something done

State what was run and what was seen: "unit tests pass", "frames of run r24 show the tower", "not run in the
game". The user tests too and wants to know exactly what was and wasn't checked.
