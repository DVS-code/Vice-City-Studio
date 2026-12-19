# Vice City Studio 0.6.0 -- ship checklist

The owner has approved shipping before the game pass, with the caveats below, has confirmed the full inventory scope, and has confirmed the existing Discord invite. Execute the checklist in order.

## Owner decisions before ship

- [x] **Game pass timing:** ship before the pending game pass. Retain the honest game-test caveats below; do not launch the game or VODKA. (Owner decision, 2026-12-19.)
- [x] **Wording for game-unverified items:** use the proposed caveats below. No gameplay claim is upgraded without a run. (Owner decision, 2026-12-19.)
  - Animation Editor: "Animation clips can be imported, played and edited in the app. Playing a changed clip in the game has not been tested yet." (`agents/TODO.md`, Animation audit; `CHANGELOG.md`, Unreleased)
  - FiveM cars: "FiveM cars can be converted and saved in the app. The converted car has not been tested in the game yet." (`agents/TODO.md`, FiveM audit; `CHANGELOG.md`, Unreleased)
  - Need for Speed Unbound cars: "Need for Speed Unbound cars can be converted and saved in the app. The converted car has not been tested in the game yet." (`agents/TODO.md`, NFS audit; `CHANGELOG.md`, Unreleased)
  - Pedestrian navigation edits: "Navigation edits save in the mod, but how people walk around blocked ground and added objects has not been tested in the game yet." (`agents/TODO.md`, navmesh audit; `docs/09-map.md`)
  - Collision edits: "Collision edits save in the mod, but walking through a removed wall has not been tested in the game yet." (`agents/TODO.md`, Map Editor collision audit; `docs/09-map.md`)
  - Face skin pictures and tattoos: "Face pictures and tattoos show in the editor preview and save in a mod. Their appearance in the game has not been tested yet." (`agents/TODO.md`, item 18 audit; `CHANGELOG.md`, Unreleased)
  - Pictures printed on clothes: "Pictures on clothes show in the editor and save in a mod. Their appearance in the game has not been tested yet." (`agents/TODO.md`, owner fix 6 and item 10; `CHANGELOG.md`, Unreleased)
  - Car Tuning Shop: "The dyno simulates a pull from the car's handling data. Whether a tuned car drives as the dyno shows has not been tested in the game yet." (`agents/TODO.md`, item 16 audit; `docs/09-tuning.md`; `CHANGELOG.md`, Unreleased)
  - Sound Editor beta: "The Sound Editor is a beta; expect bugs. Replaced sounds have not yet been confirmed playing in the game." (`agents/TODO.md`, Sound Editor audit; `docs/07-sounds.md`; `CHANGELOG.md`, Unreleased)
- [x] **Discord invite: DONE and confirmed.** The owner supplied the Vice City Modz invite https://discord.gg/xfcRJTG3Z6 on 2026-12-19; it replaced the old https://discord.gg/fh6 in app/GTA6TechStudio/Services/Updates.cs (changed by Vyxen on the owner's order), it is verified inside the compiled app dll, and the owner has tested the invite live and it works. Nothing left to do here.
- [x] **Release scope:** full Phase 2 inventory ships, including the Sound Editor as a beta. The owner approved the scope (2026-12-19).

## Phase 1 -- release and repository evidence

### Previous GitHub releases

All seven public releases use the title `Vice City Studio X.Y.Z`, attach one asset named exactly `Vice.City.Studio.Setup.exe`, and end their notes with `SHA-256 of the installer:` and a fenced code block containing the 64-digit digest. Their common player-facing safety/credit pattern is an unsigned-installer warning, story-mode-only warning, report-issues link, and the Save Garage credit. See each [public release](https://github.com/DVS-code/Vice-City-Studio/releases): [0.1.0](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.1.0), [0.2.0](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.2.0), [0.3.0](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.3.0), [0.4.0](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.4.0), [0.4.1](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.4.1), [0.5.0](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.5.0), [0.5.1](https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.5.1). Each asset name and release body was also checked via the public GitHub Releases API on 2026-12-19.

- **Feature releases:** 0.1.0 has a `What's in it` inventory. 0.2.0-0.5.0 lead with a one-line summary, a bold Download sentence, then descriptive feature headings/sections (`Plugins`, `Cars...`, `Lighting Editor`, `New`, `Mods`, etc.) and plain-language bullets, including limitations and user actions. 0.5.0 explicitly puts not-yet-seen-in-game Map Editor models and new VODKA compatibility in `Good to know`; this is the precedent for honest caveats. (Public releases 0.1.0-0.5.0, linked above.)
- **Hotfixes:** 0.4.1 and 0.5.1 lead by identifying themselves as hotfixes and saying who needs the update, then give the Download sentence and concise fixes. 0.4.1 has no `New`/`Fixed` heading; its fixes are plain bullets and it links back to 0.4.0. 0.5.1 uses `### Fixed`. Both retain `### Good to know`, Save Garage credit and SHA block. (Public releases 0.4.1 and 0.5.1.)
- **Exact recurring text:** Save Editor credit: `The Save Editor is based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage). It is a modified version, not the official one.` Good-to-know core: installer unsigned / **More info**, then **Run anyway** / check SHA first; `For story mode only. Don't take mods online.`; `Please [report](https://github.com/DVS-code/Vice-City-Studio/issues) what doesn't work.` (Release notes 0.1.0-0.5.1.)

### Git history, tags, and current checkout

- `git tag --list` in this checkout returns only `v0.1.0`, `v0.2.0`, `v0.3.0`; it does **not** contain local tags for 0.4.0 through 0.5.1. The corresponding GitHub releases do exist and point at release commits. Do not claim a local `git show v0.5.0`/`v0.5.1` succeeded: both fail here because those refs are absent. For the README comparison below, the public raw files at those exact GitHub tag refs were checked instead. (Local `git tag`; public releases above.)
- Recorded release commits/messages in local `git log`: `2bd0856` -- `Vice City Studio 0.1.0`; `90648cf` -- `Vice City Studio 0.2.0: plugins, and models edited in Blender`; `2dc5dc3` -- `Vice City Studio 0.3.0: cars from Forza Horizon 6, menus as the game shows them, updates`; `2687d10` -- `Vice City Studio 0.4.0: lighting, wheel and UV editors, characters in colour`; `2212c66` -- `Vice City Studio 0.4.1: mods work with Larp, small parts stay at a distance`; `426bb1f` -- `Vice City Studio 0.5.0: map and outfit editors, Lua scripts, VODKA`; `a4d5a7e` -- `Vice City Studio 0.5.1: menu and folder migration hotfix`. (Local `git log --format=...`; release pages show tags/commit abbreviations.)
- Locally tagged commits are only 0.1.0 (`2bd0856`), 0.2.0 (`90648cf`), and 0.3.0 (`2dc5dc3`). GitHub release tags exist for later versions, but how those remote tags were created is **UNVERIFIED** from this clone. The repo's `agents/RELEASE.md` documents a release procedure; it is not proof of the exact commands used for each historical push.
- `HEAD` is `a4d5a7e` (same commit as the 0.5.1 release). `git log a4d5a7e..HEAD` is empty: **no commits** landed between 0.5.1 and current `HEAD`. The extensive current 0.6.0 work appears as uncommitted modifications and untracked files in `git status --short` (184 entries when checked). Review that complete tree before deciding what belongs in the release; the current tree is not a committed release candidate. (Local `git status`, `git log`, `agents/TODO.md` RESUME HERE.)

### README and changelog precedent

- The public `README.md` at v0.5.0 and v0.5.1 is identical. The feature release 0.5.0 changed the product-facing `What it does` table and project/build details to describe the new Map Editor, Outfit Editor and Scripts; 0.5.1 was a hotfix and did not make a README change. Exact tag snapshots checked at [README v0.5.0](https://raw.githubusercontent.com/DVS-code/Vice-City-Studio/v0.5.0/README.md) and [README v0.5.1](https://raw.githubusercontent.com/DVS-code/Vice-City-Studio/v0.5.1/README.md). The local `git show` comparison is unavailable because the tags are absent here (see above).
- The current working `README.md` already lists Animation Editor, FiveM/NFS in Car Converter, expanded Map Editor and Sound Editor beta; these are uncommitted changes. Add only final approved features and make the product table/guides match the actual release. (`README.md`; historical snapshots above.)
- `CHANGELOG.md` uses newest-first `## X.Y.Z - YYYY-MM-DD`, short user-facing bullets grouped under bold labels (`**New editors**`, `**Mods**`, etc.), `Fixed:` wording for fixes and inline relative links to the relevant `docs/` pages. Hotfix 0.5.1 says `This is a hotfix for 0.5.0.` then `**Fixed**`. A feature release should use the former descriptive grouping style, not the hotfix formula. (`CHANGELOG.md`, entries 0.3.0-0.5.1.)

### Build and update path

- `packaging/build.ps1` runs, in order: Rust backend and vicerpf release builds; game-link DLL release build; CMake x64 Release mod loader; obtains pinned Python 3.11.9 embeddable zip and verifies its SHA-256; installs pinned Python packages; builds the app into a timestamped staging folder; checks required WinUI page resources; removes PDBs; embeds Python, packages, licenses and uninstaller; scans the app payload for the builder's username in plain or NUL-separated path forms (excluding `names.txt` and package `.pyd` files); ZIPs the payload; builds the Setup project with that payload; copies the result to `dist\Vice City Studio Setup.exe`. The payload scrub is a hard guard: a match throws and stops the build. Do the full run without `-SkipTools` for release. (`packaging/build.ps1`, entire script.)
- The build output is named `dist\Vice City Studio Setup.exe`. The established release asset is the same installer copied/renamed to `Vice.City.Studio.Setup.exe` (spaces become dots); the release procedure in `agents/RELEASE.md` shows that copy. All public releases have exactly that one asset name. (`packaging/build.ps1`; `agents/RELEASE.md`; GitHub releases.)
- The updater's `Updates.Api` is `https://api.github.com/repos/DVS-code/Vice-City-Studio/releases/latest`; it parses `tag_name` after trimming `v`, compares it to the app assembly version (`Updates.Current`), and takes the first asset whose name ends in `Setup.exe`. It reads GitHub's `digest` as SHA-256; download refuses a missing 64-character digest and checks the actual bytes before handing off the installer. Thus 0.6.0 must be a published **latest** release, tagged `v0.6.0`, with `Vice.City.Studio.Setup.exe` attached and GitHub's SHA-256 asset digest present. (`app/GTA6TechStudio/Services/Updates.cs`.)

### Version values to change

Tree search for literal `0.5.1` and `0.5.0` found one product version property: **only** `app/GTA6TechStudio/GTA6TechStudio.csproj` has `<Version>0.5.1</Version>`; change it to `<Version>0.6.0</Version>`. The Setup project (`packaging/Setup/Setup.csproj`) defines no version property; its installed display version is read from the app executable in `packaging/Setup/Installer.cs`. The app manifest has no separate product version to bump. (`rg -n '0\.5\.1|0\.5\.0'`; those three project/installer files.)

Search hits in `CHANGELOG.md`, `agents/RELEASE.md`, `agents/TODO.md`, and `agents/KNOWLEDGE.md` are historical references, not version properties; retain them. Other `0.5.1`/`0.5.0` matches in vendored dependency changelogs, Cargo lockfiles and Rust package/license records are third-party version numbers, not Vice City Studio versions; do not replace them. (Same tree search.)

## Phase 2 -- 0.6.0 content inventory and proof state

These are the finished items evidenced by the current `CHANGELOG.md` and `agents/TODO.md` RESUME HERE/item audits. `UNVERIFIED IN GAME` means the app/offline checks exist but the pending game pass has not established the gameplay claim. Do not convert app screenshots, binary round-trips or owner approval into game proof.

| User-facing name | Proposed release-note line (previous player-facing voice) | Evidence state |
|---|---|---|
| Car Tuning Shop -- simulated dyno | **Car Tuning Shop**: run a car on the rollers and watch its power and torque as the engine pulls through the gears. Change torque and gearing, try the car's performance upgrades, and save tunes for that car. | Built and app-tested with game handling data; measured runs and UI checked. **UNVERIFIED IN GAME:** whether the tuned car drives as the dyno shows. Dyno audio has not been listened to by the owner. `agents/TODO.md` item 16 / owner fix 4; `docs/09-tuning.md`; `CHANGELOG.md` Unreleased. |
| RPF indexing / reading ahead | **Reading the game ahead**: the app reads character, outfit and map data in the background, so those editors open sooner. | App-tested and benchmarked. Owner accepted item 17 despite one measured new area taking 117.6 seconds; timings vary from seconds to about two minutes. Measured export+bake improvement 15-25% and about 85% less disk in the measured case. This is app I/O, not an in-game behavior claim. Do not promise that every new area takes seconds. `agents/TODO.md` item 17 audit / RESUME HERE; `CHANGELOG.md` Unreleased; `docs/02-setup.md`, `docs/09-map.md`. |
| Character Editor -- skin and face tattoos | **Skin and face tattoos**: put pictures on a character's face, move and turn them, or replace the face picture; see the result in the 3D preview. | Offline data research, app preview, save/reload and pack checks done. **UNVERIFIED IN GAME:** tattoo/skin appearance on a game character. Heads found by name only cannot be edited. `agents/TODO.md` item 18 audit; `docs/11-characters.md`; `CHANGELOG.md` Unreleased. |
| Animation Editor | **Animation Editor**: play and trim the game's clips, change their speed or loop, or import a movement from `.glb`, `.gltf` or binary `.fbx`. | Extensive offline clip round-trips and app tests including Mixamo and two GLBs; mod pack/read-back checked. Blender-written FBX is separately **UNVERIFIED**. **UNVERIFIED IN GAME:** changed clip playback. `agents/TODO.md` Animation audit; `docs/11-animations.md`; `CHANGELOG.md` Unreleased. |
| Car Converter -- FiveM cars | **FiveM cars**: convert a FiveM car pack or `.yft`, with its doors and livery, in the Car Converter. | Wraith tested offline and in app; pack variants and mod checks passed. One reference car only. **UNVERIFIED IN GAME:** driving/doors/livery; other makers' packs and GTA V Enhanced are also unverified. Handling/seats/colours remain the chosen donor's. `agents/TODO.md` FiveM audit; `docs/07-cars.md`; `CHANGELOG.md` Unreleased. |
| Car Converter -- Need for Speed Unbound | **Need for Speed Unbound cars**: choose a car from an exported `.fbx` pack and convert it without unpacking the archive. | 138 cars processed offline; seven compared against another reader; app conversion/save and mod check passed. **UNVERIFIED IN GAME:** converted car behavior. Textures, badges, plates and moving pop-up parts are not included. `agents/TODO.md` NFS audit; `docs/07-cars.md`; `CHANGELOG.md` Unreleased. |
| Map Editor -- pedestrian navigation edits | **Navigation**: keep people off a piece of ground, or make the walking ground follow around objects you add, move or remove. | Writer round-tripped all 24,480 tiles offline; app save/reload and mod checks passed. This edits/fits the existing pedestrian navmesh; it does **not** generate a mesh from nothing or add walkable ground on a new platform. **UNVERIFIED IN GAME:** pedestrian pathfinding. `agents/TODO.md` navmesh generator audit and Map Editor layers audit; `docs/09-map.md`; `CHANGELOG.md` Unreleased. |
| Map Editor -- collision editing | **Collision**: take an invisible wall or joined collision surfaces out of the map and put them back if needed. | Offline surface checks, app save/reload/undo and mod check passed. Adding/moving collision and some other collision types are not built. **UNVERIFIED IN GAME:** walking through a removed wall. `agents/TODO.md` Map Editor layers audit; `docs/09-map.md`; `CHANGELOG.md` Unreleased. |
| Outfit Editor -- custom pictures on clothes | **Outfit Editor**: print your own pictures on the front or back of a piece of clothing. | App preview, save/reload, 2,700 outfit-file tag checks and packed texture read-back checked offline. Only the changed outfit gets the picture; some pieces cannot take prints. **UNVERIFIED IN GAME:** how the print looks when worn. `agents/TODO.md` item 10 / owner fix 6; `docs/11-outfits.md`; `CHANGELOG.md` Unreleased. |
| Discord invite | **Join Vice City Modz** from the app. | **DONE:** the DiscordPage constant in Updates.cs now points to https://discord.gg/xfcRJTG3Z6 (was discord.gg/fh6); changed 2026-12-19 on the owner's order, verified in the compiled dll, and the owner has tested the invite live. Source: app/GTA6TechStudio/Services/Updates.cs. |

The following Phase 2 inventory items also ship under the owner's full-scope decision:

- **Livery Editor:** create picture layers on a car and see them in the editor. App presentation fix now shows a whole car and the livery in 3D. The base livery writer/editor was game-tested on a supported car; some models/LOD cases and a livery on an opening door remain limited or unverified. `agents/TODO.md` Livery audit and owner fix 3; `docs/09-livery.md`; `CHANGELOG.md` Unreleased.
- **Add-on cars:** install a converted car under its own model name while its donor remains. Game spawn, coexistence and restart were checked; driving/traffic/garages/shops/saves were not. `agents/TODO.md` add-on cars audit; `docs/18-add-on-vehicles.md`; `CHANGELOG.md` Unreleased.
- **Forza factory liveries:** Forza race-car numbers, sponsors and window banners come across on paint and glass. The feature was game-checked at mid/near distance; far-away appearance is plain. `agents/TODO.md` window stickers audit; `docs/07-cars.md`; `CHANGELOG.md` Unreleased.
- **Custom wheels and Forza Horizon 6 rims:** import a `.glb` or Forza wheel/rim into the Wheel Editor. App and game checks include several distances; Forza tyres are not imported. `agents/TODO.md` custom wheels and FH6 rim audits; `docs/09-wheel-editor.md`; `CHANGELOG.md` Unreleased.
- **Part Editor Wheels tab:** shows the converted car being edited. App interaction checked; whether a wheel edit reaches an add-on car remains unverified. `agents/TODO.md` owner fix 1; `CHANGELOG.md` Unreleased.
- **Character and Outfit Editor appearance:** more faithful skin, eye, hair, cloth colour and lighting in the editors. App screenshots reviewed against game appearance; this change itself was not followed by a new in-game run. `agents/TODO.md` owner fix 5; `CHANGELOG.md` Unreleased.
- **Shorter UI guidance:** page explanations moved into user docs. App screenshots checked. The Sound Editor, Model Swap, Scripts, UV tooltips and Plugins warning were explicitly left as they were. `agents/TODO.md` owner fix 2; current `docs/` pages; `CHANGELOG.md` Unreleased has no separate line yet.
- **Mod Manager shared-file installs:** keep changes from multiple mods that edit the same data file and show shared files. App test `m1` is noted; in-game merge behavior is **UNVERIFIED** unless later evidence says otherwise. `agents/TODO.md` RESUME HERE and Mod Manager audit; `docs/13-mods.md`; `CHANGELOG.md` Unreleased.
- **Camera script commands:** `camera.look`, `camera.off`, and `vehicle.speed`. `vehicle.drive` was removed. Code/build/harness evidence is in `agents/TODO.md`; do not imply a new game proof from the interrupted `hd2` run (no frames/results were taken). `docs/09-scripts.md`; `CHANGELOG.md` Unreleased.
- **Sound Editor beta:** visible in the app and offline bank/app decoding checked; game playback is still unverified. Keep the explicit beta/expect-bugs label. `agents/TODO.md` Sound Editor audit; `docs/07-sounds.md`; `CHANGELOG.md` Unreleased.

The seven owner fixes dated 2026-12-19, all marked complete in `agents/TODO.md` with app/offline evidence, are:

1. Part Editor **Wheels** tab now shows the converted model. (`agents/TODO.md` owner fix 1; `agents/owner-fixes-2026-12-19/after/fix1-wheels-tab.png`.)
2. Shortened UI wording and moved help into docs. (`agents/TODO.md` owner fix 2.)
3. Livery layout draws the whole car and the 3D view shows the applied livery. (`agents/TODO.md` owner fix 3; `agents/owner-fixes-2026-12-19/after/`.)
4. Car Tuning Shop replaced the static stand with an animated roller pull, engine sound and live graph; app run values changed with an upgrade. Owner has not listened to the generated sound, and game parity is unverified. (`agents/TODO.md` owner fix 4.)
5. Character/Outfit models use improved lighting and skin, eye, hair and clothing colours; Character Editor buttons were exercised in the app. (`agents/TODO.md` owner fix 5.)
6. Clothing pictures now print as an image rather than coarse per-triangle colours; app previews and pack round-trip checked. In-game appearance remains unverified. (`agents/TODO.md` owner fix 6.)
7. User documentation was rewritten to remove internal notes, including the add-on car and research pages. (`agents/TODO.md` owner fix 7; `docs/18-add-on-vehicles.md`.)

## Phase 3 -- ordered ship work

### 1. Version bump

- [x] `app/GTA6TechStudio/GTA6TechStudio.csproj` now declares `<Version>0.6.0</Version>`. The build reports app file version 0.6.0.0 and Setup derives its displayed version from that executable. (`app/GTA6TechStudio/GTA6TechStudio.csproj`; `Services/Updates.cs`; `packaging/Setup/Installer.cs`.)
- [x] Re-ran the version search; only the app version property needed changing. Historical versions remain in `CHANGELOG.md` and agent history. (`rg -n '0\.5\.1|0\.5\.0'`.)

### 2. CHANGELOG entry

- [x] Added the newest-first 2026-12-19 feature entry at the top of `CHANGELOG.md`, with full approved scope, game-test caveats and user guide links.

```markdown
## 0.6.0 - YYYY-MM-DD

**New**

- **Animation Editor**: play and change the game's clips, or import movement from a .glb, .gltf or binary .fbx. See [Animation Editor](docs/11-animations.md)
- **Car Tuning Shop**: run a car on the rollers and watch its power and torque as it pulls through the gears. Change torque and gearing, try performance upgrades, and save tunes. See [Car Tuning Shop](docs/09-tuning.md)
- **Car Converter**: convert cars from FiveM packs or Need for Speed Unbound model packs. See [Car Converter](docs/07-cars.md)
- **Character Editor**: put pictures or tattoos on a character's face, or replace the face picture. See [Skin and face tattoos](docs/11-characters.md)
- **Map Editor**: change pedestrian navigation and take out collision surfaces. See [Map Editor](docs/09-map.md)
- **Outfit Editor**: print your own pictures on the front or back of clothes. See [Pictures on clothes](docs/11-outfits.md)
- The app reads character, outfit and map data ahead in the background, so those editors open sooner. See [Reading the game ahead](docs/02-setup.md#reading-the-game-ahead)

**Also**

- Fixed: the Part Editor's **Wheels** tab now shows the converted car you are editing
- Fixed: the Livery Editor shows the whole car in its layout and shows the livery on the 3D car
- Character and Outfit Editors show skin, eyes, hair and clothing colours with improved lighting
- The Mod Manager shows shared files and keeps changes from mods that edit the same data file
- **Sound Editor (beta)** remains experimental; expect bugs. See [Sound Editor](docs/07-sounds.md)
```

The Discord invite is confirmed complete and unchanged. The Mod Manager line is in scope; the Sound Editor stays labelled beta. Keep game-test caveats as drafted. Sources: current `CHANGELOG.md`, `agents/TODO.md`, and docs named on each line.

### 3. README updates

- [x] Updated **What it does** for the approved additions and added the Character Editor and Car Tuning Shop rows. Existing uncommitted rows cover Animation Editor, FiveM/NFS inputs, expanded Map Editor, Sound Editor and the Wheel Editor fold-in. (`README.md`.)
- [x] Added guides for tuning, animation, map, outfit and character editing; existing Car Converter and Scripts guides remain. (`README.md`.)
- [x] Reviewed **Install** and **Good to know** for truth after scope decisions. The unsigned-installer/checksum, supported game/port and story-mode cautions are correct; no unverified gameplay claims were added. (README.md; historical snapshots above.)
- [x] Discord invite: the app constant already uses the owner-confirmed URL https://discord.gg/xfcRJTG3Z6, and `README.md` has no Discord invite link, so there is nothing to sync there. (`README.md`; `Services/Updates.cs`.)

### 4. Docs updates owed

- [x] `docs/02-setup.md`: describe read-ahead timing from the current benchmark and distinguish initial background indexing from per-area first preparation. Keep measured variation (seconds to about two minutes) rather than promise "seconds" for every new area. (`agents/TODO.md` item 17 audit; current docs.)
- [x] `docs/06-parts.md`: explain the Wheels tab now previews the converted car, if not already covered. (`agents/TODO.md` owner fix 1; current docs.)
- [x] `docs/07-cars.md`: finalize FiveM and NFS setup, supported inputs, inclusions/omissions, ownership and unsupported cases; retain explicit no-game-test caveat until owner run. (`agents/TODO.md` FiveM/NFS audits; `CHANGELOG.md` Unreleased.)
- [x] `docs/09-map.md`: explain pedestrian navmesh edits and collision removal, undo/save/limits; say navmesh is edited/fitted from existing tiles, not generated from nothing. Keep both gameplay caveats until tested. Recheck reading-ahead timing claims. (`agents/TODO.md` navmesh/collision/item 17 audits; current docs.)
- [x] `docs/09-scripts.md`: document the camera and speed commands exactly as built; omit removed `vehicle.drive`. (`agents/TODO.md` RESUME HERE; current docs.)
- [x] `docs/09-tuning.md`: explain simulated dyno assumptions, rollers, controls, upgrades, saved tunes and that game driving parity is unverified. Keep the Owner has not listened caveat out of user docs; that is a release-readiness decision, not a product instruction. (`agents/TODO.md` item 16 / owner fix 4; current docs.)
- [x] `docs/09-livery.md`: reconcile the revised whole-car layout / 3D preview with known car/LOD limitations and existing game checks. (`agents/TODO.md` Livery audit and owner fix 3.)
- [x] `docs/09-wheel-editor.md`: document own `.glb`/Forza wheel imports and supported rim-only FH6 behavior, if not already complete. (`agents/TODO.md` wheel audits; current docs.)
- [x] `docs/11-animations.md`: state accepted animation formats and editing options; retain the game playback caveat and Blender-written FBX caveat until checked. (`agents/TODO.md` Animation audit.)
- [x] `docs/11-characters.md`: finish the skin/tattoo instructions and head limitations; state preview/save behavior without implying in-game proof. (`agents/TODO.md` item 18 audit.)
- [x] `docs/11-outfits.md`: finish print-layer controls, outfit-specific behavior and print limitations; retain game appearance caveat. (`agents/TODO.md` item 10 / owner fix 6.)
- [x] `docs/13-mods.md`: explain shared-file conflict merging/load-order outcome and tested limits. (`agents/TODO.md` Mod Manager audit.)
- [x] `docs/07-sounds.md`: retain beta warning and no confirmed in-game replacement playback. (`agents/TODO.md` Sound Editor audit.)
- [x] `docs/18-add-on-vehicles.md`: review the rewritten user-facing doc against the remaining handling/traffic/garage/shop/save limits. (`agents/TODO.md` owner fix 7 and add-on audit.)
- [x] Reconcile every changed guide with actual controls and current screenshots; keep internal testing notes, personal paths, scratch directories and research references out of public `docs/`. (`agents/TODO.md` owner fix 7; `agents/RELEASE.md`.)

### 5. GitHub release notes

- [x] Prepared the full-scope release notes with the approved 2026-12-19 date and established feature-release structure. SHA is recorded below.

```markdown
More ways to change cars, characters and the map in Vice City Studio 0.6.0.

**Download `Vice.City.Studio.Setup.exe` below and run it**, or press **Check for updates** on the Home page. Your mods and settings stay.

### New

- **Animation Editor**: play and change the game's clips, or import movement from a `.glb`, `.gltf` or binary `.fbx`. Playing a changed clip in the game has not been tested yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/11-animations.md)
- **Sound Editor (beta)**: change a vehicle's sounds with another vehicle's recordings or your own. Expect bugs; replacement playback has not yet been confirmed in the game. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/07-sounds.md)
- **Car Tuning Shop**: run a car on the rollers and watch its power and torque as it pulls through the gears. Change torque and gearing, try performance upgrades, and save tunes. Whether a tuned car drives as the dyno shows has not been tested in the game yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-tuning.md)
- **Car Converter — FiveM**: choose a FiveM pack or `.yft`; its body, interior, glass, lights, opening panels and livery can come along. The converted car has not been tested in the game yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/07-cars.md#cars-made-for-fivem-gta-v)
- **Car Converter — Need for Speed Unbound**: choose a car from an exported `.fbx` pack and convert it without unpacking the archive. The converted car has not been tested in the game yet. Pictures, badges, plates and moving pop-up parts are not included. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/07-cars.md#cars-from-need-for-speed-unbound)
- **Character Editor**: put pictures or tattoos on a character's face, or replace the face picture. They show in the editor preview and save in a mod; their appearance in the game has not been tested yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/11-characters.md#skin-and-face-tattoos)
- **Map Editor — Navigation**: block a piece of walking ground or make the walking ground follow around map changes. This edits existing navigation; it does not create walking ground on a new platform. Pedestrian movement has not been tested in the game yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-map.md#where-people-walk)
- **Map Editor — Collision**: take out an invisible wall or joined collision surfaces and put them back if needed. Walking through a removed wall has not been tested in the game yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-map.md#taking-collision-out)
- **Map Editor — Traffic nodes**: move road nodes and their links. New nodes and links cannot be made yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-map.md#traffic-nodes)
- **Outfit Editor**: print your own pictures on the front or back of clothes. They show in the editor and save in a mod; how they look worn in the game has not been tested yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/11-outfits.md#pictures-on-clothes)
- **Reading the game ahead**: the app reads character, outfit and map data in the background, so those editors open sooner. A map area you have not viewed can still take seconds to about two minutes the first time. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/02-setup.md#reading-the-game-ahead)
- **Livery Editor**: put your own pictures on a car and see them in the editor. It works on supported cars up close; far-away models stay plain, and some cars cannot take a livery. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-livery.md)
- **Add-on cars**: install a converted car under its own model name; the game car it is built on stays as it is. They can be spawned by name, but driving and traffic behavior have not been checked. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/18-add-on-vehicles.md)
- **Car Converter**: a Forza car's own livery, including numbers and window banners, comes along on the paint and glass. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/07-cars.md)
- **Wheel Editor**: import your own rims and tyres or choose from 527 Forza Horizon 6 rims. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-wheel-editor.md#your-own-rims-and-tyres)
- **Scripts**: `camera.look` and `camera.off` control the camera; `vehicle.speed` reads a car's speed. `vehicle.speed` has not been tested in the game yet. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/09-scripts.md)
- **Join Vice City Modz** from the app's Home page and Game Setup.

### Fixed

- Fixed: the Mod Manager shows shared files and keeps edits from mods that change the same data file. [Guide](https://github.com/DVS-code/Vice-City-Studio/blob/main/docs/13-mods.md)
- Fixed: the Part Editor's **Wheels** tab now shows the converted car you are editing.
- Fixed: the Livery Editor shows the whole car in its layout and shows the livery on the 3D car.
- Character and Outfit Editors show skin, eyes, hair and clothing colours with improved lighting.
- Fixed: the Outfit Editor prints pictures as recognizable images, rather than coarse colour patches. The in-game result has not been tested yet.
- Fixed: clothes converted from a 3D model no longer surround the player with huge planes; they are drawn on the body with less detail.
- Shortened on-page help and moved explanations into the user guides.

### Good to know

- The installer isn't signed, so Windows may warn you: **More info**, then **Run anyway**. Check the SHA-256 below first.
- For story mode only. Don't take mods online.
- Please [report](https://github.com/DVS-code/Vice-City-Studio/issues) what doesn't work.

The Save Editor is based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage). It is a modified version, not the official one.

SHA-256 of the installer:
```
08961db0569db00b6189740af0e82dcbde84e2bae872abc503c8b14fa9a11975
```
```

Full scope is approved. Do not launch the game or VODKA. Retain each game-test caveat exactly unless owner-run evidence supports a narrower statement. Keep the report link and standard credit. Sources: GitHub releases 0.5.0 and 0.5.1; `agents/RELEASE.md`; `CHANGELOG.md`; `agents/TODO.md` audits.

### 6. Build and verify

- [x] Inspected `git status --short` and the release diffs; excluded local screenshots, `agents/test-kit`, research notes, generated image sheets and private host/scratch notes. Staged only reviewed product/release sources and required vendored dependencies.
- [x] Ran the full release build from the repository root, with no `-SkipTools`. (`packaging/build.ps1`; `agents/RELEASE.md`.)
- [x] Build succeeded at `packaging/out/20261219-174334/`; required WinUI resources were checked and the personal-path scrub passed. Rust emitted three zrox function-cast warnings and CMake two FetchContent deprecation notices; build completed with zero errors. (`packaging/build.ps1` output.)
- [x] `dist\Vice City Studio Setup.exe`: 123,396,096 bytes (117.68 MiB; script reports 118 MB). SHA-256: `08961db0569db00b6189740af0e82dcbde84e2bae872abc503c8b14fa9a11975`. (`Get-Item`; `Get-FileHash`.)
- [x] Backend release suite: 90 passed, 10 ignored, 0 failed. `third_party/vicerpf` release suite: 129 passed, 19 ignored; core suite 35 passed, 3 ignored; 1 doc test passed.
- [x] Full build completed with payload PDB removal and the hard personal-path scrub guard passing; the release installer was produced. (`packaging/build.ps1`.)
- [x] Copied the exact built installer to temporary release staging as `Vice.City.Studio.Setup.exe`; the staged SHA-256 matches the `dist` installer. Do not alter/rebuild after capturing the digest. (`agents/RELEASE.md`; all prior GitHub release assets.)

### 7. Commit, tag and push

- [x] Reviewed staged, unstaged and untracked paths and ran a staged-diff privacy scan: no owner-specific user paths, personal email hits or credential-pattern hits.
- [x] Confirmed commit identity is exactly `DVS-code` / `206540763+DVS-code@users.noreply.github.com`; no co-author, AI attribution, legal name or personal infrastructure detail is included in the release commit or notes.
- [x] Staged only reviewed 0.6.0 files and verified `git diff --cached --stat` and the staged changes; local evidence and scratch files are excluded.
- [ ] Create one feature-release commit authored by the verified identity with subject `Vice City Studio 0.6.0: new editing tools for cars and characters` and body listing user-visible changes. No co-author or AI lines. Past feature commit examples are 0.5.0 `426bb1f` and 0.4.0 `2687d10` (`git log`, `git show 426bb1f`).
- [ ] Create lightweight tag matching the established local tag convention: `git tag v0.6.0`. Local history has tag names only through 0.3.0; remote tags for later releases exist, but historical tag creation method is **UNVERIFIED**. (`git tag`; GitHub releases; `agents/RELEASE.md` does not state the tag command.)
- [ ] Push commit and tag to the public repository using the approved sequence: `git push origin main` then `git push origin v0.6.0`. Past public release refs establish published tags/releases, but the exact historical push sequence is **UNVERIFIED**; `agents/RELEASE.md` documents only `git push origin main`. (`agents/RELEASE.md`; GitHub releases.)

### 8. Create GitHub release

- [ ] Only after the commit and tag are on `origin`, create release tag `v0.6.0`, title `Vice City Studio 0.6.0`, and use the finalized full notes file. Established documented command: `gh release create v0.6.0 "<scratch>\Vice.City.Studio.Setup.exe" --target main --title "Vice City Studio 0.6.0" --notes-file "<scratch>\notes.md"`. Historical method is documented in `agents/RELEASE.md`; GitHub's actual previous creation command is **UNVERIFIED**.
- [ ] Upload exactly one asset named `Vice.City.Studio.Setup.exe`; this is the updater's asset filter and the sole asset on every prior release. Confirm asset size and GitHub API digest (`sha256:<64 hex>`) match the built/copied installer. (`Services/Updates.cs`; GitHub Releases API; `agents/RELEASE.md`.)
- [ ] Fill the notes SHA block with that exact digest, then verify the release body and asset after publication. If notes are corrected, documented method is `gh release edit v0.6.0 --notes-file notes.md`. (`agents/RELEASE.md`; prior release note format.)

### 9. Post-ship checks

- [ ] Open the repository page and confirm `main` shows the intended 0.6.0 commit with no accidental extra files or personal details. (Target repo: `https://github.com/DVS-code/Vice-City-Studio`.)
- [ ] Open `https://github.com/DVS-code/Vice-City-Studio/releases/tag/v0.6.0`; verify title, tag, full notes, report link, Save Garage credit, unsigned/story-mode caveats, checksum and `Vice.City.Studio.Setup.exe` asset. Download and hash the asset; it must match the notes SHA and recorded local build. (Prior release checklist in `agents/RELEASE.md`; updater verifies GitHub digest.)
- [ ] Verify the public `/releases/latest` API returns `v0.6.0` with the `Vice.City.Studio.Setup.exe` asset and SHA-256 digest; confirm from `Updates.cs` that a 0.5.1 app would see a newer version, offer the matching asset and validate the digest. This release run does not launch the game or VODKA.
- [ ] Confirm by `Updates.cs` comparison logic that a 0.6.0 app reports no newer version for the published `v0.6.0` tag. (`Services/Updates.cs`.)

## Evidence that could not be reconstructed

- The clone does not have Git tags v0.4.0-v0.5.1, so local `git show` for 0.5.0/0.5.1 and their Git object/tag metadata cannot be inspected. The public raw tag README snapshots and public release pages were used instead; local tag object/signing details remain **UNVERIFIED**.
- Public releases establish that later release tags and assets exist, and local `git log` records the release commits, but neither alone records exactly which commands or UI steps were used to push each past release. `agents/RELEASE.md` supplies a documented procedure, not a historical execution log. Do not represent the proposed 0.6.0 commands above as reconstructed historical fact.
- The Vice City Modz invite is complete: the owner-confirmed URL https://discord.gg/xfcRJTG3Z6 is in Updates.cs and was tested live by the owner.
- 0.6.0 gameplay claims that need the owner's pass remain **UNVERIFIED IN GAME**, as itemized above. The current TODO specifically says no new game launches until the owner runs them (`agents/TODO.md`, RESUME HERE).
