<div align="center">
  <img src="app/ViceCityStudio/Assets/logo.png" width="96" alt="Vice City Studio logo">

  # Vice City Studio

  **Modding tools for GTA VI in one Windows app**: vehicles, parts, wheels, characters, outfits, animations, the map, lighting, menus, scripts, game files and saves.

  [**Download**](https://github.com/DVS-code/Vice-City-Studio/releases/latest) · [Documentation](docs/01-start.md) · [Changelog](CHANGELOG.md) · [Report a problem](https://github.com/DVS-code/Vice-City-Studio/issues)
</div>

![The Car Tuning Shop after a dyno pull, with a flame from the exhaust](docs/images/car-tuning.png)

## What it does

| Page | What it does |
|---|---|
| **Vehicle Browser** | Shows every vehicle whole in 3D, in any paint, and exports it |
| **Part Editor** | Moves, turns, resizes, hides, replaces and adds parts, from other vehicles or your own 3D models |
| **Car Converter** | Puts a car model of your own, a FiveM car, a Need for Speed Unbound car or a car from your copy of Forza Horizon 6, onto a car of the game, with its lamps and lights in place |
| **Character Browser** | Shows every character and animal, with outfits, and exports them |
| **Character Converter** | Puts your own rigged character on the body of a character of the game, to wear as a whole outfit |
| **Outfit Editor** | Changes what characters wear, with clothes of the game, of Forza Horizon 6, of GTA V packs or your own 3D models, glasses, masks and jewellery too |
| **Character Editor** | Changes characters' parts and face pictures, with a 3D preview |
| **Car Tuning Shop** | Runs a car on a dyno with its engine's sound; changes torque, gearing, turbo and backfire, and plays engines from your copy of Forza Horizon 6 |
| **Animation Editor** | Plays the game's animations, poses and changes them, adds your own, or puts movement from Blender or Mixamo in their place |
| **Map Editor** | Shows the whole map with its roads, lights, collision and navigation, at any time of day; moves, copies, removes and adds objects; changes how they look and are shaped; redoes the inside of buildings; changes where people walk and what is solid |
| **Menu Editor** | Changes menus and HUD on a picture of the screen, and what the buttons do: open a website, run a script, start a program |
| **Scripts** | Lua scripts that run in the game, from a button or by themselves |
| **Lighting Editor** | Changes the light of every weather, and the colour, brightness and reach of car lights |
| **Backfire Editor** | Changes the colour, size and duration of every car's backfire flame, and gives the pops Forza Horizon 6's backfire sounds |
| **Sound Editor** (beta) | Changes what vehicles sound like: another vehicle's sounds or recordings of your own |
| **Livery Editor** | Puts your own pictures on a car's paint and windows, or paints the whole car as one picture, and changes or adds window stickers, and replaces the liveries of the tuning shops |
| **Wheel Editor** | The Part Editor's Wheels tab: other rims, tyres, rim colours, sizes, camber, stance and ride height |
| **UV Editor** | Moves the parts of a model on its texture |
| **File Editor** | Edits data (XML), texts and textures |
| **Archive Browser** | Browses, converts and extracts the game's files |
| **3D Viewer** | Opens `.glb`, `.gltf` and zipped models |
| **Model Swap** | Replaces one model with another, or with your own version from Blender |
| **Mod Manager** | Installs and removes mods |
| **Asset Library** | Mods and plugins of others on vicecitymodz.com, and a place to share yours |
| **Save Editor** | Edits saves of the PC port, PS5 and Xbox (beta) |
| **Neon** | An AI helper that does things in the app for you, with a Claude API key of your own |
| **Plugins** | Adds tools made by others, from vicecitymodz.com or a file, in Python, .NET or any other language |

| Part Editor | Map Editor |
|---|---|
| ![The Part Editor with a car's doors, hood and trunk open](docs/images/part-editor.png) | ![The Map Editor over the city](docs/images/map-editor.png) |
| **Livery Editor** | **Animation Editor** |
| ![The Livery Editor with stripes and a number on a car](docs/images/livery-editor.png) | ![The Animation Editor with a pose being turned by hand](docs/images/animation-editor.png) |
| **Character Editor** | **Outfit Editor** |
| ![The Character Editor with a character's face](docs/images/character-editor.png) | ![The Outfit Editor with a character's clothes](docs/images/outfit-editor.png) |
| **Menu Editor** | **Home** |
| ![The Menu Editor with new words on the pause menu](docs/images/menu-editor.png) | ![The Home page with all the tools](docs/images/home.png) |

## Install

You need Windows 10 or 11 (64-bit) and your own copy of GTA VI (the Xbox Series build), run on the PC through Darner, VIctory, VODKA or Larp.

1. Download **Vice City Studio Setup.exe** from [Releases](https://github.com/DVS-code/Vice-City-Studio/releases/latest) and run it. Everything is included, and no administrator rights are needed.
2. Windows may say it doesn't know the app, because it isn't signed: **More info**, then **Run anyway**. To check your download first, compare its SHA-256 with the one on the release page.
3. Open the app, go to **Game Setup** and press **Set up**.

To remove it, use Windows' list of apps. Your mods and settings stay.

## Guides

- [Cars in Blender](docs/07-editing-cars.md): how the game's cars are put together, and how to reshape one or its interior
- [Car Converter](docs/07-cars.md): preparing a car model of your own
- [Car Tuning Shop](docs/09-tuning.md): change a car's handling and compare dyno runs
- [Backfire](docs/09-tuning.md#backfire), in the Car Tuning Shop: the flame's colour, size and how long it lasts, and Forza's backfire sounds, seen and heard on the dyno
- [Animation Editor](docs/11-animations.md): play, pose and change clips, add your own, or import an animation
- [Map Editor](docs/09-map.md): edit pedestrian navigation and collision
- [Outfit Editor](docs/11-outfits.md): put your own pictures on clothes
- [Character Editor](docs/11-characters.md): change face pictures and add tattoos
- [Scripts](docs/09-scripts.md): what Lua scripts can do in the game
- [Making plugins](docs/17-making-plugins.md): bring your own tool or library into the app
- [Neon](docs/19-neon.md): the AI helper that works in the app with you
- [Fixing problems](docs/20-fixing-problems.md): what goes wrong most often, and what to do

## Good to know

- **Story mode only.** The mod loader turns off the game's check of archive signatures, in memory and only while the game runs. Don't take mods online.
- **The game's archives are never changed.** Mods lie in a folder of their own and can be removed in the Mod Manager. The loader adds one file, `winmm.dll`, to the game folder.
- **Scripts and programs of others.** A mod can bring scripts, and buttons that start a program. The app tells you before it installs one. Only install what you trust.
- **Keep copies of your saves.** The Save Editor makes a backup before each change, but editing saves is at your own risk.
- **PS5 saves go to an online service.** Only GarlicSaves can unlock them, so your save file and PSN account ID are sent there when you use that page.
- In the Part Editor, the textures of an imported model aren't carried over; the part takes a material of the game. The Car Converter keeps them. Collisions keep a vehicle's old shape.

This is an early version. Please [report](https://github.com/DVS-code/Vice-City-Studio/issues) what doesn't work.

## Build it yourself

Needs the .NET 8 SDK, Rust (stable), CMake with the MSVC build tools, and Python 3.11.

```
powershell -ExecutionPolicy Bypass -File packaging\build.ps1
```

This builds the tools, the mod loader, the app and the installer, `dist\Vice City Studio Setup.exe`. For work on the app alone, run it once, then use `dotnet build` in `app\ViceCityStudio`.

| Folder | What is in it |
|---|---|
| `app` | The Windows app (C#, WinUI 3) |
| `backend` | `gta6ts-core`: reads and writes models (Rust) |
| `modloader` | The mod loader, which also runs the scripts, and its starter for Darner (C++) |
| `gamelink` | What scripts can do in the game (Rust) |
| `savetool` | The engine of the Save Editor (Python) |
| `third_party/zrox` | Z-ROX, the mod runtime that `gamelink` is built on (Rust) |
| `third_party/vicerpf` | vicerpf with a few changes: archives, conversion and building mods (Rust) |
| `plugins` | The helper for plugins in Python, and the example new ones start from |
| `data` | The list of the game's file names |
| `docs` | The documentation, also shown in the app |
| `packaging` | The installer and the script that builds everything |
| `tools` | Scripts for development |

## Licence and credits

[GPL-3.0](LICENSE). Vice City Studio stands on the work of many others: see [Credits](docs/15-credits.md) and [Third-party notices](THIRD_PARTY_NOTICES.md).

Based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage)

That is for the Save Editor. It is a modified version of parts of Save Garage, not the official one, and NotHGM doesn't make, check or support it. You can support the original at https://savegarage.dev/support.

A fan project, not affiliated with Rockstar Games, Take-Two Interactive, Sony or Microsoft. It contains no files or keys of the game.
