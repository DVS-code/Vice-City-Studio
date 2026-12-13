# Vendored code

`poc/` is the PS5 Data Transfer implementation from **GarlicTransfer 0.4.14** by earthonion and contributors
(https://github.com/earthonion/GarlicTransfer), licensed **GPL-3.0**. It is included unmodified, except that
`poc/dt_discovery.py` ignores Windows `WinError 10054` (ICMP port unreachable) during console discovery and an
empty `poc/__init__.py` was added for packaging. Because this tool includes GPL-3.0 code, the whole tool is
distributed under GPL-3.0 (see ../../LICENSE).


## Cheat unlock mapping (gta6save/data/unlocks.json, "cheats")

From EizoVoid's GTA-VI-61-CheatCodes-Unlocker (GPL-3.0), https://github.com/Eizovoid/GTA-VI-61-CheatCodes-Unlocker,
src/cheats.csv: each cheat's name, its id in the save's unlock catalog, its challenge tracker and its button sequence.
Copyright stays with its author.

## Clothing names (gta6save/data/unlocks.json, "garments")

Generated from the clothing model names in ahmed605/GTA6-StringsDatabase (ArchiveItems.txt, MIT) and kept only when the
name's hash appears in a real save. asm512/gta6-name-recovery (MIT) and tarekmania/gta6-namehash (MIT) were checked too.

## Extra names (gta6save/data/names.json, from ref/atlas)

Names are only kept when their joaat hash is present in a real save. Sources: openrage's GTA VI script name lists
(https://github.com/ragetools/openrage, MIT), Save Garage's engine tables (https://github.com/NotHGM/save-garage,
GPL-3.0, by NotHGM), strings in the game exe, and our own dictionary search. See docs/13-save-atlas.md.
