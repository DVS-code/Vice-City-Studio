# What is known about the game, and where it is written down

Most detail lives in the code's own doc comments and in vicerpf's format notes. This page gives the main facts
and says where each is written down in full. Tags: **[game]** means seen in a game run; **[offline]** means
checked on the files or with the tools; **[assumed]** means not checked.

## Where to read first

- `third_party/vicerpf/docs/FORMAT.md`: RPF9 archives, the TOC, its columns and chunks, resources and their
  memory map, models, PSO/PSIN metadata, texture stores. Executable addresses are given for what was traced
  in the game's code. `docs/REFERENCE.md` covers the command line. `VCS-CHANGES.md` lists what we changed in vicerpf.
- The `//!` header of every `backend/src/*.rs` file explains its format and method (kit.rs: outfit files;
  wear.rs: the Outfit Editor; presets.rs: clothes colours; people.rs: characters in colour; parts.rs: car parts;
  car_convert.rs and forza.rs: cars from outside the game and from Forza Horizon; garment.rs and
  garment_source.rs: clothes from outside; mesh_store.rs and geometry_edit.rs: changing model geometry;
  map.rs: the world; sounds.rs, bank.rs, xma.rs, opus.rs, grains.rs: audio).
- `modloader/README.md`: the loader, scripts and gamelink.
- Local only: `IMPORTANT ARTIFACTS - KEEP/findings/FINDINGS-2026-12-11*.md` and `FINDINGS-2026-12-12.md`
  record the first proofs in game (loader under Darner, texture stores, car and character model edits) and the
  dead ends (forge9, VISE).

## Game and ports

- The game is the Xbox Series build (`game_scarlett_master.exe`), run on PC by a port. Darner (`darner.exe`,
  mods in `%LOCALAPPDATA%\darner\mods`; our `winmm.dll` beside darner.exe starts the loader) **[game]**.
  VIctory (`%LOCALAPPDATA%\victory\mods`) **[game]**. Larp (the user picks Larp's own `mods` folder; fixed
  in 0.4.1) **[game]**. VODKA (`%LOCALAPPDATA%\VODKA\mods`, added in 0.5.0) **[assumed: VODKA not seen
  here]**.
- The loader finds the title image by its contents, not its name, so it works under any port that loads DLLs
  from a mods folder **[game, for Darner, VIctory and Larp]**.
- The archive keys come from the user's own executable. vicerpf always needs `--exe`.

## Names and hashes

- Entries are named by **name64** = the low 64 bits of MurmurHash3 x64_128 of the path, lowercase and without the
  extension (`vicerpf hash <text>` prints it and joaat). `data/names.txt` maps hashes back to names.
- **joaat** (32-bit Jenkins one-at-a-time) names archetypes, bones, presets and many metadata fields.
- In the XML forms of metadata, a 64-bit id is shown as the hex of its little-endian bytes
  (`<_0x8BFB6095 hex="1">636f53dd9f659faa</...>` is name64 0xAA9F659FDD536F63). A 32-bit hash is a number or `0x...`.
  Unknown field names show as `_0x<joaat of the name>`.

## Archives (RPF9) and rebuilding

- An archive is a header, an encrypted TOC (chunk directory, chunks, column descriptors, per-entry value
  indexes, values, trailer), then the entries' data. The TOC is a column store: each entry has an index into
  each column's dictionary of values (FORMAT.md, "Sections").
- Entries are **not** sorted by name. Only some entries have a hash32 (joaat) value. Each resource has a location
  value (`COL_LOC_RSC`) that gives its virtual and physical block sizes. The game builds the resource's memory
  map from that value alone.
- Chunk 4 (in 1,398 archives) is a sorted list of u64 hashes. **They are not the entry names** (1 of 476 matched
  in am_utilities.rpf). Column 0x97C27D974803FFEC holds per-entry arrays of u16 indexes into chunk 4, which is
  probably a list of what the entry depends on. Column 0xD07A10F04686160D holds arrays of two floats. Column
  0x90456C0FBC4D5746 is a group tag that the game files entries under **[offline]**.
- vicerpf rebuilds an archive with entries replaced or added (`core/src/write.rs`, `plan`). Replaced entries keep
  their other columns. **Replaced entries are proven in game** (cars, characters, clothes, menus, texture stores,
  map and type files).
- An **added** resource takes the location value of a stock resource of its type, with its own sizes, plus that
  resource's inline and array columns. It copies the first entry of its type, or the entry named by a `VCSLIKE`
  tag at the end of the file. A file must also say where its virtual block ends (`VCSVIRT` tag). Whether the game
  ever loads an added resource is **not proven**: see "Your own models" below.
- `vicerpf mod install` rebuilds the top-level archive with nested ones inside. A levels.rpf mod means writing
  ~76 GB (about 4 minutes). Never point `add`/`replace` at a nested path of the real levels.rpf.

## Metadata (PSO / PSIN)

- `.zmt`, `.ztyp`, `.zmap`, `.zkit` and others are PSO resources. vicerpf turns them into XML and back
  (`*.zmt.xml` etc. in a mod). Items may be added at the end of an array: copy an `<Item>` and set `n`.
  References may not change.
- The game's PSIN index files have a stride (struct size) per type. New items must be padded to it. When this
  was wrong, the game crashed. `kit.rs` (`read_psin`, `finish_psin`, `push`) does it right **[game]**.
- A map file lists the ids of the type files it needs, in an array beside its header (`more_ids` in vicerpf
  `src/pso.rs`). An entity whose archetype comes from a type file not on that list is probably not drawn **[assumed]**; the Map Editor adds the ids it needs.

## The map

- Map files (`.zmap`) live in `<area>_metadata.rpf` archives and come in kinds: `hd`, `lod`, `slod`,
  `instances`, `instances_med`, `instances_long` (and `_hd`/`_lod` variants), `interior`. Entities: `_0xC8A7B90A` =
  the entity's id (name64 hex) and `_0xA023A02C` = the joaat of its archetype.
- Type files (`.ztyp`): archetype list `_0x018A3B1B`, items `_0x82D6FC83`. In each item:
  - **`_0x8BFB6095` = name64 of the model (drawable)**: 474 of 475 in am_utilities.ztyp match an entry **[offline]**.
  - `_0x99D56B7B` is usually the same. `_0x3594390A` is shared by many items, probably a texture dictionary.
  - `name` / `_0x66D9CB52` / `_0xD3C717FC` / `_0x9A77C7C5` = joaat of the archetype's name.
  - Box `_0xD9EF8236` (min) and `_0xE78AA618` (max), centre `_0xD61872FF`, radius `_0x82E8C5DE`, draw distance
    `_0xBF74DFA7`. `guid` and `ID` are unique per item.
- The app's Map Editor reads the world through `map-serve` (backend/src/map.rs) and writes edits into a mod
  (`Services/World/MapEdits.cs`): changed map files, plus the type files they need.
- Edits in game: the edited map and type files are read by the game (loader log) **[game]**. Whether a moved,
  copied or removed object looks right in game **was not yet seen in a frame**.

### Your own models (0.5.0): status and what was tried

The idea: copy the stock drawable `prefab_am_concrete_base_01.zdr` (in
`levels.rpf/levels/americas/props/roadside/am_utilities.rpf`), put the user's .glb geometry in it
(`map-own` in the backend), and add it as a new entry `<name>.zdr` beside the stock one. Then add an archetype for it
to `am_utilities.ztyp`, copied from the stock one with new ids, box and names (`Services/World/OwnModels.cs`), and
place entities that use it in map files.

The test run (Larp, downtown near (-1026, -830)) gave these results:

- The edited map file, the edited type file and the stock block's model were all read. The new entry was never
  read through `ReadFile`, in every run (r20 to r23).
- r21: the new entry got the stock entry's inline columns (group tag) and no hash32, as the stock one. Still 0 reads.
- r22: the **stock** archetype was pointed at the new model's name64. The new entry still had 0 reads, and the
  stock model was still read twice.
- r23: the new entry also got the carrier's dependency arrays (`VCSLIKE`). Still 0 reads.
- **Caveat found afterwards**: the loader log doesn't see DirectStorage reads, and resources are read that way. So
  these counts don't prove the model wasn't loaded. The runs' camera also faced away from the test spot, so no
  frame shows the spot. **Status: unknown.** The user said they would test it in game themselves.
- Next steps: look at frames first (stand at (-1026, -847), heading 0). If the models don't show, log DirectStorage
  requests: VIctory has `VICTORY_DSTORAGE_LOG`; check whether Larp has something similar. Or change the design
  so an own model **replaces** a stock model that no map uses, since replaced entries are proven to load. A
  model's name is not in common.rpf, data.rpf or levels.rpf's own TOC. Where the game looks models up is not found.

## Characters and outfits

- A character's outfits are in its `.zkit` (packs.rpf/packs/base/data/character_kits_streamed.rpf). The
  Outfit Editor writes it, and the index `character_kits_streamed.zmt` with it (kit.rs) **[game]**. Jason wore an
  outfit recoloured blue and white in runs r17/r18.
- Clothes colours come from garment presets (`data/pedgarmentpresets_v2.zmt`, presets.rs).
- Converted clothes (garment.rs): ped clothing drawables have their box 1 m higher in z than their models' boxes
  and vertices (seen on shirtpajama_mr1_000). Bounds must be grown in the drawable's own frame, or the box and
  sphere reach a metre below the feet. With the wrong bounds, converted jerseys made the world render dark with
  huge planes **[game]**. That was fixed in `geometry_edit.rs` `grow_bounds`, but the fix **was not seen in game**.

## Cars

- A vehicle's body is one model skinned to one bone per piece (parts.rs). Parts are moved, removed and
  replaced, with recipes naming the parts (model name64 + bone joaat). Car model edits were proven in game on
  2026-12-11 (findings); check the findings and changelog before assuming any one feature was seen in game.
- Forza Horizon 6 cars: `.carbin` scene + `.modelbin` bundles in the car's zip (forza.rs) **[offline]**.
- Small parts went missing at a distance when the LOD had "no room left": fixed in 0.4.1 **[game]**.

## Menus, scripts and buttons

- Menus are `pause_menu/screens/...zmt` in `data.rpf/data/ui/ui_content.rpf`, with textures in
  `textures.rpf/textures/ui/*.rpf/*.ztd`. Text is in `data.rpf/data/lang/american_final.rpf/global.zldbmt.json`.
- Button actions: the Menu Editor writes `<mods>/vcs/<mod>/actions.txt`, and the loader does what a pressed
  button should do (`modloader/scripts.cpp`).
- Lua: `<mods>/vcs/<mod>/scripts/*.lua`. The API is in `docs/09-scripts.md`. Test runs used `game.ready`, `player.teleport`,
  `player.heading`, `player.outfit`, `game.time` and `game.weather`; the outfit change was seen in frames **[game]**.
  For the others, check the script log lines before relying on them.

## Sound (hidden, deferred)

The Sound Editor is built (sounds.rs, bank.rs, xma.rs, opus.rs, grains.rs, `Views/SoundsPage`) but hidden from the
menu. Its user doc waits in `docs/later/06-sounds.md`. The user asked to leave it for a later update.
