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
    `map|undo`/`redo`, `map|click|x|y` (fractions of the view) then `map|fields` (the selection's position, turn
    and size) or `map|field|i|value`.
  - Navigation and Collision layers: `map|walk|pick|x|y`, `map|walk|first`/`second` (the card's buttons),
    `map|walk|whole|on` (what the second button would take), `map|walk|fit|on` (People walk around my changes),
    `map|walk|notes`. `map|save|<mod>` only sets the name, it doesn't copy the old mod as typing a name does: save
    under the new name before `map|own`.
  - Every navmesh tile, about a minute: `cargo test --release layers:: -- --include-ignored` in `backend` with
    `VCS_GAME`, `VCS_WORK` and `VCS_NAMES` set (`VCS_STEP` takes only each so manieth).
  - `outfits|person|...`, `outfits|outfit|...`, `outfits|piece|...`, `outfits|colour|...`,
    `outfits|forza|...`, `outfits|own|<file>|<title>|top`, `outfits|save|...`; `outfits|people|<text>` and
    `outfits|ids` list characters and their outfits' ids (for `player.outfit` in a test script).
    `outfits|settle|seconds` waits until the 3D look is shown (others wait at most 120 s).
  - Each log line ends with how long the step took, `[12.3 s]`.
  - Reading the game ahead (`Services/GameIndex.cs`) starts with the app and works on the test's work folder.
    `index|state`, `index|start`, `index|stop`, `index|done|seconds` (wait until it ends). Set `VCS_NO_INDEX=1`
    (Debug builds) to keep it from starting, e.g. to time the editors as they were before it.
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

## The game through larp-more-better (since 2026-12-20)

The owner's runner is larp-more-better 0.8.0 in `C:\Games\LarpMoreBetter-0.8.0` (Series X, DLSS). It is theirs: never run it, never
write to it. Tests run a copy of their own. The scripts: [test-kit/lmb-run.ps1](test-kit/lmb-run.ps1) and
[test-kit/sh/](test-kit/sh/) (`build.sh`, `app.sh`, `lmbgame.sh`, all reading `KIT_SCRATCH`, your scratchpad).

- **The copy** (about 400 MB; delete it when done): `L=$KIT_SCRATCH/lmb; R=/c/Games/LarpMoreBetter-0.8.0; mkdir -p $L/mods/vcs/rig/scripts;
  cp -r $R/bin $L/; rm -rf $L/bin/logs; cp $R/lmb.toml $R/recomplauncher.json $L/; cp -r $R/data $L/`, then the loader
  `modloader/build/Release/vicerpf_mods.dll` into `$L/mods/` and the game link `gamelink/target/x86_64-pc-windows-msvc/release/vcs_gamelink.dll` into `$L/mods/vcs/`.
  The data folder has the owner's save: the game starts with Jason in a car. Leave other mods of theirs out of the copy.
- **Mods**: install what you test into `$L/mods` (`vicerpf ... mod install <game folder> <mod folder> --mods <$L/mods>`, or the app's
  install with the test settings' mods folder pointed there). A levels.rpf mod takes ~4 minutes; delete `$L/mods/rpf` when done.
- **A run**: `KIT_SCRATCH=<scratch> PAD=<pad>.txt bash agents/test-kit/sh/lmbgame.sh <shots> <seconds> <rig>.lua '<lua set first>'`.
  The script is [rigs/head.lua](test-kit/rigs/head.lua) (noon, frozen time, no traffic, the player at one lot (-2754.6, 827.2), and
  `place(name, ahead, side, turn)`, `view(...)`) followed by the rig: `car.lua` (around and inside `CAR`), `cmp.lua` (a stock cabin
  then the converted one), `lamps.lua` and `wall.lua` (lamps at night), `accel.lua` (drives and logs speed), `dash.lua` (gauges),
  `plates.lua`, `board.lua`, `face.lua` (the player's face), `walk.lua`, `check.lua` (a converted `CAR` beside `STOCK`, default
  comet7: shadows, cabin, 30 and 70 m, lamps at night, every door open; holds the player near the lot, as the save takes him back
  about 10 s in), `stage.lua` (an own model: `SX SY SZ`, holds the car by it, optional `DROP`). The text before it sets globals,
  e.g. `'CAR="zion2"'`. Use `PAD=start.txt` (A at 20/30/40 s only: presses later reload the save). Between runs wait for the last
  game to close (`tasklist`), or the next run finds its log busy.
  `PAD` is a timed controller script (`rigs/*.txt`: `20s press A 100`, `88s trigger r 1.0`), isolated from the owner's controller
  (`LARP_INPUT_SCRIPT_ISOLATE_HOST_PAD`). The runner captures the world every 20 frames into `$L/<shots>`; the rig ends the run
  early by logging `RIG DONE`; the log is `$L/<shots>.log`.
- Never while the owner plays (it takes their GPU): `tasklist | findstr game_scarlett` first. The game script API can't switch the
  player model or spawn a person (so Lucia can't be seen in game).

## Before you call something done

State what was run and what was seen: "unit tests pass", "frames of run r24 show the tower", "not run in the
game". The user tests too and wants to know exactly what was and wasn't checked.

## Part Editor tabs, converted cars and upgrades

- `wheels-tab|on`, `lamps|on`, `upgrades|on` open the tabs (`off`: back to Parts). `reopen|<mod>` opens a saved mod, `open|<vehicle>` a
  stock one (an unknown name ends the script).
- `upgrades|list`, `upgrades|wear|<name>`, `upgrades|bare`, `upgrades|put|<option>` (the spare that is picked into an option), `upgrades|swap`,
  `upgrades|reset`, `upgrades|remove`, `upgrades|hides|<bones>` or `|auto`. `file|<path>|replace` and `part|<vehicle>|<part>|replace` put a model
  in the place of what is selected.
- `look|<yaw>,<pitch>,<distance>,<x>,<y>,<z>` puts the Part Editor's camera anywhere (degrees; yaw 0 = from behind, 180 = from the front; X side, Y up,
  Z back), `hide|<bone>,<bone>` hides what hangs on bones until `undo`: the engine bay is `hide|bonnet,bonnet_mesh` and `look|200,42,2.1,0,0.2,-1.5`.
- A Forza car: `page|CarConverterPage`, `workshop|pack|<zip>`, `workshop|donor|<vehicle>`, `workshop|step|Configure`, `convert`, `state`,
  `save|<mod>`. Then `vicerpf mod check` on the mod's folder.
- Backend tests on the real game: from `backend`, `VCS_GAME`, `VCS_NAMES` set, `cargo test --release --offline <name> -- --ignored --nocapture`.

## Plates, checks, gauges and filming a car

- `plates|on` (`off`), `plates|pick|<part, name or game>`, `plates|text|<text>`, `plates|front|game`, `on` or `off`, `plates|picture|<file>`,
  `plates|fill|on`, `plates|no-picture`, `plates|find|<text>`, `plates|group|<name>`, `plates|move`, `plates|reset`, `plates|frame`.
- `check` says what the Part Editor warns about, `check|fix` presses its button. `workshop|side|keep` or `mirror`: a right-hand-drive cabin.
- Backend scans, ignored by default: `gauges_of_the_cars` (`VCS_CARS`: folders of Forza zips with `;` between, `VCS_OUT`), and
  `instruments_of_the_vehicles`, `driver_sides_of_the_vehicles` on the game.
- A car has working lamps only when it is made from a recipe: `vehicle.spawn_recipe(name, recipe, x, y, z, heading)`, or `vehicle.spawn`, which looks
  for one. `donor_of` needs `mods\vcs\<mod>\cars.txt` for an add-on: install through the app, not with vicerpf alone.
- An unknown button in a Larp input script refuses the whole script, and the game stays on its title screens.
- Needles: with a script's camera the game draws none. For a film the setting 0xB1A44B74 has to be 1 (KNOWLEDGE.md, "Gauges"); that was a
  loader built aside for the test, and is not in the shipped one.

## Tuner sound and deleting mods

- `tuning|heard` waits for the car's recordings and says where they are from. `tuning|run` in a test writes what would be
  played to `<commands>.wav`. After `convert`, send `state` before `save|<mod>`: it waits for the conversion.
- `mods|rows`, `mods|delete|<name>` on ModManagerPage. **Set `Host` to 2 (Custom) and `CustomModsFolder` in the test's
  settings.json, and DARNER_HOME: without them the app uses Darner's real mods folder.**
