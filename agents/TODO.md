# What still needs adding or fixing

Status after 0.5.0 (2026-12-14). Tick items off here when done, and say how each was checked.
"Test" means a run in TESTING.md's terms. Prefer frames from a game run over log counts.

## Fix or confirm (highest first)

- [ ] **Map Editor, your own models: do they show in the game?** The user is testing this themselves; ask for
  their result first. If they don't show:
  - [ ] Run a game test where the camera faces the spot: stand at (-1026, -847), heading 0, with own models
        placed around (-1028, -826). Look at the frames.
  - [ ] Log DirectStorage requests (VIctory: `VICTORY_DSTORAGE_LOG`; find Larp's equivalent) to see whether the
        new `<name>.zdr` is requested.
  - [ ] If the game never loads an added entry: change own models to **replace** stock drawables that no map
        uses. Find those archetypes by scanning every map file for the archetype hashes. Replaced entries are
        proven to load. Change `OwnModels.cs` (one stock model per own model) and `map-own`.
  - Test: a frame showing the model where it was placed, at two distances (LOD), and after a game restart.
- [ ] **Map Editor edits in game**: move, turn, resize, copy and remove stock objects. The game reads the edited
  map files, but no frame has shown the result. Test: move an object near (-1023, -837) by 8 m, remove another,
  copy a third. Look at the frames, facing them.
- [ ] **Converted clothes bounds** (`geometry_edit.rs` `grow_bounds`, 1 m frame shift): before the fix, converted
  jerseys made the world render dark with huge planes. Test: install an outfit with a converted garment (from
  FH6 or a .glb), and compare frames with the stock outfit. The world must look normal.
- [ ] **VODKA**: check with a VODKA user that `%LOCALAPPDATA%\VODKA\mods` is the folder VODKA loads DLL mods
  from, and that `vodka.exe` is the name to detect. Test: their loader log (`vicerpf_mods.log` in that folder)
  shows rebuilt archives opened.
- [ ] **Menu button actions in game** (Menu Editor, 0.5.0): open a screen, a page, a website, run Lua, start a
  program. Test: a game run with a menu mod, pressing through the script if the API allows, else ask the user.
  Never let a test open a website in the user's browser.

## Add (asked for, not built)

- [ ] **Sound Editor** (car sounds): built and hidden (`SoundsPage`, sounds.rs, `docs/later/06-sounds.md`).
  The user deferred it to a later update. To ship it, show the page, move the doc into `docs/`, and test that a
  replaced engine recording plays in game. Keep the game's sound near zero in tests; check the bank offline.
- [ ] **Own models: collision.** They have none now, so you walk through them. That needs a bounds/collision
  resource (`.zbn` is the likely type, 88,719 in levels.rpf) built for the model. Test: the player stands on it.
- [ ] **Own models: materials** other than the concrete of the stock block (textures from the .glb). Test: a
  textured cube looks right in game.
- [ ] Map Editor: navigation mesh and collision layers are shown read-only. Editing them is not built.

## Housekeeping

- [ ] `IMPORTANT ARTIFACTS - KEEP/findings/`: add a findings note for the 0.5.0 map work (copy KNOWLEDGE.md's
  "Your own models" section with the run numbers), with frames, if the user wants evidence kept.
- [ ] The test hooks are `#if DEBUG` only. Keep new pages testable the same way: a `TestAsync(string[] a)` on
  the page and a `case` in `PartsPage.Test.cs`.
