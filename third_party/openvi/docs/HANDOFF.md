# Handoff

State of the work and the next task, for whoever picks it up. Update it when you stop.

## State (2026-12-04)

- **Done:** Tauri 2 + React explorer over the folder the user opens: folder tree, details list grouped by type,
  path bar, filter, back / forward / up, keyboard (arrows, Enter, Backspace), status bar, last folder reopened on
  launch. Backend: `list_dir` in `apps/desktop/src-tauri/src/fs.rs`, confined to the opened folder.
- **Done:** a folder holding `common.rpf`, `levels.rpf` and `packs.rpf` is named "GTA VI" in the path bar, tree and
  status bar (file names only, nothing opened); hovering a crumb shows its real path.
- **Done:** formats adapter `crates/openvi-formats` (header, scan, kinds, recovered names), pinned to SixNG
  `e46a7f8` (2026-11-25), with `THIRD_PARTY_NOTICES.md`. `bcpack-rs` is `MIT OR Apache-2.0` at the pinned commit.
- **Done:** archive view. Double-clicking an `.rpf` (list or tree) opens it like a folder: resources grouped by type
  (Drawable, Fragment, Texture Dictionary, DDS Texture, ...), columns Name, Type, Size, Offset; unnamed resources go
  by their offset, dimmed. First opening shows a scan panel with progress; the scan is cached in the app cache
  folder. Backend `open_archive` in `apps/desktop/src-tauri/src/archive.rs`; the list is virtualised. 10 Rust tests
  on synthetic bytes. **Not yet seen on real archives or by eye.**
- **Done:** index and search. `crates/openvi-index` (SQLite + FTS5 trigram, one database per game folder) holds
  every scanned archive; opening an archive records it; the toolbar's Index button scans every changed `.rpf` with
  progress in the status bar. Enter in the filter box searches all indexed names; a result opens its archive with the
  resource selected; Back leaves the results. Backend in `apps/desktop/src-tauri/src/index.rs`. 15 Rust tests on
  synthetic bytes. **Not yet seen by eye.**
- **Done:** properties panel. Selecting a resource shows its details; texture dictionaries and models list their
  textures with a decoded PNG preview; XML and text resources show their text. Adapter: `resource_details`,
  `texture_png`, `resource_text`; app: `apps/desktop/src-tauri/src/resource.rs`. Tested on a synthetic texture
  dictionary (64×64 B8G8R8A8). **Not yet seen on real textures or by eye.**
- **Done:** document view. Double-clicking a loose file (text sniffed, images) or an XML, text or PNG resource opens
  it in place of the list: Monaco read-only with the OpenVI theme, Format (XML, JSON), Wrap; images fit or at actual
  size. Text resources up to 8 MB. Seen by the maintainer before Monaco: XML and text read fine.
- **Done (0.3.0):** vehicle catalog. The toolbar's Vehicles button builds it (scans `packs.rpf` and `data.rpf` once)
  and shows a sortable table exported as CSV or JSON; the `vehicles` example writes the same files. Rows come from
  SixNG's `vehicles.json` and `handling.json`, joined in `openvi_formats::catalog::vehicle_rows` (tested on
  hand-written JSON). **Not yet run on complete game files.**
- **Done (0.4.0):** 3D preview. Drawables, fragments and drawable dictionaries open in a three.js view (document
  view); double-clicking a vehicle shows the whole car in any spawn configuration. SixNG exports the GLB into
  `<cache>/work/models` or `<cache>/work/vehicles`; the frontend loads it through the asset protocol (scoped to those
  two folders) so the PNG textures beside it resolve. **Never seen: needs real models.**
- **Done (0.5.0):** exports. The properties panel saves any resource inflated (Save raw) and the shown texture as a
  full-size PNG; the 3D view copies the model or vehicle export (GLB and textures) to a folder. Backend
  `apps/desktop/src-tauri/src/export.rs`; model copies only come from the work folder's exports.
- **Done (0.6.x):** 3D render modes (Lit, Unlit, Clay, Normals, Wireframe); textures resolve beside the GLB; the
  Materials panel shows each texture's status. Model textures come from the loose texture stores
  (`data/ttdb/*.ttpf`), opened once per run: restart the app after they change.
- **Done (0.7.0):** section tabs (Explorer, Vehicles, Characters; Weapons and Animations greyed out) and the 3D
  animation bar. CI green on Windows, macOS, Ubuntu (run 45493449012).
- **Done (0.8.0):** Characters section: list, 3D assembly with a Parts panel. **Never seen: needs `packs.rpf`.**
- **Done (0.9.0):** Animations section: clip dictionaries, clips, a clip on a character or its skeleton.
  **Never seen: needs `anim.rpf` and `packs.rpf`.**
- **Done (0.10.0):** preview pane on the right in the explorer, Vehicles and Characters (`components/preview.tsx`:
  `PreviewPane`, `ModelThumb`, `useSettled`), with Open beside the double-click.
- **Done (0.11.0):** UX pass: double-buffered 3D (the old model stays blurred under a spinner until the new one
  fades in), skeletons reserving space, arrow keys and Enter in the catalog lists.
- **Done (0.12.0):** load times and progress: scan indexes kept in memory, textures reused across looks, clips and
  configurations, all dependencies optimised in dev, Monaco and three.js preloaded; every step of the sections' long
  operations reported. Release builds (`pnpm tauri build`) are faster still than `pnpm dev`.
- **Done (0.13.0):** a new clip plays on the character already assembled (clip exported alone, skeleton and
  animation); Skeleton only draws the bones.
- **Done (0.14.0):** SixNG moved to `e46a7f8` (29 commits: animal clips, hair colours, brakes, black tyres, audio
  and model names, cutscene and sector-grid decoders). Characters lists every ped model of the outfit list
  (`pedlook::listed_models`, about 2,700; named ones first, the game's name beside the model name) and dresses any
  of them in the outfits the game gives it (`pedlook::look`). **Never seen: needs `packs.rpf` and `data.rpf`.**
- **Verified on macOS (Apple Silicon):** `pnpm dev` opens the window and lists a real folder.
- **Verified on Windows 11 (2026-11-24):** `pnpm install`, `pnpm dev`, rustfmt, clippy, `cargo test` (7 tests),
  oxfmt, oxlint and tsc. Windows setup needed: Node 26.13.0 through nvm (`nvm reshim` after installing pnpm), and
  `rustup component add clippy rustfmt`. The maintainer ran the explorer on his files; list timings not recorded.
  `cargo test` now runs 38 tests.
- **Done (0.15.0):** auto-update. The status bar checks GitHub for a newer release on start and every six hours,
  and installs it on a click (`tauri-plugin-updater`, `components/UpdateButton.tsx`). Releases are published (not
  drafts) by `release.yml` with notes from the CHANGELOG, signed update bundles and `latest.json`. The signing key
  is the repository secret `TAURI_SIGNING_PRIVATE_KEY` (no password); the maintainer keeps the only other copy
  (`~/.tauri/openvi-updater.key`). Losing it means installed copies can no longer update: never rotate it without
  shipping a release signed with the old key that carries the new public key.
- **Done (0.16.0):** Weapons section (list, 3D build from parts, Parts panel). **Never seen: needs `data.rpf` and
  `packs.rpf`.** Finishes (`matlib::weapon_finishes`) are not offered yet.
- **Done (0.17.0):** Clothes section (generic garments by slot and cut, tried on a mannequin). **Never seen: needs
  `packs.rpf`.** Wardrobe items (style, colour tags, presets: `sixng_core::wardrobe`) need the texture-users index.
- **Done (0.18.0):** Text section; vehicle catalog cached (104 s → 7 s on the maintainer's install, debug build);
  growing archives not rescanned; checkpoints removed after a scan. Measured on real data (local profile example,
  not committed): character list 2.6 s, weapon list 0.1 s, garment list 0.1 s, clip dictionaries 0.2 s, a vehicle's
  first export 7 to 12 s per configuration, a weapon's first assembly 4 s.
- **Done (0.19.0 to 0.22.0):** audio, cutscenes, map and interiors, the 3D world; see the CHANGELOG.
- **Done (0.23.0 to 0.28.0):** copying and the context menu, navigation between sections, hex view, Bink, shaders,
  names by hash, exports in batches, map layers, interiors in 3D, mining, search filters, vehicle comparison.
- **Done (0.29.0):** outfit editor in Characters (`outfits.rs`, `hair.rs` in the adapter; `OutfitEditor.tsx`).
- **Done (0.30.0):** the world in 3D (tree of stand-ins, prop batches, baked models, batched drawing), weathers, layers.
  0.23.0 to 0.30.0 are published.
- **Done (0.31.0):** sun shadows, sea, clouds, walking on the collision, dynamic resolution, a bench
  (`__world.handle.bench()` in a development build). OpenVI's own engine (`crates/openvi-engine`) reads map files;
  see [ARCHITECTURE.md](ARCHITECTURE.md#engine) and section 7 of [PLAN.md](PLAN.md) for what is still read by SixNG.
- **Releasing:** `pnpm bump x.y.z`, CHANGELOG entry, commit, `git tag -a vx.y.z`, push `main`, then push the tag
  alone (`git push origin vx.y.z`) once the maintainer agrees: that builds and publishes the release. Pushing more
  than three tags at once starts no workflow.
- **Never run yet:** Linux and macOS installers from the release workflow, code signing.

## Run on Windows

Needs Git, Rust 1.90+ (MSVC), Visual Studio 2022 Build Tools with the C++ workload, and WebView2 (part of
Windows 11).

```powershell
winget install --id OpenJS.NodeJS.LTS -e   # Node 26.x; .nvmrc pins 26.13.0, another 26.x patch only warns
npm install -g pnpm@12.16.1                 # Node 25+ no longer bundles corepack
git clone https://github.com/TheoBIET/OpenVI.git; cd OpenVI
pnpm install                                # also installs the git hooks
npx skills install                          # restores the agent skills from skills-lock.json
pnpm dev
```

If PowerShell refuses to run `pnpm`: `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`.

## Next task: see the rest on real data

0.23.0 to 0.31.0 were built and run on a complete install (1.0.2.1), in development builds. [PLAN.md](PLAN.md) ticks
what shipped; what it leaves unticked is the list to pick from. Not seen yet:

1. A release build of any of it, and installers on macOS and Linux.
2. Outfits other than those of a few people; hair placed on every body.

Keep everything from the game out of the repository (`.gitignore` blocks the usual extensions; never paste game
files or extracted assets into issues or docs).

Measured on the complete install (Windows, development build):

| What                       | Result                                                          |
| -------------------------- | --------------------------------------------------------------- |
| `levels.rpf`               | 523,532 entries                                                 |
| Index                      | 695,000 resources; 239,628 names (dictionary built once, 4 min) |
| Map                        | 1.71 million entities, 2,590 interiors                          |
| Shaders, Bink videos       | 910 effects, 515 videos                                         |
| A character's first outfit | 34 s, then kept                                                 |
| World, first time          | 10 min to link it (kept, 15 MB), then models as they are seen   |
| World, drawn               | some 110 fps over the city, 5,000 placements in 50 calls        |

Learnt on the way:

- `common.rpf` announces 418 entries for 225 carved: stored (uncompressed) entries, most likely, which the zlib carver
  cannot see.
- `sixng-core` overflows an integer reading the map: overflow checks are off for it in development builds
  (`Cargo.toml`), as they are in release ones.
- Some lights of the map have no coordinates (NaN): they are left out, JSON cannot hold them.
- People face +Z in the exports.

## Open questions for the maintainer

- Code signing for releases (macOS notarisation, Windows); builds are unsigned for now.

## Working with the maintainer

- Talk to him in French, briefly. He is a fullstack developer, not a game or shader developer: explain format
  concepts with web analogies.
- He judges the UI by eye: keep it a dense desktop explorer (see [DESIGN.md](../DESIGN.md)).
- Commits follow the `gitmoji` skill. In this repository he allows `Co-Authored-By` trailers, unlike the skill's
  default.
- Commit after each working step, and version as you go: `pnpm bump <x.y.z>` (sets every package version and fails
  if one is out of step), a `CHANGELOG.md` entry and an annotated `vX.Y.Z` tag (minor per
  feature, patch per fix). Tags stay local: pushing a `v*` tag runs the release workflow, so only he pushes them.

## Suggested skills

`tauri-v2` (backend and commands), `tdd` (adapter and index), `gitmoji` (commits), `impeccable` or `frontend-design`
(UI work), `handoff` (end of session).
