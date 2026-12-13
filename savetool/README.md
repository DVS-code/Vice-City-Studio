# GTA VI Save Tool (PlayStation 5 + Xbox beta)

An all-in-one GTA VI story-save editor for PS5 that doesn't need a jailbreak. It finds and pairs your PS5, downloads the save over your network, unlocks it with GarlicSaves, edits it (money, levels, ammo, stats, everything), locks it again and sends it back.

- **Use:** `dist\GTA6SaveTool.exe`
- **Build:** `powershell -ExecutionPolicy Bypass -File build.ps1`
- **Run from source:** `python -m gta6save gui`
- **Tests:** `python -m unittest discover -s tests`

Licence: GPL-3.0 (it includes GarlicTransfer's PS5 transfer code).

Wardrobe catalogue (`gta6save/data/wardrobe.json`, `tools/build_wardrobe.py`), vehicle records and the swap recipe
(`gta6save/data/vehicles.json`, `tools/build_vehicles.py`, `gta6save/vehicles.py`), weapon recipes and the add-weapon rows
(`gta6save/data/weapons.json`, `tools/build_weapons.py`, `gta6save/weapons.py`): Based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage). These are modified
versions of parts of Save Garage, kept under its GPL-3.0 additional terms (`gta6save/data/SAVE-GARAGE-NOTICE.txt`). This
tool is not the official Save Garage and NotHGM doesn't make, check or support it. Support the original at
https://savegarage.dev/support. Most vehicle records are built from part lists of the SaveRift native vehicle
catalog (Copyright 2026 SaveRift contributors, Apache-2.0) and Neon Tide by NeonTideVI (GPL-3.0-or-later), as Save
Garage collected them (`gta6save/data/VEHICLE-BUILDS-NOTICE.txt`). Saved outfits (`gta6save/outfits.py`,
`gta6save/data/outfits.json`, `tools/build_outfits.py`) are based on Save Garage's outfit module and data; the blue
fursuit is from gta6-fursuit-save by v.victory (GPL-3.0-or-later). The Progress page (`gta6save/progress.py`) runs Save
Garage's own save engine, version 1.56.2, copied into `gta6save/sg` by `tools/vendor_sg.py` with only its imports made
package-relative (from the source of After Hours Save Lab, an unofficial modified version of Save Garage); its credits
are in `gta6save/data/SAVE-GARAGE-CREDITS.md`. Full documentation is in [`../docs`](../docs/README.md), starting with [07-app-and-api.md](../docs/07-app-and-api.md).
