# Architecture

OpenVI is a Tauri 2 desktop app: a Rust backend that touches the file system and decodes game formats, and a React UI
that talks to it through Tauri commands. Everything runs locally.

```mermaid
flowchart TB
  subgraph ui["React UI (apps/desktop/src)"]
    explorer["Explorer<br/>tree · grouped list · path bar · filter"]
    viewers["Viewers (planned)<br/>3D · texture · text · audio"]
    search["Search and data-mining views (planned)"]
  end
  subgraph backend["Rust backend (apps/desktop/src-tauri)"]
    fs["fs: list_dir<br/>confined to the opened folder"]
    adapter["openvi-formats crate<br/>the only caller of the engines"]
    indexer["index.rs<br/>index_game · search_index"]
  end
  engine["openvi-engine<br/>OpenVI's own reader"]
  sixng["sixng-core<br/>GPL-3.0-only, being replaced"]
  db[("openvi-index<br/>SQLite + FTS5, per game folder")]

  explorer -- invoke --> fs
  viewers -- invoke --> adapter
  search -- invoke --> indexer
  adapter --> engine
  adapter --> sixng
  indexer --> adapter
  indexer --> db
```

## Decisions

| Decision                                                    | Why                                                                                                                                                                                                                           |
| ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Explorer first, in the OpenIV tradition                     | It is the tool people expect; data-mining views are built on top of it, not instead of it.                                                                                                                                    |
| Tauri 2 + React                                             | Small native binaries on all three desktop OSes; the UI is web code.                                                                                                                                                          |
| `sixng-core` as a Rust library, pinned to one commit        | It already decodes RPF9 resources, models (glTF), textures, text, placements and metadata. Linking it gives fast, on-demand previews from one executable.                                                                     |
| One adapter module is the only code that calls `sixng-core` | SixNG changes several times an hour; an update then touches one module.                                                                                                                                                       |
| OpenVI's own engine, `openvi-engine`, replaces `sixng-core` | Speed where SixNG is slow (it reads 4 MB of the archive for a stream of 3 KB, and each map file three times), and no dependency. A module is adopted once it gives the same results on a real install; see [Engine](#engine). |
| GPL-3.0-only                                                | Required by `sixng-core`, and it keeps OpenVI and its forks open.                                                                                                                                                             |
| A local SQLite index with full-text search                  | Archives have no readable table of contents, so content is found by scanning once; the index makes every later search instant. One index per game version allows diffs between updates.                                       |

Alternatives considered: driving `sixng-cli` as a separate process (simpler, but slow full exports and per-preview
process launches), and writing new decoders from scratch (months of work SixNG has already done).

## What the encrypted table of contents means

An RPF9 archive is like a zip: an index (names, folders, offsets, sizes) followed by the data. The data blocks are
plain zlib; the index is encrypted, and OpenVI does not decrypt it ([LEGAL.md](LEGAL.md)). So:

1. Inside an archive there is no original folder tree. Resources are found by scanning the data and grouped by type.
2. Names are recovered where the data carries them (models store their own name) or by matching hashes against known
   names. Each newly recovered name applies to the whole index.
3. Opening a game folder the first time means one indexing pass; afterwards the index answers.
4. Writing archives would mean rewriting the encrypted index, so modding is out of scope until a PC compatibility
   layer can substitute files at read time.

## Explorer today

`list_dir(root, path)` returns the entries of one folder (folders, then `.rpf` archives, then other files), the
breadcrumb from the opened folder down, and each folder's item count. The backend canonicalises both paths and
refuses any path outside the opened folder. Symbolic links and dot-files are left out.

`open_archive(root, path)` returns the same `Listing` for an `.rpf`: one `resource` entry per carved resource (name
or offset, type, inflated size, offset), sorted by type then name, and the breadcrumb ends on the archive. The first
opening scans the archive and emits `archive-progress` events (`carving` in bytes, then `naming` in resources); the
scan is cached in the app cache folder (`archives/`), so later openings answer at once. The list renders only the
visible rows (fixed row heights), for archives of hundreds of thousands of resources.

## Navigation

`lib/places.ts` (tested) describes everywhere Back and Forward can lead: a list, search results, a document over
its list, a section, an item of a section. `App.tsx` keeps one history of places; the path bar, Up, the tabs and the
shortcuts all go through `go(place)`. A section opened once stays mounted (`<Activity>`), so its selection and scroll
are there when one comes back; `useSection` loads a section's data once per game folder and offers a retry, shown by
`ErrorPanel` (`lib/problem.ts` says what a failure most likely comes from). The filter text is per section.

## Engine

`crates/openvi-engine` is OpenVI's own reader of the game's files. It replaces `sixng-core` module by module, from what
SixNG established of the formats (credited in `THIRD_PARTY_NOTICES.md`); only `openvi-formats` calls it.

- `read`: an archive open once for every thread (`openvi_formats::source` keeps them), each stream read exactly
  (positioned reads) and inflated in one call to the size the scan found.
- `resource`: system and graphics pages, the page beside the streams of a metadata resource.
- `meta`: metadata resources by their own schema, fields by the hash of their names, without building JSON.
- `map`: map files: entities (placement, level of detail, parent, distances), prop batches and their instances,
  archetypes.
- `links`: which entity stands for which (the parent file found by name, region or position, then by fit).

A module is adopted when a comparison on a real install gives the same output. Map files (the world's tree and its
batches) were the first: on install 1.0.2.1, 26,922 map files read the same (313,000 entities, 3.7 million batch
instances) 7.5 times faster, and the world's tree came out byte for byte the same, built in 25 s instead of about ten
minutes. Still read through `sixng-core`: the scan of archives, models and their export to glTF, textures and their
stores, characters and outfits, animations, audio, text, shaders, vehicles, weapons, cutscenes, collision and
navigation meshes, names.

## Formats adapter

`crates/openvi-formats` is the only crate that depends on `sixng-core` (pinned to one commit, without libopus). It
exposes its own types, so a SixNG update stops there:

- `read_header(path)`: the plain part of an RPF9 header (where the data starts, announced entry count, whether the
  table of contents looks encrypted).
- `scan_archive(path, archive_id, cache_dir, progress)`: carves the zlib streams of the data area into
  `ArchiveEntry` values (offset, sizes, `ResourceKind`). The scan is streamed, runs in parallel 256 MiB segments,
  checkpoints each segment in `cache_dir` and is read back from there until the archive changes. A second pass
  reads the name each RAGE resource carries in its own data (`<name>.#<tag>`; the tag gives the type: drawable,
  fragment, drawable or texture dictionary) and is cached with the scan.
- `resource_details(path, archive_id, cache_dir, offset)`: one scanned resource with its stream count and the
  textures it holds (texture dictionaries, and models with embedded textures).
- `texture_png(..., offset, index, max_size)`: one texture decoded (Xbox tiling removed, BCn and plain formats) and
  encoded as PNG, at the largest mip that fits `max_size`.
- `resource_text(..., offset, max_bytes)`: the start of an XML or plain-text resource.
- `catalog::vehicle_catalog(game_root, work_dir, progress)`: scans `packs.rpf` and `data.rpf` if needed, then lets
  SixNG decode the vehicle tables (`vehicles::build`) and the handling records (`pso::export_handling`) into
  `<work>/catalog`, and joins them into one row per model (`vehicle_rows`, tested on hand-written JSON).
  The work folder is SixNG's layout: scans in `<work>/index`, which is the app's scan cache.
- Feature `fixtures`: a synthetic archive (DDS, PNG, XML, a named fragment, a texture dictionary holding one 64×64
  texture) for the tests of other crates.
- `model::model_glb(game_root, work_dir, archive_id, offset)`: a drawable, fragment or drawable dictionary exported
  by SixNG (`export_many`) to `<work>/models/.../model.glb`, PNG textures beside it; an earlier export is reused.
- `model::vehicle_glb(game_root, work_dir, model, config, progress)`: a vehicle of the catalog in one spawn
  configuration with its wheels (`vehexport::export_vehicle`, models from `levels.rpf`), to `<work>/vehicles`.

All of them read the scan cache: a resource is reached by its archive and offset. Hash → name lookups
(`sixng_core::names`) are not wired yet.

## Viewers

Selecting a resource opens the properties panel (`PropertiesPanel.tsx`): archive, offset, sizes, streams, sub type
and tag; the textures a resource holds, listed with a PNG preview (`texture_preview` returns raw bytes through
`tauri::ipc::Response`, shown through an object URL). Details load
150 ms after the selection settles, because loading a model inflates all of it.

Double-clicking (or Enter on) a loose file, or an XML, text or PNG resource, opens the document view
(`DocumentView.tsx`) in place of the list; Back, Up or Backspace close it. Loose files go through `file_preview`
(images by extension; otherwise text when the first 8 KB hold no NUL and valid UTF-8; else binary) and
`file_bytes`. Text shows in Monaco, read-only (`CodeView.tsx`): bundled locally, never from a CDN, and loaded with
`import()` on the first document, so it costs nothing at start-up. Its theme uses the colour tokens; XML and JSON can
be laid out (`lib/prettify.ts`), and the language is picked from the extension or the first characters.

Models (drawables, fragments, drawable dictionaries) open in the 3D view (`ModelView.tsx`, `lib/scene.ts`):
three.js, loaded with `import()` like Monaco, orbit controls, the model standing on a grid at the origin (glTF is
Y-up, in metres), reframe, and five render modes (Lit, Unlit, Clay, Normals, Wire: `RenderMode`). `model_preview` and `vehicle_preview` return the path of the GLB SixNG
wrote; the frontend loads it with `convertFileSrc` through Tauri's asset protocol, which is scoped to
`$APPCACHE/work/models` and `$APPCACHE/work/vehicles`, because the GLB names its PNG textures by relative path.

## Catalogs

`catalog.rs` (app) builds the vehicle catalog: it scans `packs.rpf` and `data.rpf` with the per-archive lock and
records them in the index (progress as `catalog-progress` events), then calls `openvi_formats::catalog`. The view
(`VehiclesView.tsx`) is a sortable table narrowed by the filter box, exported as CSV or JSON through the save dialog
and `save_export` (writes `.csv` and `.json` only). The frontend keeps one catalog per game folder per session.

Sections (`SectionTabs.tsx`) switch between the explorer and the catalogs; a catalog takes the whole width. The
Characters section (`characters.rs` in the app, `openvi_formats::characters`) lists what `sixng_core::outfit` can
assemble from `packs.rpf`, the parts of one by slot, and exports a look (a set of part offsets) with
`outfit::export_outfit` into `<cache>/work/characters/<sources>/<name>_<look hash>/`, reused until `packs.rpf` or a
texture store changes. Every ped model of the game's outfit list is listed too (`pedlook::listed_models`, named
from `packs.rpf` and the text of `data.rpf`); a model without parts named after it wears the parts of the outfits
`pedlook::look` gives it (`character_parts` returns the parts and the outfits). The 3D view's animation bar plays any animations a GLB carries (`THREE.AnimationMixer`).

The Animations section (`animations.rs` in the app, `openvi_formats::animations`) lists the clip dictionaries of
`anim.rpf` (`sixng_core::anim::dictionaries`, cached in `<work>/index/anim.clipdicts.json`, dropped when `anim.rpf`
is newer) and their clips; a clip plays through `character_glb` with a clip, which hands it to `export_outfit`
(bone tracks on the joints of the same name; `anim_only` for the skeleton alone). The look folder's name includes
the clip, and its sources `anim.rpf`'s state.

## Audio, cutscenes, map

- `openvi_formats::audio`: `sixng_core::audio` scans `audio.rpf` for its banks once (index in `<work>/index`, kept
  in memory); a stream becomes Ogg Opus (Opus, a music stream's first stem) or WAV (PCM) bytes, played through an
  object URL (`media-src blob:` in the CSP) and saved as they are.
- `openvi_formats::cutscenes`: `sixng_core::cutscene` catalogs the story pack (`pack/story000/story000.rpf`); the
  cast is named from every indexed archive and the assemblable characters (list kept in memory). A cast member plays
  a scene through `characters::assemble` with `ClipSource::Loaded` (the scene's dictionary, sections joined).
- `openvi_formats::map`: every map file of `levels.rpf` (`meta7a::map_file`) read into 16 bytes an entity (x, y, z,
  model index), cached as `<work>/index/map.<scan state>.bin` with the model names, sent to the frontend as raw
  bytes and drawn as three.js points under an orthographic camera (`lib/mapScene.ts`, `MapControls`); picking goes
  through a 64 m grid. The same pass reads the interior instances (`meta7a::mlo_instances`: world position, archetype)
  and definitions (`meta7a::mlos`: rooms, entities, sets), joined by archetype hash, for the Interiors section and
  the map's interior layer. The index keeps each map file's extent (`map3.<state>.*` caches).
- `openvi_formats::area`: an area in 3D reads again the map files whose extent meets the circle, keeps high-detail
  entities (`lodLevel` HD, not `render: false`, not left at the origin), exports their models in one batch
  (`export_many`; which GLB a resource became is kept in `glbs.json`, as SixNG reports skipped exports without
  files) and writes an assembly manifest with each placement's matrix (from `Entity::gltf`), centred on the point.
  The 3D view loads each GLB once and clones it per placement.
- World (`openvi_formats::world`, `batches`, `shelf`, `bake`; `lib/worldScene.ts`, `worldTree.ts`, `worldModels.ts`),
  drawn as the game draws it:
  - **Tree.** `world::tree` links every stand-in (SLOD4, 352 models for the whole map, down to LOD) to its children
    through `openvi_engine::links`, with the distance at which it gives way; kept in `<work>/index/world3.<state>.*`
    and sent as 64 bytes a node. `select` (pure, tested) draws a node until all its children are there, so the world
    never has a hole, and asks for what is missing, the coarsest first.
  - **Cells.** What is drawn up close (entities, vegetation) comes by 128 m cells, the batched stand-ins of the distant
    city by 512 m and 2 km cells: manifests of keys, matrices and distances, without any export.
  - **Keys.** A model is its resource's offset and, above 40 bits, its place in a drawable dictionary (`shelf.rs`):
    126,000 of the models of `levels.rpf` are members.
  - **Baking.** The view asks for models by key; each is exported to GLB once, then baked (`bake.rs`) into bytes the
    GPU takes as they are: 28 bytes a vertex, and textures as compressed blocks, taken from the game's stores when they
    fit or compressed here (`blocks.rs`).
  - **Drawing.** Models share vertex buffers (`THREE.BatchedMesh`, one multi-draw a page) and texture arrays, created
    in WebGL directly so that no copy stays in memory. Some 5,000 placements take about 50 calls. Placements out of
    sight are left out on the CPU six times a second, through a wider view than the camera's.
  - **Weather.** `weather.rs` reads the 24 weathers of `common.rpf` (13 hours each); where the sun stands and how
    strengths become light are ours.
  - **Layers.** `shapes.rs` finds where each piece of collision and navigation mesh lies; they are read around the
    camera.
  - **Sky and sea.** three.js `Sky` (scattering) with its clouds set by the weather's cover; `sea.ts` draws the sea as a
    plane that follows the camera, waves in its shader, mirroring the sky drawn into a cube map every few seconds. Sun
    shadows come from one map that follows the camera in whole texels.
  - **On foot.** `walk.ts` (pure, tested) holds the eye above the ground and stops at walls; the collision pieces near
    are read, not drawn, and cast against.
  - **Speed.** While one moves and frames are slow the resolution drops (`resolution.ts`, tested); `handle.bench()`
    flies four fixed views and returns their frame times (in a development build, from the DevTools).
- `model::prune_stale_exports`: once per run, export folders whose archive or texture-store state is gone are
  removed (never when no archive is found).

## Clothes

`openvi_formats::clothes` lists the generic garments of `packs.rpf`: drawables with a fit tag (`mr1`, `fr1`…) and no
character prefix (`outfit::outfit_prefix`), whose slot (`pedlook::slot_of`) is a garment's (full, outer, top,
bottom, feet). A garment is tried on a mannequin of its fit (the fit's skin meshes `hand_<fit>_000_full` and
`feet_<fit>_000_full`, and its first generic head), assembled through `character_glb` like a character.

## Outfit editor

`openvi_formats::outfits` and `hair`, `outfits.rs` in the app, `OutfitEditor.tsx`:

- The wardrobe of a person is the outfits `pedlook::look` gives them, each piece with its drawable and its **finish**
  (tint row, colours of a garment preset, face, textures swapped). The same drawable comes back with other finishes:
  those are its variants. Anything with the same fit tag (`fr1`) hangs on the same skeleton and can replace a piece.
- `outfit_glb` assembles the pieces into one rigged GLB through `outfit::export_outfit`, kept in
  `<cache>/work/characters` under a hash of what is worn; looks already assembled answer at once.
- Hair, beards, brows and lashes are strands grown from guides. Which strands are whose is stored nowhere:
  `sixng_core::hairlink` places them with a confidence; under 0.5 they are offered as guesses, never worn at first. A style is grown into
  ribbons (`Groom::coat`, fewer and wider past a budget) in the two colours of a hair preset, or in any colour.
  `outfit_model` writes an assembly manifest of the outfit and its hair.
- What one wears, undo and presets (`openvi.outfit`, pieces by name) are pure functions in `lib/outfitState.ts`.
  Thumbnails (`lib/thumbs.ts`) are drawn one at a time, the last asked for first.
- Not drawn: the second and third tints, whose mix is not known, and the hiding of skin under clothes.

## Weapons

`openvi_formats::weapons` lists the weapon models (`sixng_core::weapon::is_weapon`, `_hi` copy first) of `data.rpf` and
`packs.rpf` and their parts (`weapon_options`). An assembly exports the base and each part like any model
(`model_glb`), reads each one's bones from the `model.json` beside its GLB, places the parts with
`weapon::place` (RAGE Z-up, converted to glTF Y-up) and writes a manifest (`<work>/weapons/.../*.weapon.json`: GLB
paths and matrices). The 3D view loads a manifest as one model (`lib/scene.ts`, `isAssembly`); Export and Materials
are hidden for it.

## Releases and updates

`release.yml` runs on a `v*` tag: one job creates the release as a draft with that version's CHANGELOG section, then one job
per platform builds the installers with `tauri-action` and uploads them with their update bundles, signed with the
updater key, and `latest.json` (merged across platforms; Windows points at the NSIS setup); a last job publishes it once every platform built, so `releases/latest` never
points at a release without its `latest.json`. Installed copies read
`releases/latest/download/latest.json` (`plugins.updater` in `tauri.conf.json`, which holds the public key),
check the signature, install (passive NSIS on Windows) and restart through `tauri-plugin-process`. Development
builds never check.

## Index

`crates/openvi-index` keeps the scans in SQLite (bundled, WAL), one database per game folder in the app's local data
folder (`index/<folder>-<hash>.sqlite`; the game version cannot be read from the files yet, so it is per folder).
Tables `archives` (path, size, modification time) and `resources` (offset, size, type, name), plus an FTS5 table of
names with the trigram tokenizer, so any part of a name matches (`bench` finds `prop_bench_01`). Results come best
first: exact name, then names starting with the query, then shorter names. The schema is versioned; a mismatch
rebuilds the index, which is only a cache of scans.

The index fills two ways: opening an archive records its scan, and `index_game` scans every `.rpf` of the folder that
changed since it was indexed, one at a time, emitting `index-progress` events. In the UI, typing in the filter box
filters the list; Enter searches the whole index, and opening a result opens its archive with the resource selected.

## Performance and progress

- Scan indexes are parsed once and kept in memory (`openvi_formats::index_cache`) until their file changes; an up to
  date scan returns from there. Every adapter function that needs an index (resource details, model and vehicle
  exports, characters, clip names, the catalog's handling) reads it through that cache.
- Exports keep decoded textures: a character's looks and clips share `<cache>/work/characters/<sources>/<name>/`, a
  vehicle's configurations `<cache>/work/vehicles/<sources>/<model>/`, models `<cache>/work/models/<sources>/`; SixNG
  runs without `force`, which it gets only when that left no GLB.
- Every dependency is optimised in dev builds (`[profile.dev.package."*"]`), since `pnpm dev` is a debug build.
- Long operations behind the sections report each step as `catalog-progress` (`progress.rs`: label, count, bytes or
  items); a scan waiting for the same archive's scan started elsewhere says so (`scans::scan_reported`). The frontend
  shows a filled bar for a counted step and a sweeping bar otherwise (`LoadingPanel.tsx`).
- The vehicle catalog's tables (`<work>/catalog`) are decoded again only when `packs.rpf` or `data.rpf` is newer.
- An archive changed in the last ten minutes and no smaller than when scanned is taken as being written (a download):
  its earlier scan is used until it settles (`current_scan`). A finished scan removes its segment checkpoints
  (`<work>/index/<archive>.segs`), which SixNG keys by size and time.
- The game text (`openvi_formats::text`): English tables told apart by their words, read once per state of
  `data.rpf` into `<work>/index/text.<state>.json` and memory, searched in memory.
- Windows: `build.rs` embeds tauri-build's manifest (Common Controls 6) in every executable through the linker, so the
  test executables start.
- Animations: the character is assembled once (`character_glb` without a clip); a clip is exported on its own with
  `skeleton_only` (no meshes or textures) and loaded onto the model on screen (`SceneHandle.loadAnimations`): three.js
  binds its tracks to the joints of the same name, which SixNG builds from the same parts. The last clip dictionary
  stays in memory (`animations::load_dictionary`). A model without meshes is drawn as its bones.
