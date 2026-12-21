# What still needs adding or fixing

## RESUME HERE

**2026-12-21, night: the owner's overnight list is [OVERNIGHT-BRIEF-2026-12-21.md](OVERNIGHT-BRIEF-2026-12-21.md)** (textures of own models in the game, shadows, flawless converted cars, review, faster and easier, release 0.6.3).

**2026-12-21: 0.6.3 released** (overnight run: the owner's brief `agents/OVERNIGHT-BRIEF-2026-12-21.md`; installer SHA-256
d0a292f50ff4bcf10057aa5413b408259ad067fd6a0c3e6aa86dadc1573e1928).

**2026-12-21: 0.6.2 taken down by the owner** (turned back into a draft on GitHub; the tag `v0.6.2` stays). Side window stickers were not in the shop.
Fixed since, not released (see CHANGELOG Unreleased). Game launches allowed again by the owner later on 2026-12-21 (own runner copy):
- [x] Window stickers' Add to the shop: lists into the kit's `AB8E6E7D` (KNOWLEDGE, Window stickers). In game: UNVERIFIED.
- [x] Hood on the car, lid struts hidden, lamps of the same part first (KNOWLEDGE, Hood and trunk of the owner's GT-R). In game
  2026-12-21: a fresh GT-R's hood opens over its engine bay, no struts show (`agents/evidence-2026-12-21/car-gtr-zion2-game.jpg`).
- [x] GT-R tune, owner **[game]** 2026-12-21: 200% torque, "only goes fast in reverse", forward as slow as reverse was. Offline: the mod's
  zion2 handling differs from the game's in two numbers only, peak torque 302 -> 604 and final drive 4 -> 3.19; the ratios are untouched,
  reverse first (-2.98, 4.17, 2.34, 1.66, 1.23, 1, 0.85), and `Handling` writes forward gears only. Nothing is flipped. Torque at the
  wheels (peak x gear x final): stock 1st 5037, reverse 3600; tuned 1st 8035, 2nd 4509, reverse 5742. Likely (UNVERIFIED): 1st gear has more
  than the tyres take and the game cuts power, while reverse, a taller gear, pulls clean. To try: 150%, or a taller 1st gear. The shop
  could show torque at the wheels per gear against the stock 1st gear.
  **Later the same day the owner said another converted car does it too, untuned** (the BMW on the willard, never on the dyno): that
  mod has no handling file at all (only lamp lists, a lamp copy and the engine sound), and the GT-R's wheel, hub and drive bones match
  stock zion2, so the tune is not the cause. **Measured in game 2026-12-21** (KNOWLEDGE, Handling, Reverse against forward): the stock
  willard and zion2 reverse as hard as they go forward over 10-20 m, the BMW is as the stock willard, and the tune made the GT-R faster
  forward (20 m in 2.60 s at 63 km/h, stock 3.10 s at 36). Nothing to fix; told the owner that reverse in this game is strong on every car.
- [x] BMW dented and roof patches: thinning (KNOWLEDGE, Thinning dented the owner's BMW). The owner re-saves the car in Car Parts. In game
  2026-12-21: roof whole, doors smooth.
- [x] A white dot on the BMW's rear deck at all times: the table of lamps lacked willard's boot light (KNOWLEDGE, A lamp missing from the
  table). vicerpf now keeps every lamp the donor had, with no points. In game 2026-12-21: no dot by day or night. Mods only need installing
  again (the fix is in the install), with the new vicerpf.exe.
- [ ] Owner to decide: zion2's brake lamps are on its trunk lid (rise with it, or don't light when braking); the bike rack spans lid and roof.
- [x] Character Editor beards, Lucia's neck seam, skin shading (2026-12-21, KNOWLEDGE, Skin and stubble): Jason's stubble from the generic
  stubble grooms, see-through; the face's and garments' normal maps from field d689b17f; skin toned to the face across seams; body skin
  with no picture keeps the neck colour with its real normal map. Checked in the hidden app; Jason's stubble compared with the game.
  Lucia not seen in the game (the scripts can't switch the player or spawn a person). Not fixed: Lucia's lashes draw as a brown fuzz
  over her lids.
- [x] Map Editor shadows (2026-12-21): the sun casts them in the view (a Shadows box beside the time of day). Seen in the hidden app,
  evidence `agents/evidence-2026-12-21/map-editor-shadows-off-on.jpg`.
- [ ] Still on the owner's list: editing navigation, collision and traffic nodes.
- [ ] **Backfire editor** (owner, 2026-12-21): look, colour, size and sound of a car's backfire, Forza Horizon 6's backfire banks as
  sounds to import. Researched, not built: `agents/BACKFIRE-EDITOR.md` (the game's `exhaust_vfxs.zmt`, 11 coloured exhaust flames
  sold in slot `exhaust_vfx`; FH6's 11 `Backfire_*.bank` FSB5 banks). Next: recolour one and see it in the game.
- [x] Map Editor (found by the owner 2026-12-21): the search boxes under Add object and Go to take typing (AllowFocusOnInteraction on
  their buttons); Your own model takes an .obj (`obj-glb`, `backend/src/obj_glb.rs`); own models with pictures inside the .glb show
  them in the editor (openvi `bake.rs` `embedded_texture`). The owner's "glb" was an .obj with an .mtl and DDS pictures. Checked in the
  hidden app (keys as posted messages, not a real mouse click: the owner to confirm) and by tests; the stage saved into a mod.
- [x] Own models in the game wear one picture (the first material's): a model of many materials, such as the owner's Forza stage
  (13), looks wrong there. Done 2026-12-21: each material its own drawable and texture, cut-outs see-through, collision its own
  piece (KNOWLEDGE, Own models, one drawable a material). Seen in the game, evidence `agents/evidence-2026-12-21/own-model-stage-*`.

**Faster and easier (2026-12-21, overnight).** Done: the Map Editor's Add object search runs off the UI thread, the last key's
answer shown (hidden app: "palm" gave 60 suggestions). Seen while testing, not changed:
- [ ] The first install into a mods folder took 210 s (the GT-R into the owner's runner, rebuilding the archives); the next ones 22-25 s.
  Say up front that the first one is slow (what the app shows meanwhile: not looked at).
- [ ] Saving a converted car takes 18-31 s with no steps shown beyond "Saving"; converting 10 s.
- [ ] A converted car on a donor with more than 255 bones (futo) loses door skins in the game without a word: warn in the Car Converter
  until it is fixed (below).
- [ ] The Character Editor's 3D view opens a few seconds after the page says the character is loaded; a test that frames the head
  right away sees nothing.

**Converted cars, fresh batch (2026-12-21, overnight).** The owner's four packs converted anew in the hidden app onto the same donors,
checked in the Part Editor and in the game (own larp copy, rig `check.lua`: beside stock comet7 by day, cabin, 30 and 70 m, lamps at
night, every door open). Evidence `agents/evidence-2026-12-21/car-*`. Saved into the owner's Mods folder and installed into their
runner with the app's install (after REvivedMP). Results:
- [x] GT-R on zion2: hood, trunk, both doors open; one steering wheel (the GT-R's); gauges and cabin whole; tail lamps lit at night.
- [x] Golf R on sentinelclassic2: hood, four doors and tailgate open; VW cabin and wheel; lamps lit at night.
- [x] Shadows: a converted car casts its shadow on the ground as the stock comet7 beside it does (`car-shadows-stock-left-gtr-right.jpg`).
- [ ] BMW M4 GTS on willard: hood and doors open, **the trunk lid stays shut**. The pack is a body shell: its modder put the whole car
  into `body_a.modelbin` (25 MB, was 1.2 MB), every one of its 874,140 triangles on the root bone, so the lid is not told apart from
  the body (`forza.rs` takes a part's opening from its bones). A thin grey piece does swing up (which part it is UNVERIFIED). A fix would cut
  the shell's triangles that lie on the stock `trunk_a`'s surface into the trunk.
- [ ] Silvia on penumbraff: hood, doors, trunk open; but up close the paint shows rust patches and one door can be white, and from 30 m
  the whole car is rust-brown. The white door is the game's random spawn look (the GLB RS3 on tailgater2 got one too). The rust is the
  donor's wear masks (UV sets 30/31): stock penumbraff's paint is 58 to 80% worn on them, the converted one's similar, so a stock
  penumbraff likely looks the same. UNVERIFIED: a stock penumbraff not seen beside it (the mod replaces it). Owner to decide: a
  converted car without the donor's wear (all of 30/31 at (0, 1)) would always look clean.
- [ ] E46 M3 on futo (a fresh Forza car, extra): door skins and trunk lid **not drawn in the game**, though the Part Editor shows them;
  cabin, hood, lamps fine. futo has 296 bones, past what a 1-byte bone number holds (`mesh_store` `tie` refuses bones over 255;
  KNOWLEDGE, futo). Not installed for the owner. Start at how parts on futo's door bones are bound (stream 33).
- [x] A GLB car: the Audi RS3 pack written as a plain .glb by `forza-car`, then converted from the .glb onto tailgater2: hood, doors,
  trunk open; Audi cabin; its Forza livery stickers on; lamps lit at night.
- Not checked this time: brake lamps (no brake in the rig), indicators, engine sounds in the game, driving.

**0.6.2, released 2026-12-20 on the owner's word, from the owner's list of that evening** (installer `packaging/out/20261220-232452`,
SHA-256 b32a9a1651e3ca5390e2285ca8d3f7998d9ac7a0f8d145bf2aaa9aace49bebf4; evidence
`agents/owner-fixes-2026-12-19/2026-12-20-round2`). Runner now larp-more-better 0.8.0 (`C:\Games\LarpMoreBetter-0.8.0`); the owner's
mods were moved into its `mods` folder; VCS's custom mods folder must point there (the owner sets it).
- [x] Crash 0x80000003 with larp-more-better: loader starts in DllMain. Seen working in the owner's game.
- [x] Two steering wheels on the converted GT-R: **found by the owner 2026-12-21 [game]**. The donor variant they used had a steering wheel upgrade fitted, which drew its own wheel beside the GT-R's; setting the steering wheel back to default left one. The built model has one wheel, as found here. Clearing a donor's fitted steering wheel on conversion: on hold until the owner says otherwise.
- Owner's tip (2026-12-21): some donor cars have a variant with the upgrades unlocked; use one for a conversion that needs upgrade slots (side stickers: 22 cars' kits have the list already, `KNOWLEDGE.md` Window stickers).
- [x] Silvia without working lights: in own runner copy with the owner's installed mods, headlights light the road, tail lights,
  marker and plate glow. Nothing changed; ask the owner what they saw if it still happens.
- [x] Upgrades the donor lacks: window stickers, **Add to the shop** (kits' offers list). In-game UNVERIFIED.
- [x] Character Editor like the game: own brows/lashes (face check, stand-ins), fading hairline. Beards, neck seam and skin shading
  done 2026-12-21 (above).
- [x] Map Editor time of day and look (sky, haze, filmic tone, night street lights). No shadows.
- [x] Points of light of converted lamps (below). [ ] Forza's material patterns (below), not started.

0.6.1 released 2026-12-20, on the owner's word once the donor's dots were fixed ("this is the only thing left todo and then you can push
the update"). Items below that stay unticked were not seen working in the game. Cars have to be converted again.

Seventh build, 2026-12-20, the release (evidence `agents/owner-fixes-2026-12-19/0.6.1/seventh-build`; installer `packaging/out/20261220-144553`,
SHA-256 ae9d3f4e...7cad5b; backend 131 and vicerpf 138 + 35 + 1 tests pass): the donor's points of light are switched off (KNOWLEDGE.md, Points of light).

Sixth build, 2026-12-20 (evidence `agents/owner-fixes-2026-12-19/0.6.1/sixth-build`; its installer was replaced; backend 131 and vicerpf 137 + 35 + 1 tests pass): the owner's list of 2026-12-20, see below. The GT-R they
play with was converted by an older build: it has to be converted once more.

Fifth build, 2026-12-20 (its installer was replaced; evidence `agents/owner-fixes-2026-12-19/0.6.1/fifth-build`; backend 118 and vicerpf 137 + 35 + 1 tests pass):
- [x] **The game crashed while loading** with a converted car that has lights of its own (owner, 2026-12-20, `NIS-GTR-17-on-zion2`). The fourth
  build fixed a real fault, but not the one that crashed. The cause: a list lay across two pieces of the game's memory. See Metadata in
  KNOWLEDGE.md. Fixed in every writer, and the owner's mod (as they saved it at 05:30, with its TE37 rims) installed into the runner again.
  The game loads with it (owner's run of 05:42, loader log). Anything installed by an earlier build needs **Build again** in the Mod Manager.

Fourth build, 2026-12-20 (evidence `agents/owner-fixes-2026-12-19/0.6.1/fourth-build`; its installer was replaced):
- [x] Upgrades fitted on the Upgrades tab show in every vehicle tab (app only, seen on the hidden desktop).
- [x] The Part Editor's Install left out wheels changed after the last save; the owner's TE37 rim on that car was lost to this. They picked it again; it is in the mod and installed (fifth build).

Third build, 2026-12-20 (evidence `agents/owner-fixes-2026-12-19/0.6.1/third-build`; its installer was replaced; backend 116 and vicerpf 134 + 35 + 1 tests pass, 57 of 57 modified Forza cars convert):
- [ ] Converted cars with the whole engine bay and interior, opening doors, hood and trunk, and their own lamps' light.
- [ ] **Upgrade parts** (UPGRADE-PARTS-CONVERSION.md): Forza's own and a mod's parts as options of the tuning shops, the Upgrades tab. To
  check: each shop slot offers them, they fit, and the game's part they stand for goes.
- [ ] **Lights tab**: a moved, recoloured, dimmed and turned-off lamp at night.
- [ ] **Window stickers** (Livery Editor). To check: a recoloured one, one with an own picture, an added one (does the shop list it? what
  is it called and what does it cost?), one on a side window (does it read the right way on both sides?), and one on a converted car.
- [ ] **Ride height** (Wheels tab). To check: the car stands as in the picture, drives, and keeps it after a shop visit.
- [ ] Wheel edits show in every vehicle tab; installs take seconds.

- [ ] **Livery textures** (owner, 2026-12-20): `Liveries.FreeTextureAsync` took the first unused props texture, the same one on every PC, so two
  people's livery mods showed one picture. Now any at random (60 tries), then the old order. Saved liveries keep theirs.
- [ ] **Own models' textures** in the Map Editor (owner, 2026-12-20): the same fault in `OwnModels.FreeLookAsync`. At random now: the first of 1024
  pixels or more, or the largest of 24 tries, as the picture gets the texture's size; then the old order. Saved models keep theirs.
  Both methods passed a test of their own, word for word with stand-ins for the game. UNVERIFIED: how many of the game's textures fit,
  how long the first pick takes (one try is up to four vicerpf runs), and, in the game, a livery and a model on a texture other than the first.
- [x] **Points of light of converted lamps** (owner's Discord picture of an RX-7, 2026-12-20): one dot per LED, as the game's cars have
  (KNOWLEDGE.md, Points of light): the lamp table rebuilt byte for byte for all 426 of 15 class lists; the owner's GT-R gets 36 points
  on 10 lamps, seen in the game at night (evidence `agents/owner-fixes-2026-12-19/2026-12-20-round2`).
- [ ] **Forza's material patterns** (owner's Discord, 2026-12-20; another modder bakes FH6 materials to image textures, a tail light's
  glass with its fine pattern): Forza's materials are tiled textures; a converted car gets the GTA finish of its material and loses
  them. Research done 2026-12-21 (KNOWLEDGE, Forza's material pictures): the pictures each material names, nearly all in the shared
  `media/Cars/_library/Textures.zip`, `swatch()` decodes them. Left: which parameter is which slot and its tiling (UV scale), and a
  texture of the car's own to bake them into (as the livery has, `Liveries.ConvertedPlanAsync`).

**The owner's list of 2026-12-20, done** (KNOWLEDGE.md, "What the game does with a converted car" and "Gauges"):
- [x] Converted cars with the wheel on the right: the game has no such car, so the cabin is mirrored. Seen in the game (R32 on zion2).
- [x] Gauge clusters: the stock sheets on the car's own dials. Needles seen moving in the game (GT-R 17 on zion2), with a test loader that
  keeps them drawn, as a script's camera shows none on any car. Not seen in the game's own first-person view.
- [x] Paint, the donor's cabin, lamps, places of exhaust and plates, the License plates tab, the warning about a bumper in an upgrade's place.

**Left over from it:**
- [x] The donor's small dots of light at its own lamps' places: found in the class lists and emptied for converted cars (KNOWLEDGE.md, Points of light). Seen in the game.
- [x] Writing in a mirrored cabin: none can read backwards (checked 2026-12-21). Of the owner's Silvia (mirrored) 203 converted pieces only the
  gauges have UVs and none a picture; gauges are made anew with their right always +x (`gauges.rs` `upright`). Forza's labels on the radio and
  switches are decal meshes, which `forza.rs` `look` leaves out: they are missing, not mirrored. Bringing them over would be new work; mirrored,
  each island's UVs would need turning along the axis that runs across the car.

Earlier builds of 0.6.1:
- [ ] Forza engine sounds come with a converted car, Forza's own locked packs included (key in `backend/src/forza_keys.bin`, the
  owner's order), and the Car Tuning Shop plays them. To check in game: the converted car's engine pulling, coasting, idling; the host
  car (journey) sounds like the donor did; an NPC car that shared the donor's engine is unchanged.
- [ ] The converted car in the Livery Editor, Car Tuning Shop and Vehicle Browser; livery on a converted car. To check:
  the livery up close, on a replaced car and on an add-on.
- [ ] Lamp glass and light positions on converted cars. To check at night: headlights, brake, indicators, markers light
  up, in the right colour and place. The last byte of vertex stream 25 is unknown; if lamps stay dark, start there.
- [ ] Mod Manager: **Delete…** uninstalls a mod and deletes its project folder (owner, 2026-12-19). To check: with a real
  installed mod, then that the game starts without it.
Second build of the day, checked offline: backend 104 tests; all 1,100 engine packs of Forza open; a Skyline GTR '97 brings its
own engine and exhaust (`mod check` 0 errors, 153 files); the tuner plays a converted car's recordings from its mod, others'
from the game (the owner's Vigero mod, on a copy); deleting tried on five made-up mods in a scratch mods folder, with a
read-only file, and with a file in use (folder stays whole). Evidence `agents/owner-fixes-2026-12-19/0.6.1/second-build`.
First build, checked offline 2026-12-19: backend 102 tests and vicerpf's pass; in the app a BMW M3 (its exhaust from a plain pack), a Skyline
(replacing and as a new car) and a race car with a livery of its own were converted, saved and shown in the other tabs;
`mod check` had 0 errors for each mod. Evidence `agents/owner-fixes-2026-12-19/0.6.1`. Installer: `packaging/out/20261219-211825`,
copied to `dist` (SHA-256 af2e7423...6ccd43d); the first build was `20261219-203505`; the public 0.6.0 one is in `packaging/out/20261219-174334/setup`.

State 2026-12-19, end of day: every item on the owner's list that can be done offline is done. Nothing is committed.
What is left needs the owner's run in the game. Cheapest proofs, each with a control run without the mod:
- Animation Editor: a changed clip plays. - FiveM and NFS import: one converted car of each drives, doors open.
- Navigation: people avoid a blocked piece of pavement, and walk around an added object.
- Collision: the player walks through a wall that was taken out, and not through the next one.
- Car Tuning Shop: a car with much more torque pulls harder; two tuned cars from two mods both do.
- Two map mods in one place: the objects of both stand there.

Owner: Claude (Codex is off the project as of 2026-12-17; its code that passed tests stands, its fallback/LOD audit
conclusions are superseded, see the own-models item). Rules: hidden-desktop game runs only (agents/TESTING.md),
test-only mods folder, frames over log counts; `savetool/` is not ours; no commit/push/release; keep the Debug build
and backend + vicerpf tests green; don't reopen ticked items (the Fix section, Sound Editor, multi-port saves,
Texture Editor, Outfit empty slot). Route 1 (placed donors) code stays as it is until the owner decides keep or drop.
Research (2026-12-18, owner order): Codex is back on for RESEARCH ONLY on the unticked Add items below -
findings land in `agents/RESEARCH-FROM-CODEX-2026-12-18.md`, one section per item, every claim cited and
UNVERIFIED until Claude checks it against the tree, KNOWLEDGE.md and a game run. Implementation stays
Claude's; Codex does not write code or edit this file.

Plan: every unticked Add item, in list order, each to its acceptance with game proof, then one combined game pass
with a fix-and-retest loop. A blocked item gets its blocker in its audit note and the run moves on.
NO GAME LAUNCHES from 2026-12-19 (owner, verbatim: "okay going forwards no more game launches build everything out
with the resources available"). Build each item out with offline tools, unit tests, builds and headless app tests
only. Where acceptance needs game proof, the item stays unticked with the blocker "game proof waits for the owner's
run". The combined game pass is blocked by this rule.
Stop at the rule (2026-12-19): run hd2 (an item 16 timed pull: trigger RIGHT at 200-214 s, logging
`vehicle.speed`) was interrupted while it started. Larp was stopped and no frames or results were taken. The host's
`in.txt`, `start.lua`, `vicerpf_mods.dll` and `vcs_gamelink.dll` were then restored from `$S/hostbak` (hashes match).
The camera/speed builds in use until then are in `$S/hostlast`.
Order: 1 converted clothes detail, 2 own-model collision, 3 own-model materials, 4 faster install/uninstall
(incremental plans + large-archive benchmark; rollback done), 5 Character Editor, 6 export map assets, 7 window
stickers, 8 Wheel Editor fold-in, 9 Vehicle Workshop flow, 10 custom pictures on clothing, 11 traffic nodes +
navmesh generator, 12 Livery Editor, 13 add-on cars, 14 custom wheels import, 15 FH6 rim conversion, 16 Car Tuning
Shop, 17 RPF indexing, 18 skin textures + face tattoos.

Test kit (session scratchpad, recreate from TESTING.md if gone): app runs `app.ps1 -Commands <file>`; game runs
`kit/<run>.ps1` through `kit/hidden.ps1`; Larp test host `D:\vcs-audit-vcs-audit-aa782941` (pad file `in.txt`:
press A until 130 s, or the account picker stalls the run; Lua driver `mods/vcs/audit/scripts/start.lua`; Lua
`model.info`, `object.near`, `types.info` help with checks). Restore the host's `in.txt`, `start.lua` and DLLs after.

Done this session: step 0 (records corrected: hash note, KNOWLEDGE "near the player"); item 1 converted clothes
detail (ticked; g20 better than g13, still open at the front: see its audit).
VODKA addendum: static checks done (see "Verify the VODKA closures"): no defect; live parts wait on the owner's run.
Never launch VODKA or the game under it.
Item 2 own-model collision: ticked (a box fitted to the model, g21: the player stands on it).
Item 3 own-model materials: ticked (vicerpf `VCSDEP` makes the entry list its texture; g24 shows the textured cube
lit near; far levels to recheck in the combined pass with a camera facing the spot, see its audit).
Item 4 faster install/uninstall: ticked (vicerpf patches a deployed archive in place: car mod 6 s instead of 169 s;
g27 ran on the patched file).
Item 5 Character Editor: ticked (c4: outfit 1 shows the look made in the editor).
Item 6 export map assets: ticked (ex1: high, LOD and dictionary-member exports with their pictures and .map.json).
Item 7 window stickers: deferred behind item 12 (liveries are add-on models; a converted car can't carry a picture
yet). Wear UVs (sets 30/31) for added parts done and tested; see its audit.
Item 8 Wheel Editor fold-in: ticked (the Part Editor's Wheels tab; w2: red rims in game).
Item 9 Vehicle Workshop flow: ticked (Import / Configure / Materials / Build; w3: the R32 made with a finish
override and the interior left out draws whole in game).
Now: item 10 (pictures on clothing) ticked by the user 2026-12-19 (marked off by the owner; built per its audit). Item 11 traffic nodes + navmesh: unticked; the traffic-node editor is done and game-checked (rd3/rd5
vs control rd4; audit and KNOWLEDGE "Traffic nodes"), navmesh fitting is built (2026-12-19, see its audit).
road_nodes.rpf: 790 entries = 784 `nodesNNNN.zmt` tiles (776 with nodes) + 6 world-wide/train files (an earlier note
here said 785 tiles: wrong). Test mods test-roads and test-roads-app are both uninstalled from the host. $N = the
2026-12-18 session's scratchpad (gone; scripts $N/tn, drivers
$N/rd*-start.lua). Item 12 Livery Editor: ticked (lv6 app-built livery in game; lv9/lv10 middle and near models;
see its audit). The game draws a car's `_mid` model even 4 m away and `_hi` only right at the camera (KNOWLEDGE).
Livery test mods test-livery, test-livery-app, test-livery-mid, test-livery-hi exist in the test Mods folder, none
installed. Drivers $N/lv*-start.lua, scratch $N/lv, all-cars offline run $N/lvall.
Item 7 window stickers: ticked (a converted Forza car's factory livery, windows included: fl3 mid, fl4 near; see its
audit). Test mod test-forza-livery (BMW 325i FD on futo) is INSTALLED on the host, 6th in load order; drivers
$N/fl3-start.lua, $N/fl4-start.lua, scratch $N/ws (render.py draws a .glb with its picture).
Combined pass to-do from items 7/12: frame a converted/livery car from far off (plain expected).
Item 13 add-on cars: TICKED 2026-12-18 (see its audit and KNOWLEDGE "Add-on cars"). No pack folder: every file is
added inside the stock archives by vicerpf `mod addon` (src/addon.rs); the index and class manifests get `.vcsadd`
files merged at install. Game runs ad1-ad22 (drivers $N/ad*-start.lua, prototype $N/adpy, dumps $N/ad). App: Car
Converter "Add it as a new car instead" -> Part Editor "Add it as a new car" (saved in vcs-parts.json `AddOn`); app
tests $S/t1/ao1.txt, ao2.txt. Host now: test-addon (vcsamb) and R32-addon (gtr32 on bogan) INSTALLED; R32-workshop
UNINSTALLED for ad22 (its source folder is kept in the test Mods folder; reinstall if a later run needs it).
Cars drawing black/purple for a while (ad19-ad21, the player's car too): likely the streaming KNOWLEDGE notes for the
cube, UNVERIFIED; combined pass: one control run without the add-on mods.
Item 14 custom wheels import: TICKED 2026-12-19 (see its audit; KNOWLEDGE "Wheel models and imported wheels"). New
script camera `camera.look(x,y,z, tx,ty,tz [,fov])` / `camera.off()` (gamelink `camera_look`/`camera_off`, loader
prelude): use it for distance shots (open view: above the road at heading 159.7 from the bogan at (-1011.2, -811.1),
height 1.2 + 0.45 x distance; driver $N/wi10-start.lua). The host's DLLs were restored to the originals on 2026-12-19.
The camera builds are in $S/hostlast, and rebuilding from the tree gives the same features. Drivers $N/wi1..wi12-start.lua, wheel scratch $N/wh, $N/whpy, $N/turn.
Item 15 FH6 rims: TICKED 2026-12-19 (backend `forza-wheel`, Wheel Editor "From Forza Horizon 6"; test mod
test-fh6-rims, NOT installed; game run wi13). Host now: test-map, test-char, test-outfit, test-forza-livery,
test-addon, R32-addon, test-wheels (7th; wi10 state) installed.
Item 16 Car Tuning Shop: BUILT 2026-12-19, UNTICKED (blocker: game proof waits for the owner's run; see its audit).
It reads and writes the real handling (`Services/Handling.cs`) and lists each car's upgrades. App tests tu1-tu4
passed. The test mod test-tuning holds only runs (tuning/bogan.json, futo.json); its handling file was deleted.
gamelink `vehicle.drive` was removed and `vehicle.speed` kept.
Item 17 RPF indexing: TICKED 2026-12-19 by the owner's call ("The \"seconds or it doesn't count\" condition is
waived"; see its audit for the measured numbers, one of which is over the minute the owner's note gives). Backend
`index --parts people|map` (index.rs) + app `Services/GameIndex.cs` (starts after the first frame, bar with Stop,
Setup button, pages wait via `ToolRunner`). App tests ix0-ix5 in $S/t2, $S/t3 (profiles app2.ps1, app3.ps1,
app3n.ps1 = indexer off). $S/t2/work is fully read ahead; $S/t3/work has people only.
Item 18 skin textures + face tattoos: TICKED 2026-12-19 by the owner's decision ("if you actually already built it
and app-tested it offline (the Skin tab is live in the app), tick it off"). Built and app-tested offline (backend
`face-skins`, `Services/FaceSkins.cs`, the Character Editor's Skin tab); in game UNVERIFIED. Owner, later the same
day: "scratch the park ... write it up like any other finished feature (docs + changelog). It's going in this
release." Docs: docs/11-characters.md "Character Editor" > "Skin and face tattoos"; CHANGELOG Unreleased New.
See its audit (2026-12-19).
Item 17 owner decision (2026-12-19): vendor SixNG + OpenVI at the pinned revs into third_party/ and patch them (export
links store textures without PNGs; the bake writes a PNG only when from_store can't read it); add both to
THIRD_PARTY_NOTICES.md; re-measure a never-visited area and tick if it drops to seconds. DONE so far: vendored
(identical to the cargo checkouts before the change), patched (third_party/sixng/VCS-CHANGES.md,
third_party/openvi/VCS-CHANGES.md), backend `[patch]`es onto them, notices + packaging/licenses/SixNG.txt,
OpenVI.txt. Link stats vs PNG stats: same decisions on 2,654 textures (backend/examples/linkstats.rs; stats from a
<=256 px mip were tried and REJECTED: 70 alpha flips). Timing run lk1 (app, $S/t2/lk1.txt: areas (300,-500),
(-1500,1200), (800,900); PNGs before: 26,540) - see item 17's audit for the result.
RESULT: not seconds (A/B: 15-25% faster export + bake, ~85% less disk). Owner call the same day: tick it; done.
The seven owner fixes of 2026-12-19 (next section) are ticked, offline; "after" screenshots in
`agents/owner-fixes-2026-12-19/after/`. The owner judges the dyno's look and sound (fix 4).
Item 1 (animations) is finished offline, 2026-12-19; its game proof waits for the owner. Items 2 (FiveM) and 3 (NFS) are
built and checked offline the same day; their game proof waits for the owner. Items 4 and 5 (navmesh, collision) too. Item 6 (item 16 offline): done.
Now (owner, 2026-12-19, "okay do these next"): 1 Animation importer and editor, 2 FiveM import, 3 NFS import, then
4 item 11's navmesh generator, 5 Map Editor navmesh/collision editing, 6 item 16 (offline only). (Item 17's new-area
loads: closed by the owner's tick; the bake-side alpha/normal idea in its audit stays an option, not on the list.) All offline; game proof waits for the owner's run. The combined game pass is blocked (no launches).
Fixed on the way: two builds of one garment at once (os error 32 on the layout PNG; `Outfits.MakeAsync`
waits for a build already running; app test pr7/pr8: none, pr6 had 3). test-outfit now has the no-growth printed tee.
The test host has test-map, test-char, test-outfit, test-forza-livery, test-addon, R32-addon and test-wheels installed, in that order (NIS-SkylineGTR-97-on-bogan and R32-workshop removed) (`probe_tmp` tests in
backend parts.rs and vicerpf model.rs are throwaway probes: remove them before a release). Its `in.txt` now presses Y only
once, at 150 s: Jason spawns on foot, and a second Y puts him in the car. Don't teleport him to (-1004, -806, 2.4):
the car is parked there. Restore the host's `in.txt`, `start.lua` and DLLs from `$S/hostbak` when the session ends.

Status after 0.5.0 (2026-12-14; scope expanded 2026-12-17). Tick items off here when done, and say how each was checked.
"Test" means a run in TESTING.md's terms. Prefer frames from a game run over log counts.
Scope update (2026-12-17): the three named Fix items were closed as-is pending a VODKA user's failure report.
The user included 21 Add items in this run; one was subsequently closed as-is, leaving 20 unticked Add items.
**Convert rim models from FH6** remains in scope immediately after Custom wheels import.

## Owner fixes — 2026-12-19 (PRIORITY: before the remaining Add items)

Owner-reported from the live app, with screenshots in `agents/owner-fixes-2026-12-19/`. Work these before the
unticked Add items (animation importer/editor, FiveM import, NFS import, navmesh items). The no-game-launches
rule still stands: app screenshots and offline checks only; anything needing game proof stays unticked with the
blocker "game proof waits for the owner's run".

- [x] **Part Editor Wheels tab shows the donor, not the converted car** (owner, 2026-12-19, verbatim gist: "i
  have my converted car in the part editor open but when i go to wheels its the base model not the converted
  model, i want the wheels tab to show the converted model"): with a converted car open in the Part Editor
  (NIS-SkylineGTR-97-on-bogan, Parts tab correct), switching to the Wheels tab loads the base/donor car (a stock
  sedan) instead. The Wheels tab must show the same converted model that is open in the Part Editor, so wheels
  are fitted to the car the user is actually editing. Screenshots: fix1-wheels-tab-parts.png (Parts tab, the
  converted Skyline), fix1-wheels-tab-wrong-car.png (Wheels tab, the wrong base car).
  Done 2026-12-19. The tab draws the car open on the Parts tab. App run r1: NIS-SkylineGTR-97-on-bogan opened, Wheels
  tab shows the Skyline, a rim chosen, undo and redo there, back to Parts with the project as it was. Not changed: the
  Parts tab draws the factory wheels after a rim was chosen. UNVERIFIED: whether a wheel change reaches an add-on car.
- [x] **Cut the UI wording** (owner, 2026-12-19, verbatim gist: "on the car converter page and some of the other
  pages, way too much wording for helpful information which is good but belongs in documentation not the UI"):
  the help text itself is good — it is in the wrong place. Pages should carry labels and short hints only; move
  the explanations into the matching Documentation pages, and keep the docs wording (it is already written).
  Screenshot: fix2-car-converter-wording.png (the Car Converter's step text and the Vehicle Workshop panel).
  Done 2026-12-19, by app screenshots: Car Converter, Map, Setup, Part, Wheel, Vehicle, Save, Tuning, Character and
  Outfit pages; the text went to docs 02, 07-cars, 09-wheel-editor, 09-tuning, 11-characters, 11-outfits and 14. Left as
  they were: the UV Editor's tooltips, the Plugins warning, Sound Editor, Model Swap and Scripts.
- [x] **Livery Editor: the car looks broken up, and the livery must show in 3D** (owner, 2026-12-19, verbatim
  gist: "the livery editor is awful the car looks broken up and not solid also the livery should show in the 3d
  of the car"): the Layout view renders the car as separated flat white pieces (panels floating apart, wheels
  missing) instead of one solid car — that view has to present the car solid, the way a user placing pictures on
  it expects. And in "The car in 3D" view the applied livery does not show at all (the page itself says "the
  livery shows in the game, not here") — the livery must be visible on the 3D car so users can judge placement
  without launching the game. Screenshots: fix3-livery-layout.png (broken-up layout), fix3-livery-3d.png (3D car
  with no livery).
  Done 2026-12-19: the layout draws the whole car, and the 3D car wears the livery. Checked by app screenshots and the
  backend's livery tests. How it looks in game again: waits for the owner's run.
- [x] **Car Tuning Shop: looks bad, too much wording, and the dyno must be a real simulated dyno** (owner,
  2026-12-19, verbatim gist: "the car tuning shop looks really bad and again too much wording and the dyno should
  not be static it should be simulated with sound and everything thats how it was envisioned... could use tons of
  work... make it a user friendly and real simulated dyno have claude take screenshots and get it right till its
  up to my standards"): rebuild the page. A dyno run the user starts: the car sits on the rollers, the pull is
  simulated — engine sound driven by the car's own numbers (its torque curve, gears and rpm range), the wheels/
  rollers moving, the power/torque curve drawing live as the pull climbs, ending with the run's figures, saved
  runs comparable as now. The current page labels its own preview "Static 3D preview — no live physics simulated"
  — that is exactly what the owner does not want. Also apply the UI-wording item here (the page is one of the
  worst offenders). Work by screenshot: take screenshots of your own UI as you build it, judge them against
  these screenshots and the owner's words, and keep iterating until it looks and feels like a real dyno — the
  owner reviews and has the final say. App screenshots only; the no-game-launches rule still stands.
  Screenshots: fix4-tuning-shop.png (the page as shipped: empty dyno panel, grey sliders, walls of text),
  fix4-dyno-3d.png (the static 3D dyno on the Banshee).
  Built 2026-12-19 (`Dyno.cs`, `EngineSound.cs`, `DynoRoom.cs`, `DynoGauge.cs`, `DynoChart.cs`), by app screenshots. Run
  r1: futo 118 hp / 147 N·m; with the exhaust upgrade 130 hp / 162 N·m. NOBODY HAS LISTENED TO THE SOUND. The owner has
  the final say on look and sound: reopen this if it isn't right.
- [x] **Character Editor buttons bug; Character and Outfit Editor models look awful vs the game** (owner,
  2026-12-19, verbatim gist: "issue with the character editor buttons and besides that bug the character editor
  and outfit editor could use major fixing to make the models look like how they do ingame they look awful in the
  editor. both could be improved on look accuracy"): two parts. (a) The Character Editor has a bug with its
  buttons — the owner did not name the exact button; work through the page's button interactions (the View in 3D /
  Parts / Skin tabs, the category chips, the item rows, Fits this character) and fix what is broken.
  (b) In both editors the 3D models look awful compared to how they look in game — flat, wrongly lit, wrong
  materials. Improve the look accuracy of the character rendering (lighting, materials, skin and clothing) until
  the editor's model reads as the same character the game shows. Screenshot: fix5-character-editor.png (the
  Character Editor's Skin tab and category row).
  Done 2026-12-19. (a) Every button of the page worked through in app run h1 (chips, items, search, undo, redo, save,
  delete, views). (b) Both editors share one studio light and person view (`Studio.cs`, `PersonView.cs`), take the finest
  copy of each model, and have true skin, eyes, hair and cloth colours; judged by screenshots (h2, h3) against the game's.
- [x] **Outfit Editor: the picture added looks nothing like what is on the model** (owner, 2026-12-19, verbatim
  gist: "the picture i added looks nothing like whats on the model for the outfit editor"): the owner added a
  picture (a neon palm tree, IMG_6268) to a garment; on the model it came out as a garbled purple pixel mess on
  the tank top — not a low-detail version of the picture, a different-looking image entirely (see the garment
  preview thumbnails in the screenshot: even they show an abstract purple splatter, not the palm). Fix the
  picture printing so the picture the user adds is recognisably the picture on the garment — check the whole
  chain: how the picture is sampled into the garment's colours, its orientation/flipping, its colour mapping and
  the triangle printing. Screenshots: fix6-picture-source.png (the picture he added), fix6-outfit-on-model.png
  (the character wearing the result, with the Picture layers panel and previews).
  Done 2026-12-19, offline. Cause: pictures were printed as one colour a triangle, about 2.5 cm each; side and colours
  were right, the detail was lost. Now they are printed the way the game prints its own (`decor.rs`, KNOWLEDGE "Prints
  on clothes"): a real picture, and only on the outfit changed. App runs q1 and q2: the palm is plain to see on two tank
  tops (front and back), a jacket, shorts and an outside shirt; save and reload keep it. `outfit-check`: the tag is set
  and read back in all 2,700 outfit files. `mod pack`: the pictures read back out of the rebuilt stores (mean difference
  0.07 of 255). Blocker for the game part: game proof waits for the owner's run.
- [x] **Documentation is about the tool, for public users — not internal notes** (owner, 2026-12-19, verbatim
  gist: "please remind claude that the documentation is about the tool for public users not internal notes"): the
  shipped Documentation currently contains internal material: the add-on cars page carries "Loader and archive
  work that will be required later" and "Open questions before coding" (vicerpf installer internals, loader
  design questions), and a whole page "Fluxer Mods Tooling — reverse-engineering references" says it was
  "Collected 2026-12-16 by Vyxen, at the user's request" and catalogues third-party RE projects. None of that
  belongs in user docs. Move internal material into agents/ (it is useful — keep it, in the right place) and
  rewrite the affected docs pages as documentation of the tool for its users. Screenshots:
  fix7-docs-internal.png, fix7-docs-open-questions.png, fix7-docs-re-roundup.png.
  Done 2026-12-19: docs/18 is rewritten for users (app screenshot r3); its research is `agents/ADD-ON-CARS-RESEARCH.md`
  and the reference list `agents/FLUXER-MODS-TOOLING-REFERENCES.md`. All other docs pages were searched for internal
  words: none found. `packaging/out/20261219-044033` still holds the old pages: build a new package for a release.

## Fix or confirm (highest first)

- [x] **Map Editor, your own models: do they show in the game?** Closed as-is by the user on 2026-12-17; no
  additional proof is required unless a VODKA user reports that the feature does not work. Existing results and
  diagnostics below remain an honest record of what was and was not observed.
  Implementation note: keep the existing `MapPage` -> `MapEdits.SaveAsync` -> `OwnModels.SaveAsync` path. Treat the
  map edit, copied `.glb`/`.json`, generated `.zdr`, and `am_utilities.ztyp` entry as one transaction; keep
  `OwnModels.Key`, `ModelId`, `Entry`, and the carrier's `VCSLIKE`/`VCSVIRT` handling stable. A loader read count is
  not enough because DirectStorage may bypass it; require a correctly facing frame before changing the design.
  - [x] Run a game test where the camera faces the spot: stand at (-1026, -847), heading 0, with own models
        placed around (-1028, -826). Look at the frames.
        Done 2026-12-17 (runs g1 and g2, `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g1-g2-map-car-clothes-menu`): the spot was moved into the
        game's stable spawn view (Food & Pharmacy, from the car at (-1003, -807)), own model `vcs_tower` at
        (-1020, -812), 50 %. **It is not drawn**, in g1 or after a restart (g2), while the stock-object edits of the
        same mod show in the same frames. Its entry (hash `7758dbd59b1e8ec1` in `am_utilities.rpf`) is in the rebuilt
        `levels.rpf`; ReadFile reads: 0, against 2 for the carrier `prefab_am_concrete_base_01.zdr` and 1 for
        `am_utilities.ztyp`. Next is the "replace stock drawables that no map uses" step below.
    Implementation note: use `agents/TESTING.md`'s hidden `game-run.ps1` and `test-kit/start.lua`, with a test-only
    mods folder and a restart between runs. If a new command is needed, add it to `MapPage.TestAsync` and route it
    through `PartsPage.Test.cs` under `#if DEBUG`; do not use the user's desktop or mod folder.
  - [x] Log DirectStorage requests (VIctory: `VICTORY_DSTORAGE_LOG`; find Larp's equivalent) to see whether the
        new `<name>.zdr` is requested.
    Implementation note: make the loader request trace opt-in through the existing host/logging path (`Vicerpf` and
    `modloader`), and leave normal installs quiet. Compare the exact hashed path and model name, not only file-read
    counts; do not change archive lookup or streaming behavior while adding diagnostics.
  - [x] If the game never loads an added entry: change own models to **replace** stock drawables that no map
        uses. Find those archetypes by scanning every map file for the archetype hashes. Replaced entries are
        proven to load. Change `OwnModels.cs` (one stock model per own model) and `map-own`.
    Implementation note: reuse `ArchiveBrowserPage`/`Vicerpf` for the read-only archive scan, then make the
    replacement mapping explicit and one-to-one in `OwnModels` rather than guessing from the viewer. Preserve the
    stock `.ztyp`/`.zmap` formats and keep a reversible record of each donor; a donor used by any map or another mod
    must never be silently overwritten.
    Built (2026-12-17), not yet shown working: `map-donors` (backend `map.rs` `donors`) lists the named `.zdr`
    entries of a carrier archive whose archetype no map file places (it scans all 229 309 placed archetypes); for
    `am_utilities.rpf` that gives 5 donors (`prefab_am_rumblepatch_01a/01b/02a/02b`, `prop_am_carwash_wax_01a`).
    `OwnModels.AssignAsync` gives each own model one donor, recorded in the mod's `own-models.json` (reversible:
    a freed donor gets its stock `.ztyp` item back, and donors used by another mod in the projects folder are
    skipped); `map-own --as <donor>` builds the drawable under the donor's entry name and model id, and the donor's
    `.ztyp` item gets the own model's box, radius and draw distance. App test: the rebuilt `test-map` holds
    `prefab_am_rumblepatch_01a.zdr`, and the map entity's model id `6677c4b37a3aa834` matches the item's.
    Game run g3 (Larp, hidden desktop, test-only mods folder, same spawn view): **still not drawn**; ReadFile
    reads of the donor entry 0 (carrier 2, `.ztyp` 1, the edited `.zmap` 1). Since the donor was never placed by
    stock maps, it may be streamed in a way that a newly placed entity doesn't trigger, or the read goes through
    DirectStorage (next step: the request log above). Run g4 repeated g3 with Larp's persistent DirectStorage
    store (`cache\dstorage`) set aside, to rule out stale cached reads: still not drawn. Larp's
    `larp_hle::modules::dstorage=debug` filter printed no request lines, so Larp gives no request trace. A donor that *is* placed somewhere (and moved there) would
    be the next design to try; it costs one stock object per own model.
  - Test: a frame showing the model where it was placed, at two distances (LOD), and after a game restart.
  Implementation note: check the near and far drawable boxes against the `.json` bounds written by `map-own`, then
  verify the saved mod reloads through `MapPage` without stale `WorldScene`/`MapEdits` state. Keep the test muted and
  treat a missing frame as failure even when the loader log looks correct.
  Audit: Skipped pending the user's own game check. The save/install path is present, but no new hidden game frame or
  restart result proves that an own model is visible at both LODs.
  Audit (2026-12-17): Game-tested on the hidden desktop (Larp, test-only mods folder): **not visible**, before and after
  a restart. See the sub-item above. The replacement design is now built (see the sub-item) but run g3 still shows
  nothing (g4 also without Larp's DirectStorage cache); still partial. Larp printed no DirectStorage request
  lines even at debug, so the request-trace sub-item needs a loader-side hook in `modloader` first.
  Audit (2026-12-17, runs g14 to g16): **cause found and the fix shown in game.** New Lua calls `model.info` and
  `object.near` (gamelink, over Z-ROX) showed that the game has **no model** for the unplaced donors, with or
  without the mod (g14, g15). (Corrected later: it knows the models maps place *near the player*, not every placed
  model; see KNOWLEDGE.md.) So the entity was dropped. A hand-made
  variant (g16) put the tower's drawable in place of the placed `prefab_am_concrete_base_01` and pointed the entity at
  it. The entity is then there (`building aa9f659fdd536f63 (-1020.0, -812.0, 2.2) drawn`) and the frames show the
  tower in the spawn view (`IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g14-g16-own-model-registered-donor`).
  The request-trace sub-item is no longer needed. Both fixes were then built (2026-12-17):
  - [x] **Add-ons with no donor (the default now).** The mod loader asks the game to load and keep every type file of
        the installed mods (`modloader/scripts.cpp` `keepTypes`, gamelink `types_keep` in `gamelink/src/types.rs`),
        the way the game's own loader of listed type files does and VISE's loader does (issue #300, commit 6632fdb).
        The function is in our build at VISE's address (`0x01A24810`, called by the stock loader at `0x05807E81`).
        Every address was checked against the exe. One difference: the store's live vtable is `0x061CEEA0` (the
        static initializer at `0x05BB1EA0` replaces the base class's `0x061D0ED0`, which VISE checks). An own model
        is then its own archetype in `am_utilities.ztyp` and its own `<name>.zdr` beside the carrier.
        Done 2026-12-17: g17 (`types.keep` from Lua): the unplaced `prefab_am_rumblepatch_01a` became known within
        2 s, and the own model over it was drawn. g18b and g18d (two fresh starts, `test-map` saved by the app as an
        add-on, no Lua help): the loader logs `type file am_utilities: loaded and kept`, the game knows `vcs_tower`,
        `object.near` finds its entity at (-1020, -812) with its drawable (also 90 s later), and the g18d frames
        show the tower (`IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g17-g18-type-file-keep-add-on`).
        Not yet checked: two distances (LOD), and VODKA or other hosts.
  Audit (2026-12-17, isolated LOD diagnostic): the generated add-on `.ztyp` has the expected model name64
        (`8487db02daee346d`, byte-reversed as `6d34eeda02db8784`) and archetype joaat (`5906AB73`), and Larp logs
        `type file am_utilities: loaded and kept`. The saved `.zmap` contains the entity at (-1020,-812,2.2) with
        that archetype. Re-reading `mods/vicerpf_mods.log` shows `object.near` did return a live, drawn object at
        (-1020.6,-815.6,2.3), but its runtime 64-bit model hash is `c64189f8209a8ba1`, not the expected custom
        model identifiers; at the far query it returns the same object with `drawn=false`. Thus the nearby query did
        not miss the entity: the model identity at runtime is wrong (or the expected hash is wrong), and the LOD
        query proves near/far drawable state for the live entity. Correction: the comparison to `.ztyp` name64 and
        custom-model name64 was invalid. `object.near` calls `Entity::model().hash()`; `third_party/zrox/.../ids.rs`
        documents this as the game's opaque 64-bit archetype hash, distinct from file-name MurmurHash64 and the
        32-bit map joaat. The result `c64189f8209a8ba1` therefore does not by itself identify a wrong model. It
        proves an entity is present at the queried position, with a drawable near and no drawable at the far query.
        Frame evidence still needs to establish that this is the intended model and that the far LOD renders; the
        prior run was not a valid model-identity comparison and does not count as the requested LOD proof.
  Superseded (2026-12-17, Claude, at the owner's request): the "opaque hash" reading above is wrong. The 64-bit
        model id that `object.near` / `Entity::model().hash()` reports **is** the model's name64 (MurmurHash3 x64
        low half of the lower-case name), in the game's byte order; map and type files print the same id
        byte-reversed. Proof: g16 `aa9f659fdd536f63` = `prefab_am_concrete_base_01`, the pole spawned by name came
        back as `98c9a18a8e6d4e95` = `prop_am_utilitypole_02a`, g18 `7758dbd59b1e8ec1` = `vcs_tower`. So in the run
        above the object found (`c64189f8209a8ba1`, 3.6 m from the placement) was another object, not the add-on
        (its id would have been `6d34eeda02db8784`): that run did not see the add-on, and it is no LOD evidence.
        The item stays closed by the owner's ruling; the LOD check is still not done.
  - [x] **Placed donors (the fallback): built, not yet shown in game.** Used when the game isn't build 1.0.2.1 (the
        only one `types_keep` knows) or when `OwnModelsTakeOverProps` is set in settings.json. Game Setup exposes
        this option. `map-donors` lists the carrier archive's props placed at most 16 times and never otherwise,
        fewest first, with each placement's map-file entries. The app takes only donors whose archetype has no
        extensions. At save, the donor's placements are taken out of the map files as derived edits (kept out of
        `map.json`; `own-models.json` records the donor), and a freed donor's placements come back. A save also
        rewrites the own models when they were saved the other way (`OtherWayAsync`).
        Status: the first donor save chose `prop_am_utilitypole_11b`, and the install refused it (its archetype
        has 2 extensions, and a type file's lists can't be shortened). The extensions filter was added after
        that. With it, the donor is `prop_am_utilitypole_policetape_01a` (1 placement, at (-6428.5, 3313.6)).
        Scope-expansion prep (2026-12-17): saved the existing `lod-check` model with `OwnModelsTakeOverProps=true`
        and installed it into the isolated Larp test mods folder. The package maps the tower onto the placed donor,
        removes its stock placement, and keeps the `.ztyp`/map edits together. Hidden game run `r1-fallback-fixed-b`
        (`VCS_KEEP_TYPES=0`) found a failure: `model.info("prop_am_utilitypole_policetape_01a")` is false at both
        the custom location and its old location; `object.near(-1020,-812,2.2,12)` returns only the unrelated
        towzone sign and no tower. The far query also misses the custom entity. Frame sheet is
        `r1-fallback-fixed-b_sheet.png`. The fallback entity and donor archetype hash are present in the saved
        `.zmap` and `.ztyp`; copying the donor map's `_0x75D16ADF` resource list adds its LOD map reference but does
        not make the type load in the target sector. Diagnosis: the unproven part is how a non-kept type file gets
        registered for a map sector that did not previously use it; a donor from a distant sector is not sufficient.
        Audit (2026-12-17, user scope change): closed as-is per the user's instruction. No additional fallback, LOD,
        or VODKA proof is required unless a VODKA user reports failure. Game Setup now exposes the donor fallback
        option; Debug build passes (0 warnings, 0 errors). The earlier Larp fallback failure remains documented.
        Reopened by the continuation objective: route-1 evidence rechecked against the installed package. The query
        center (-1020, -812, 2.2) is 3.6 m from its placed entity (-1020.61, -815.57, 2.259), inside its 12 m
        radius. The entity archetype `0xB06D05F4` matches the generated carrier `.ztyp` item; destination sector
        Correction: `0xEA349D02` resolves to `tw10_04c_missing_tourists_police_tape_lod`, so its presence in the
        destination `_0x75D16ADF` list proves only the donor LOD map reference, not registration of
        `am_utilities.ztyp`. The coordinates are correct, and the archetype hash matches the generated carrier
        `.ztyp` item, but the type-file registration path remains unresolved; runtime reports `model.info` false and
        the nearby query omits the entity. No successful fallback proof yet.
  - Test-kit note: when start-up is slow the account picker shows after the pad's last A press and the run stalls
    there (g18, g18c). `g18d-in.txt` in the evidence folder presses A until 130 s.
- [x] **Map Editor edits in game**: move, turn, resize, copy and remove stock objects. The game reads the edited
  map files, but no frame has shown the result. Test: move an object near (-1023, -837) by 8 m, remove another,
  copy a third. Look at the frames, facing them.
  Implementation note: drive the existing `MapPage.TestAsync` commands and `MapEdits` undo/redo, preserving the
  entity-versus-instance distinction and `GameMatrix`/`ViewMatrix` conversion. Validate the generated `.zmap` and
  any required `.ztyp` together; do not use shared cached `WorldScene` data as proof that the game changed.
  Audit: Unticked. The editor commands and save path are wired, but there is no hidden game frame showing the edited
  stock objects after restart.
  Audit (2026-12-17): Verified in game (Larp, hidden desktop, test-only mods folder, `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g1-g2-map-car-clothes-menu`). The test
  spot was moved to the game's stable spawn view, the Food & Pharmacy building west of (-1003, -807), so frames face
  the edits. The edits were made through `MapPage.TestAsync`: move `prop_am_utilitypole_02a` (entity) from y -805.3 to
  -797.3; remove a `veg_tree_palm_royal_sml_01` (instance) at (-1030.7, -820.2); copy a
  `veg_tree_crepemyrtle_med_01` (instance) to (-1024, -800). The Map Editor showed them after a reload. Compared with
  the stock run g0, the game shows: the pole gone from in front of the pink wall, two palms where there were three,
  and the copied tree beside the stop sign. Unchanged after a restart (g2). Not covered: turn and resize (not in this
  test), and the distant (LOD) versions (no clear far view).
- [x] **Converted clothes bounds** (`geometry_edit.rs` `grow_bounds`, 1 m frame shift): before the fix, converted
  jerseys made the world render dark with huge planes. Test: install an outfit with a converted garment (from
  FH6 or a .glb), and compare frames with the stock outfit. The world must look normal.
  Implementation note: keep the fix in `geometry_edit.rs`'s drawable-local coordinate system and reuse the existing
  `OutfitsPage` -> `Outfits`/garment build path. Check the box, sphere, LODs, and the one-metre frame shift together;
  do not change stock `.zkit`/preset data or let a cached preview hide a bad installed resource.
  Audit: Unticked. The existing bounds fix is in the backend path, but no new converted-garment game run was made.
  Audit (2026-12-17): **Fails in game** (`IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g1-g2-map-car-clothes-menu`). Setup: Jason's outfit 1 (`3ba7edf3`) with a jersey from a
  .glb (no skeleton, fitted by size) in place of `tshirtcrewneck_mr1_003_regular_cc_ht_short_full`. The Outfit Editor
  shows it fitted. In game, from the moment `player.outfit("3ba7edf3")` runs, huge spiky planes surround the player
  and the camera sits inside them, so the view goes dark. With the stock outfit `4dce9e62` it is normal again, and the
  planes come back when the converted outfit goes on again. So `grow_bounds` was not the cause. Ruled out:
  - mesh size: g2 built every level at stock-like triangle counts (an experiment, reverted) and gave the same planes;
  - offline geometry: `vicerpf convert --from` of the built files gives the same scale as stock (about ±0.48 m
    against ±0.36 m), and in the bind pose each vertex lies about as far from its strongest bone as in stock.
  Lead: the in-game skinning, i.e. what the vertex bone numbers refer to. vicerpf's glTF of the built `+hi` has a
  skin of 133 joints where the stock file's has 154. Check `garment.rs` `fill`/`numbered` against each model's
  matrix list (and stream 33) before changing bounds again.
  Audit (2026-12-17, later): **Fixed and verified in game** (runs g5 to g12, `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g3-g12-own-model-donor-and-clothes-fix`).
  Root cause: a geometry with more vertices than the stock one had. The game makes room for each geometry's stock
  vertex count; `fill` put the whole garment (up to 40 000 triangles on `+hi`) into one geometry of a level, so the
  extra vertices were drawn as world-sized planes. (g2 above didn't rule size out: its stock-like counts were the
  *level's*, all put into one of its four geometries.) Two more fixes found on the way, in `garment.rs` `formed`:
  stream 33 is now kept from the nearest stock vertex (it was written with a 0 where stock always has a non-zero
  half float), and 4-byte bone numbers keep only their low 12 bits (the bone); the upper bits tie some stock
  vertices to something of the old garment and pull copied vertices away. Runs: g5 (stream 33 only) planes; g7, g9,
  g10 (capped at the level's count) spikes on the 4-geometry `tshirtcrewneck_mr1_003`; g8 (level cap, one-geometry
  `_012`) clean; **g12 (capped at the chosen geometry's own stock counts, own weights) clean** on `_003`: the jersey
  is on the body, the world looks normal, and switching to the stock outfit and back is normal. Backend tests pass.
  Not yet good: the garment is low in detail (608 vertices on `_003`'s top level) and looks rough; see "Converted
  clothes: more detail" below.
- [x] **VODKA**: check with a VODKA user that the `mods` folder beside `vodka.exe` is the folder VODKA loads DLL mods
  from, and that `vodka.exe` is the name to detect. Test: their loader log (`vicerpf_mods.log` in that folder)
  shows rebuilt archives opened.
  Implementation note: reuse `GameDetection`, `AppSettings`, and `Vicerpf` host detection; make the executable and
  path checks case-insensitive and keep the existing Darner/VIctory/Larp paths unchanged. Confirm the log belongs to
  the selected host before installing anything, and never copy a loader or rebuild into the live game while probing.
  Audit: Code fixed from the VODKA documentation: Setup now asks for the folder containing `vodka.exe`, VODKA installs
  and rebuilt archives target its adjacent `mods\rpf`, and an unset/invalid VODKA folder refuses installation instead
  of silently using `%LOCALAPPDATA%\VODKA\mods`. Still pending a user's loader log and in-game confirmation.
  Scope update (2026-12-17): build and test everything possible on Larp; only the real VODKA loader-path check may
  remain blocked if no VODKA installation is available.
  Audit (2026-12-17, user instruction): Treat this check as done until a VODKA user tests it and reports that the
  adjacent `mods` folder does not work. Reopen only on such a report.
- [x] **Menu button actions in game** (Menu Editor, 0.5.0): open a screen, a page, a website, run Lua, start a
  program. Test: a game run with a menu mod, pressing through the script if the API allows, else ask the user.
  Never let a test open a website in the user's browser.
  Implementation note: reuse `MenuEditorPage.TestAsync`, `MenuButtons`, `MenuDocument`, and the existing
  `<mods>/vcs/<mod>/actions.txt` writer, with the `menu` case in `PartsPage.Test.cs`. Use a game-side script or a
  harmless local target for actions; never invoke a real URL or arbitrary program from an automated test. Preserve
  the shared `EditMod`/save state so action edits cannot be lost when navigating to `ScriptsPage`.
  Audit: Unticked. The page, action writer and DEBUG route are present, but no hidden game run exercised the five action
  kinds; browser/program actions remain unverified.
  Audit (2026-12-17): Verified in game for Lua and program actions (run g1, `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g1-g2-map-car-clothes-menu`). The Menu Editor set the
  pause menu's Map button to Lua `menu_lua.lua` and its Game button to run `C:\Windows\System32\hostname.exe` (a
  harmless local program), both closing the menu. The Larp pad script pressed MENU, A, then MENU, DOWN, A. Frames: the
  pause menu opens with Map selected, closes, and the script's notification and "VCS MENU TEST" message show. Loader
  log: `button VCS_..._MAP: lua menu_lua.lua`, `script menu_lua.lua: ... ran`, `button VCS_..._GAME: run ...`,
  `opened C:\Windows\System32\hostname.exe: ok`. Not pressed in game: web address (never opened by tests; the
  loader only opens http(s) addresses), and screen/page (written as the game's own `FlowOp` links).

- [x] **Save Editor: a picked VODKA saves folder is overridden by a Darner folder that doesn't exist**
  (reported by BettaSiberian in the GTA VI Modding Fluxer VCS thread, 2026-12-16): picking the VODKA
  saves folder works until step 4, where the editor switches to a Darner folder that doesn't exist and
  reports it didn't find any saves. Related to the multi-port save editing item below, but the folder
  override is a bug in the current flow. Test: pick a real VODKA saves folder, reach the save list, and
  open a save.
  Implementation note: trace the folder choice from the picker through `GameDetection`/`AppSettings`
  into the save scan; the selected port's folder must win over any default Darner path, and a missing
  folder should be an error the user can act on, not a silent swap. Keep the Darner flow unchanged and
  back up any save before a write.
  Audit: Unticked pending the requested VODKA save round-trip. The app fix now retains a picked PC folder, backs it up,
  exports back to that folder, and reopens the exported version; the Debug build passed, but no real VODKA folder was
  available for the final check.
  Scope update (2026-12-17): test the shared picked-folder flow on Larp and finish any buildable host-adapter work;
  only a VODKA save round-trip may remain blocked if no VODKA installation is available.
  Audit (2026-12-17, hidden Larp test): passed `SaveEditorPage` -> picked-folder flow on a copy of a Larp-generated
  `SARC0015` save: opened v412 from the picked folder, made a reversible test edit, created the folder backup,
  wrote v413 back beside v412, and reopened v413 from that picked folder. The route reported the exact selected
  folder and the hidden app log ended with `END`. The selected-root implementation is shared across PC hosts;
  the only unproven remainder is the real VODKA save-folder adapter because no VODKA install/save exists here.
  Scope update (2026-12-17): accepted as-is per the user; do not require a real VODKA folder test unless a VODKA user
  reports that the picked-folder flow fails.
- [x] **Car Converter: an installed conversion doesn't replace the car in game** (reported by
  BettaSiberian and svel, both on VODKA, Fluxer VCS thread, 2026-12-16): the converter says the car is
  installed, but spawning it in game shows the stock model. Test: convert a car, install it, spawn it in
  game on VODKA and compare frames with the converted model.
  Implementation note: follow the installed package from `CarConverterPage` through
  `ModInstaller`/`Vicerpf.ModInstallAsync` to the loader's mod folder for the selected host; check the
  VODKA loader path and its log (`vicerpf_mods.log`) before changing conversion output, since the same
  conversion works on other ports. Do not change donor matching or the converter report while diagnosing
  the install side.
  Audit: Unticked pending a VODKA spawn test. Root cause found: the app targeted `%LOCALAPPDATA%\VODKA\mods`, while
  VODKA loads beside `vodka.exe`. The app now targets the configured runner's adjacent `mods\rpf`, refuses an invalid
  VODKA folder, logs the selected host/path, retains the deployed-archive checks, and still needs the real loader log
  and in-game replacement proof. The install UI now shows elapsed time and vicerpf's affected archive stages while that
  path is being checked.
  Scope update (2026-12-17): test the conversion install path on Larp; only the VODKA-specific loader log and spawn
  check may remain blocked if no VODKA installation is available.
  Audit (2026-12-17, hidden Larp game run g1): passed the install-and-spawn path. The test-only mods folder held
  `NIS-SkylineGTR-97-on-bogan`; the game script spawned `bogan`, and frames
  `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g1-g2-map-car-clothes-menu/g1-converted-skyline-on-bogan.png`
  and `-crop.png` show the converted Skyline intact in game. The adjacent VODKA path fix is built, but its loader
  log and spawn are the only unproven host-specific remainder because this machine has no VODKA install.
  Scope update (2026-12-17): accepted as-is per the user; do not require VODKA loader or spawn proof unless a VODKA
  user reports that the replacement fails.
- [x] **Car Converter: saving a conversion fails with a "can't find the file" error** (reported by
  wrld, Fluxer VCS thread, 2026-12-16): every save attempt errors out. Test: convert a car and save it;
  the save completes and the file exists where the flow says it went.
  Implementation note: reproduce with a clean project and log the exact path the save writes to; check
  for a missing work folder, a stale cached project path, and path separators coming from the imported
  model's filename. Surface the failing path in the error instead of a bare "can't find the file".
  Audit: Unticked pending a full converted-car save run. The reported `wrldbox` failure was later unblocked on the user's
  PC, so it is treated as an environmental denial rather than a missing-file code bug. `PartsPage.SaveAsync` still validates
  the mod name and preflights
  every non-stock external source, creates both the build folder and the missing `Documents\\Vice City Studio\\Mods\\wrldbox`
  destination, reports the source/build/mod path on failure, and now names antivirus/Controlled Folder Access when Windows
  denies the write; the Debug build passed, but the conversion fixture was
  not run through the UI.
  Follow-up (2026-12-16): the missing UI run was made on the hidden desktop with a scratch Documents folder: Forza's
  NIS_12_SkylineGTR_90 (read only) converted onto bogan (24 parts), then **Save mod** as `wrldbox` into a projects
  folder where `wrldbox` did not exist. The save completed with no error, the Part Editor reports it saved as
  `wrldbox`, and the folder holds 176 files: `bogan_hi.zft` (17.7 MB), `bogan_mid.zft`, `bogan.zft`, the 24 kept
  sources in `vcs-sources/`, `vcs-parts.json` and `vicerpf-mod.json`. Ticked on that; wrld's own failure was the
  environmental denial above. Not installed or run in game here.
- [x] **Map Editor: the help icon closes the Map Editor** (suggested by rdtg, Fluxer VCS thread,
  2026-12-16): after reading the help, the editor is closed and the whole map has to load again. Help
  should open over the editor, or the editor should keep its loaded state, so reading help costs
  nothing. Test: open a map, open and close the help, and the same loaded area is still there.
  Implementation note: check how `MapPage` is hosted in `ShellPage` - if help navigates away, the
  cached page loses its `WorldScene`; either present help as an overlay on `MapPage` or preserve and
  restore the loaded scene state on return. Do not make the map reload from the archives as the fix.
  Audit: Unticked pending a loaded-map check. `PageTitle` now lets Map Editor mark its Docs navigation as a state-
  preserving detour; `MapPage.OnNavigatedFrom` closes only for other pages and has a DEBUG `map|help` route, and the
  Debug build passed. No loaded-area frame was available to prove the scene survived.
  Follow-up (2026-12-16): loaded-area check made on the hidden desktop: `map|open` (1,710,057 objects), `map|place`
  -1026,-830, `map|settle` (91 s, 4,749 drawn), then `map|help`: Docs opened, back returned to the same `WorldScene`
  object and camera position (4,759 drawn), and the picture after help shows the same downtown area with no reload.
- [x] **Car Converter: doors and trunk don't open when the source model is one joined mesh** (reported by
  wrld, Fluxer VCS thread + DM, 2026-12-16): his first conversion was an OBJ export from Blender with the
  car as one joined model, so the doors and trunk could not open in game. Re-exporting as GLB with the car
  broken down into separate parts fixed it ("car came out perfect"). This is a documentation gap, not a
  converter bug: the converter help/docs must state clearly - export GLB (not OBJ), and break the car down
  into separate parts (doors, trunk, etc.) or they will not work in game. Test: following only the in-app
  help, a user converting a joined-mesh car is steered to GLB + separate parts before hitting the problem.
  Implementation note: check the converter's help text and any import warnings in `CarConverterPage`; also
  sanity-check that the converter preserves separate door/trunk fragments from a GLB source (if it drops
  pivots/fragments, THAT is a code fix in the conversion path). Otherwise docs only; do not change
  conversion output for GLB sources.
  Audit (2026-12-16): Docs/UI fix; conversion output unchanged. Checked the code path first: `car_convert.rs`
  `opens_with` hangs a primitive on the donor's door/bonnet/boot only by its object name and side, and `split` writes
  one glTF per opening piece, so separate GLB objects are kept and a joined mesh cannot open. New backend test
  `only_separate_parts_open` pins that (separate door/hood/trunk objects map to `door_*`/`bonnet`/`boot`; a joined
  car or one object holding both doors maps to none). The three saved conversions on the dev PC keep their doors,
  bonnet and boot on those bones (the 4-door Skyline has all four doors). `docs/07-cars.md` "Preparing the model" now
  says: .glb, broken down into parts, no joined mesh or .obj, and what goes wrong otherwise. The Car Converter's step 1
  says the same and warns (hidden Debug run, `workshop|warning`): `.obj`, a one-part model, and a model with no
  door/bonnet/boot each get a warning; a model with separate parts gets none. Not run in game.
- [x] **Converted car's surface looks wrong in game** (reported by wrld, Fluxer VCS thread, 2026-12-16):
  mottled, dirt-like patches across the paint. Traced to the same joined-mesh OBJ workflow as the doors/trunk
  item above - the GLB re-export with separate parts came out perfect, so this is documentation, not a UV or
  texture code bug. Test: the converter docs tie surface quality to the GLB + broken-down-parts workflow;
  reopen as a code bug only if a GLB-source conversion shows the same patches.
  Implementation note: same doc change as the doors/trunk entry; do not dig into UV/texture code unless a
  GLB source reproduces it.
  Audit (2026-12-16): Docs/UI fix with the doors/trunk entry: `docs/07-cars.md` names the patchy, dirt-like paint as
  the second result of a joined-mesh/.obj source, and the converter's step-1 hint and warnings say it too. No UV or
  texture code was changed. Reopen as a code bug only if a GLB source with separate parts shows the patches.
- [x] **UV Editor: converted cars can't be opened** (reported by wrld, Fluxer DM, 2026-12-16): Open in the
  UV Editor lists only the stock in-game cars; a converted car never appears, and the Texture option does
  not apply to the converted model either. Test: convert a car, open the UV Editor, and the converted car
  is selectable with its texture editable.
  Implementation note: check how the UV Editor's Open picker is populated (`UvEditorPage` and its vehicle
  list source); if it is scoped to base-game vehicles only, extend it to converted projects/output without
  breaking the stock list. Keep the stock-car flow unchanged.
  Audit (2026-12-16): Fixed. Root cause, two parts: the Open picker lists only game entries, and even with the donor's
  entry picked while the conversion's mod was open, `UvModel.OpenAsync` only accepted a mod file that is the stock
  model with other UVs (it threw "This mod changes the shape of this model too"): on the converted Skyline only 3 of 29
  primitives matched the stock glTF. Fix: vicerpf `convert <entry> --from <file>` (VCS-CHANGES.md) makes the glTF of
  the mod's own model, with the archive for textures and names; `UvModel` then edits the mod's own model, keeping a
  base copy in `work/uv/own/<mod>` that stands for the game's (Reset goes back to the conversion; a mod file that is
  more than the base with other UVs, e.g. re-saved in the Part Editor, becomes the new base), checks the mod files'
  revisions before writing, and on a save without changes writes the base back instead of deleting the mod's model.
  The UV Editor has **Open converted car** (saved conversions, newest first), which switches the edited mod to that
  conversion. Stock flow unchanged. Checked: backend round trip on the converted Skyline (53,412 UVs written and read
  back, VCSVIRT tag kept); hidden Debug runs on a scratch copy: opens own=True with 29 pieces (5.6 s, 2.5 s with the
  kept base), Flatten lays the paint out (its UVs are all at one point by design: `parts.rs` keeps converted finishes
  plain), save rewrites all three distances, reload shows the edit, Reset + save returns all three files
  byte-identical, a no-change save leaves them identical, and `my-mod` still opens the stock bogan. Texture preview then
  works on the laid-out piece. Docs: `09-uv-editor.md` "Converted cars", `07-cars.md` "Its UVs". Known limit: saving
  the car again in the Part Editor rebuilds it and drops UV changes (said in the app and docs). Not run in game.
  Follow-up (2026-12-17), game check: the converted Skyline (on bogan), with the UV Editor's Flatten saved over its
  model, installed into a test-only mods folder, spawned with `vehicle.spawn("bogan")` on Larp: drawn whole and in
  shape (`IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g1-g2-map-car-clothes-menu`/g1-converted-skyline-on-bogan.png).
- [x] **Car Converter: reopening a saved project is undiscoverable** (reported by wrld, Fluxer DM,
  2026-12-16): the route exists (he found it after asking) but nothing points to it. Make it obvious - a
  recent projects list or a clearly labelled entry point - and document it in the converter help. Test: a
  first-time user can reopen a saved converter project without asking anyone.
  Implementation note: reuse the existing project-open path in `CarConverterPage`; surface it rather than
  building a second one, and keep the one-shot `PendingDonor`/`PendingModel` behavior intact.
  Audit (2026-12-16): Fixed. The only route was "Open saved parts mod…" in the Part Editor's overflow (…) menu. Now:
  the Car Converter has a "Go on with a car you converted before" card (the newest 5 saved conversions, **Open in the
  Part Editor**, **All saved mods…**); the Part Editor shows **Open saved** in its command bar and on its empty view;
  both list saved mods newest first with what each is (`SavedPartsMods`, `SavedPartsModDialog`). All go through the
  existing `PartsPage.OpenProjectAsync` via a separate one-shot `PartsPage.OpenSaved` (PendingDonor/PendingModel
  untouched). Also fixed a bug on that path: `NameBox` raises TextChanged after `OpenProjectAsync` set `_savedAs`, so a
  just-reopened, untouched mod counted as unsaved (leaving asked to discard; Install rebuilt it). Checked in hidden
  Debug runs: the card lists both scratch conversions; opening the Skyline from it loads bogan with its 22 converted
  parts, now "saved as NIS-SkylineGTR-97-on-bogan". Documented in `07-cars.md` "Going on with a saved car" and
  `06-parts.md`.

- [ ] **Verify the VODKA closures on a real VODKA install** (added by the user 2026-12-17): the user now has
  VODKA — AmericasLauncher built it from source (commit 8c65543); the built `vodka.exe` is at
  `%LOCALAPPDATA%\AmericasLauncher\sources\custom\target\release\vodka.exe`. The four items closed as-is this
  morning for lack of a VODKA install get real proofs now. Point Game Setup at the folder containing the
  `vodka.exe` the launcher uses, then check each one; a pass gets an audit note with the evidence, a failure
  REOPENS that item and it goes back on the build list.
  Constraint (owner, 2026-12-17): do NOT launch the VODKA port or the game under it. Verify from the install
  itself — host detection, path resolution, install targets, save-folder handling. Any sub-check that
  genuinely needs a live VODKA run gets marked as waiting on the owner's own run; that is not a failure and
  does not reopen the item.
  - [ ] Loader folder check: VODKA loads DLL mods from the `mods` folder beside `vodka.exe`; the loader log
        (`vicerpf_mods.log` in that folder) shows rebuilt archives opened.
  - [ ] Save Editor: a picked VODKA saves folder is respected end to end — open, backup, write, reopen a save
        in that folder (the Larp picked-folder round-trip passed 2026-12-17; do the same on VODKA).
  - [ ] Car Converter: an installed conversion replaces the car in game on VODKA (install + spawn check).
  - [ ] Save editing for multiple game ports: the VODKA leg — a VODKA save round-trips through the editor.
  Audit (Claude, 2026-12-17, static only; VODKA and the game were not started). No defect found; nothing reopened.
  Which exe: AmericasLauncher (`Documents\GTA6 MODS\AmericasLauncher-v2.6.7-win-x64`) runs custom runners from
  `{sourceDir}\target\release` (string in its exe); its `config.json` has runner `custom` ("Vodka") selected,
  installed version `8c65543`, the HEAD of `sources\custom` (origin DeusMaveriX/vodka-GTA6-PORT-, v0.5.5). The only
  real `vodka.exe` on disk is `...\sources\custom\target\release\vodka.exe` (two others are old test fakes in Temp).
  VODKA's own source (`apps/larp/src/mods.rs`): every top-level `.dll`/`.asi` in `mods` beside the exe is loaded,
  plus `LARP_MODS_DIR` when set; saves (`crates/larp-hle`, `larp-core/src/config.rs`) are under
  `%LOCALAPPDATA%\larp\data\7952987A\saves\0009000000000001\<config>\<name>~<FNV-1a 64>\v<N>` (or `LARP_DATA_DIR`).
  1. Loader folder: **static pass; live log waiting on the owner's run.** With Host VODKA and the folder above (a
     test settings copy, not the user's), the app installed the converted Supra (`TOY-SupraRZ-98-on-growler`) to
     `target\release\mods`: `vicerpf_mods.dll` (same bytes as the build), `rpf\levels.rpf`, `vicerpf\mods.json`,
     `vicerpf\packages\...`. The loader finds `rpf\` beside its own DLL (`vicerpf_mods.cpp` 620-628), so the host
     doesn't matter. Uninstall removed the archive and state; the test's `mods` folder was then removed, leaving the
     release folder as it was. Note for the owner: the rebuilt `levels.rpf` is a full 76 GB copy on C: (free was 73
     GB with it there), and AmericasLauncher knows `LARP_MODS_DIR` (beside its CNF/LarpCity entries): if it sets it
     for VODKA to another folder with its own `vicerpf_mods.dll`, two loaders would load.
  2. Save Editor picked folder: **static pass; live round-trip waiting on the owner's run** (no VODKA save exists
     yet). VODKA's save tree is Larp's to the byte: same user folder, same container naming (FNV-1a of `SARC0015` =
     `f3ad35e1a05a7da0`, the folder on the Larp host), same `v<N>\manifest` versions, where the Larp picked-folder
     round-trip passed. `SaveEditorPage.Containers` finds `SARC####~hash` up to 4 levels below the picked folder, so
     picking `...\saves` or anything below works.
  3. Car Converter: **install targeting pass** (as in 1: the conversion went beside `vodka.exe`); **spawn check
     waiting on the owner's run.**
  4. Multi-port VODKA leg: **static pass, live part waiting on the owner's run** (as 2: the PC-port path handles the
     VODKA layout as Larp's).
  Changed while checking: a folder picked in Game Setup now wins over a `VODKA_HOME` variable (VODKA reads none), and
  with none picked the app uses the one vodka.exe AmericasLauncher built (`AppSettings.LauncherVodka`, shown as
  Game Setup's placeholder). Debug build clean.

## Add (asked for, not built)

- [x] **Sound Editor** (car sounds): built and hidden (`SoundsPage`, sounds.rs, `docs/later/06-sounds.md`).
  Closed (2026-12-17, user ruling): shipped as a menu-visible beta; marked done until tester feedback — reopens only if a tester reports a replaced sound not playing in game.
  The user deferred it to a later update. To ship it, show the page, move the doc into `docs/`, and test that a
  replaced engine recording plays in game. Keep the game's sound near zero in tests; check the bank offline.
  Implementation note: expose the existing `SoundsPage` through `ShellPage` using the same navigation item and
  spacing pattern as `WheelEditorPage`; reuse `SoundEdits`, `Sounds.BuildAsync`, `Mod.Save`, and its `sounds.json`
  bookkeeping. Move only the documentation, keep bank creation offline, and test generated audio in a test mod with
  the game muted/near zero; do not let page caching or another page's `Mod.Save` callback overwrite sound edits.
  Audit: Skipped per request. The Sound Editor remains deferred; no page or bank changes were made.
  Audit (2026-12-17): **Shipped as a beta.** The page already does everything its doc describes, so the build-out was
  to show it: the menu has **Sound Editor (beta)** under Vehicle Tools (`ShellPage`, tag `Sounds`), the doc moved to
  `docs/07-sounds.md` with a "Beta: expect bugs" note, and `CHANGELOG.md` (Unreleased) and the README list it as a
  beta. Debug build passes. Not tested here, by the user's decision: the user tests sound editing themselves, and
  the release notes must call it a beta build and say to expect bugs. In-game checks are left to the user and
  Scope update (2026-12-17): include the offline bank check and a muted hidden Larp run in the combined test pass.
  Keep this unticked until that test shows a replaced sound playing in game.
  Audit (2026-12-17): offline bank check passed on the installed game data: `sound-index` read the three vehicle
  banks plus resident banks and decoded 260 cars and 2,165 replaceable recordings across 146 banks. Hidden Debug
  app check opened the Sound Editor, selected `bogan`/engine, decoded its 7.27 s engine clip and reported muted
  playback (`Playing 0.67 of 7.27, True`). The muted Larp install/playback proof remains for the combined game pass.
- [x] **Converted clothes: more detail** (found 2026-12-17 while fixing the planes): a converted garment now goes
  into the largest geometry of each level at no more than that geometry's stock vertices and triangles (the game
  makes room for no more; see "Converted clothes bounds" above). On a garment whose level is split in several
  geometries (`tshirtcrewneck_mr1_003`: 608 + 503 + 384 + 177 vertices) that leaves it rough. Next: split the
  garment over all the level's geometries whose shader tells materials by the vertex and that have bones, each up to
  its own stock count, and prefer garments to replace whose top level is large. Test: g12's setup, frames at the
  player, against g12.
  Audit (2026-12-17): **Better, still partial.** `garment.rs` `spread` now makes the garment lighter as a whole (to
  the level's usable geometries' summed counts) and cuts it into bands from the bottom up, one per geometry, each
  within that geometry's own stock triangles and vertices (unit test `a_garment_is_spread_within_each_geometrys_room`).
  Game run g13 (`IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g3-g12-own-model-donor-and-clothes-fix`): on
  `tshirtcrewneck_mr1_003` the jersey covers more of the torso than in g12 and the world stays normal, but a few small
  spikes stick out at one shoulder, and the look is still rough. Open: those spikes (likely vertices whose weights
  reach bones of another limb, or a band edge), and preferring garments with a large top level.
  Implementation audit (2026-12-17): weight matching now excludes samples from a different non-torso limb when
  compatible torso/same-limb samples exist, with the old unrestricted search as a fallback if none exist. This
  addresses the shoulder-spike hypothesis without changing geometry caps or the spread layout. Backend tests pass:
  35 passed, 0 failed, 2 ignored (including `garment_weights_do_not_cross_between_limbs`); Debug build and vicerpf
  suites also pass. Retest the g13 outfit in the combined Larp pass before ticking this item.
  Audit (Claude, 2026-12-17, runs g19/g20, `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g19-g20-clothes-room`):
  **Both listed steps built; better in game; still rough.** `garment-places` now gives each garment's top-level room
  (triangles of the geometries that can take one) and the Outfit Editor prefers the most room after length, kind
  and cut (`OutfitsPage.Best`, `Outfits.Room`). g19 found a hole in the check: `tshirtcrewneck_mr1_029_disheveled`
  (most room) passed by its shader but its vertices give no material (255 in colour 24's second byte), and the
  jersey was drawn black there. A geometry now counts only if every vertex gives its material (`Open::numbered`, in
  the list and in `fill`): 1322 usable mr1 garments became 1047. g20 (the same g12 setup; picks
  `tshirtscrubs_mr1_000_regular`, 2958 triangles against 2012 for g13's 003): the jersey in both its colours, with
  sleeves, covering more than g13, world normal, also after stock and back. Left: it is open at the front and spiky
  at the sleeves. Backend tests 35 passed; Debug build clean. Next if reopened: the bands of `spread` (gaps at band
  edges) and the fit to the replaced garment's box.
- [x] **Own models: collision.** They have none now, so you walk through them. That needs a bounds/collision
  resource (`.zbn` is the likely type, 88,719 in levels.rpf) built for the model. Test: the player stands on it.
  Implementation note: extend the `map-own`/`OwnModels` build as a paired visual `.zdr` + collision resource, using
  `WorldScene`'s existing collision layer only to inspect the result. Keep collision geometry and visual `.json`
  bounds separate, preserve the map's resource references/IDs, and prove the player stands on it after a restart;
  do not make the viewer's collision mesh imply that the game can load the new `.zbn`.
  Audit (2026-12-17, scope expansion): the add-on own-model path is now registered and drawn at the tested spawn view
  (g17-g18d, see the first item), so collision is no longer blocked on model visibility. The `.zbn` collision writer
  and paired-resource install path are still unimplemented; no player-standing or restart proof exists.
  Audit (Claude, 2026-12-17, run g21, `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g21-own-model-collision`):
  **Done, as a box.** No `.zbn` is needed: a prop's drawable holds its own collision (header +0xC8 → a composite
  bound, as GTA V's `gtaDrawable` bound), and the carrier `prefab_am_concrete_base_01` has one there, a single box
  child (type 3) the size of the block. `map.rs` `fit_collision` sizes that box around the .glb's box in every place
  the size is kept (box and composite headers with radius, inertia (y²+z²)/3 … and volume, the child's transform,
  the box's bounds, the composite's tree of bounds); `map-own` reports `"collision": "a box about the model"` and
  falls back to the carrier's own with the reason. g21 (fresh game start, test-map installed, vcs_tower 6 × 6 × 10.6 m
  placed at 50 % at (-1020, -812, 2.2)): dropped from 16 m, the player comes to rest at z 8.53 (feet ~7.5 = 2.2 +
  5.3, the scaled tower's top) in drops 2, 3 and a 60-second stay, standing on the tower top in the frames; the box
  follows the entity's scale. Drop 1 (10 s after arriving) fell to the ground: the tower's physics wasn't in yet.
  Limits: one box per model (no concave shapes); the ground material is the carrier's concrete. Backend tests and
  Debug build pass.
- [x] **Own models: materials** other than the concrete of the stock block (textures from the .glb). Test: a
  textured cube looks right in game.
  Implementation note: add material/texture emission in `backend/src/map.rs` and the `map-own` writer, reusing the
  glTF texture handling in `geometry_edit.rs`/`garment_source.rs` and the archive texture patterns used by
  `TextureFileView`. Keep the carrier's resource layout, mip/format requirements, and the `.ztyp` references valid;
  do not replace the existing concrete fallback until a textured cube renders at near and far LODs in game.
  Audit (2026-12-17, scope expansion): the add-on own-model path is now registered and drawn at the tested spawn view
  (g17-g18d, see the first item), so material work can proceed. Texture/material emission and the material writer are
  still unimplemented; no textured model or far-LOD proof exists.
  Audit (2026-12-17, runs g22-g26): **done, near proven; far levels by structure.** `map-own --texture/--size/--picture`
  puts the .glb's first material (picture, or plain colour) in place of a store texture that only unplaced props use
  (`map-textures`; the app keeps the choice in `own-textures.json`, `OwnModels.FreeLookAsync`). It also points the
  shader's diffuse at that texture and tags the entry `VCSDEP` with it. g22 drew the cube black: the game streams only
  the textures an entry lists (column 0x97C27D, indexes into chunk 4). vicerpf now adds a `VCSDEP` hash to chunk 4,
  renumbers every list, and gives the entry its own list (core test, plus a TOC check: all 474 stock lists unchanged
  by hash). g24 shows the 8 m test cube lit, with its picture's four colours and grid on every face seen. g26 shows it
  textured in every frame. The 60 m and 140 m teleports framed it from close behind the car, so far levels of detail
  have no frame of their own yet. All levels share the one shader group that is rewritten. Recheck far in the
  combined pass. The concrete fallback stays for models with no material. Donor-route models get the tag too (untested in game).
  Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g22-g26-own-model-texture`.
- [ ] Map Editor: navigation mesh and collision layers are shown read-only. Editing them is not built.
  Implementation note: keep `MapPage`'s layer toggles and `WorldScene` render/decode path read-only while adding
  dedicated backend writers for the actual map resources. Reuse `map.rs`'s collision/navmesh decoders and preserve
  tile coordinates, `more_ids`, resource strides, and `.zmap` PSO structure; a malformed resource can break every
  map page, so validate offline before installing and keep the old viewer path working.
  Audit (2026-12-17): Not started in this pass. It needs writers for the tiled navmesh and collision resources (formats
  only decoded so far) and a game pathfinding/standing test; too large to finish here.
  Audit (2026-12-19): built, checked offline, UNTICKED. Blocker: game proof waits for the owner's run.
  - Collision: click a surface, **Take this surface out** / **Take out all joined to it** / **Put it back**. Navigation:
    **Block it** / **Let people walk here**. Undo, change list, save, reload. Formats: KNOWLEDGE "Navmesh tiles" and
    "Collision files". Docs: docs/09-map.md.
  - Offline: 213 collision parts, 54,362 surfaces taken out, all others unchanged and the same size. App tests (hidden
    desktop): took a wall out, blocked ground, saved, reloaded, put back; the files left the mod again. `mod check`: 0
    errors. Screenshots: `agents/map-layers/`.
  - Not built: adding or moving collision, other ground types, the swap and vehicle navmesh tiles.
  - Cheapest game proof: take one wall out and walk through it, with the next wall as control.

- [x] **Faster mod install/uninstall** (asked by the user 2026-12-15): installing and uninstalling mods in
  the Mod Manager should be quicker than it is now.
  Implementation note: optimize `ModManagerPage`/`ModInstaller` and `Vicerpf.ModInstallAsync`/`ModUninstallAsync`
  around unchanged archive reuse or an incremental plan, while retaining the current atomic "nothing changed on
  failure" behavior. Preserve installed order, conflict resolution, free-space checks, loader logs, and the
  `ModActions` sidecar state; benchmark a large `levels.rpf` mod before and after rather than only shortening UI waits.
  Audit: Unticked. The exact-package no-op check was wired and now rejects missing deployed archives. Profiling confirms a
  changed converted car must rebuild the affected archive(s) atomically with every installed mod; vicerpf now reports each
  archive/store as it builds and the Part Editor shows elapsed install time, so a long `levels.rpf` rebuild is visible.
  Audit (2026-12-17): Not changed in this pass. Next: time an install and uninstall of a `levels.rpf` mod on the test
  host, then look at reusing unchanged nested archives in `vicerpf mod install`.
  Audit (2026-12-17, g27): **done.** `vicerpf mod install/uninstall` now patch a deployed top-level archive in place
  (`modpack::build_with` → `patch_of`, core `write::patch`). Nested archives whose bytes changed are appended, ones no
  mod changes any more get the game's bytes back, entries already right are left alone, then the TOC is rewritten.
  All or nothing stays: the old start and length go to `<archive>.undo.old` first, `put_back` restores them, and
  `tidy` deletes the record once kept. A size-and-time record (`vicerpf/base`) guards it: anything changed, the TOC
  not fitting, or more than 64 MB and a fifth of the file unused means a whole rebuild. Load order, conflicts, loader
  logs and `ModActions` state are untouched (same deploy path). The app's free-space check now counts only archives
  not deployed yet. Benchmark on the test host's levels.rpf: whole build 169 s; a car mod install 6 s, its uninstall
  4 s (333 MB each instead of 76 GB); `verify` 0 problems; the game ran on the twice-patched file (g27). Evidence:
  `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-g27-patched-install`.
- [x] **Texture Editor** (asked by the user 2026-12-15): a dedicated page for editing textures, beyond what
  the File Editor does today.
  Implementation note: make the new page mirror `FileEditorPage`'s title/command bar and reuse `TextureFileView`'s
  tile grid, `Pictures`, `GameFiles`, and per-file undo/save behavior. Keep PNGs in the work/mod folder until save,
  preserve texture-store names, dimensions, mips and archive formats, and route navigation through `ShellPage`; do
  not duplicate the shared file-editor state or write stock archives directly.
  Audit: [x] Checked `ShellPage`'s `Textures` route, the page's `Mod.Save`/`EditMod.Pages` registration, and its
  `TextureFileView` save path. The hidden Debug app smoke test opened the page and produced its screenshot; build passed.
- [x] **Character Editor** (asked by the user 2026-12-15): direct editing of characters, beyond the
  Character Browser/Converter and the Outfit Editor. Reference: FurrVI's Stock Editor (screenshot in
  `agents\character-editor-reference.jpg`) â€” character picker (Lucia/Jason/any person) and category list
  (Face, Hair, Makeup, Tattoos, Clothes, Accessories, Outfits, Body) on the left, the character in a 3D
  viewport in the middle with pose/playback controls, and an item grid on the right with category chips,
  search, a "fits this character" toggle and a "Wearing" strip; Save Look / saved Looks on top.
  Implementation note: mirror `CharactersPage`'s picker/detail split, `OutfitsPage`'s wardrobe/edit/undo model, and
  `ViewportPage`/`SceneViewport` for the middle view; reuse `Backend.CharactersAsync`, `CharacterPartsAsync`,
  `CharacterGlbAsync`, and the existing garment services. Store a look as an explicit project edit before writing
  the `.zkit`/index resources, keep category selection from mutating cached character data, and add a DEBUG
  `TestAsync` plus `PartsPage.Test.cs` case without exposing test controls in Release.
  Audit: Unticked. The shell route, look-project JSON save, DEBUG route, and hidden page smoke test are wired, but the
  Audit (2026-12-17): Still partial; needs a decision. Its looks are SixNG part offsets (`character-looks.json`), not
  the outfit items the game reads. The Outfit Editor already writes `.zkit` outfits (proven in game, e.g. e1), so the
  likely route is "apply this look to outfit N": map each part's model to the kit item and state that show it (the
  Outfit Editor's closet has those) and hand the changes to the Outfit Editor's `outfits.json`. Both pages would then
  save one file, so they must share one `OutfitEdits` instance or one page's save overwrites the other's. Not
  built here.
  Scope update (2026-12-17): use the requested "apply this look to outfit N" route; the Character Editor and Outfit
  Editor must share one `OutfitEdits` state and writer so either page can save without overwriting the other.
  Audit (2026-12-17, scope expansion): implemented the apply-to-outfit action. It matches selected character model
  names to existing kit entries, stages matched slot changes in the same project-scoped `OutfitEdits` object the
  Outfit Editor uses, and reports unmatched face/body components without silently changing them. Both pages' save
  path writes the shared `outfits.json`. Hidden app test (2026-12-17): `player_story000_00` loaded with 55
  categories; applying its current look to outfit 1 mapped 6 kit slots and explicitly skipped 3 components, then
  wrote shared project `outfits.json`, `character_kits_streamed.zmt`, and the outfit `.zkit`; navigating to the
  Outfit Editor retained that shared state. The first cold-index attempt ended before its parts scan finished; the
  retry passed after the cache was built. Debug build passes. Still partial until an installed outfit is exercised
  in the combined game pass; unmatched model-to-kit components remain unchanged and reported.
  Audit (2026-12-17, run c4): **done.** In the Character Editor Jason got a motorcycle helmet, scrubs trousers and a
  tank top, and the look was applied to outfit 1 (8 slots mapped, 3 non-kit parts skipped and reported), saved and
  installed (`test-char`). In game `player.outfit("3ba7edf3")` shows him in exactly that look. A new DEBUG hook,
  `character-pick|<category>|<text or ?>`, picks a kit item in a category. Evidence:
  `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-c4-character-editor-look`.
- [x] **Export map assets** (asked by the user 2026-12-15): export assets out of the map (models/props)
  from the Map Editor/archives.
  Implementation note: add the action to `MapPage`'s selected-model flow, reusing `WorldScene.ModelAsync` and the
  archive/export code in `ArchiveBrowserPage`, `Vicerpf.ExtractAsync`, and `Backend.CopyGlbAsync`. Export the
  selected drawable plus its texture dependencies with the original name/path and LOD metadata where available;
  distinguish an instance from its model and never export the map's transient preview as if it were stock data.
  Audit: Unticked. The selected-model export and GLB/texture sidecar copy are wired, but dictionary-member export and
  complete dependency/LOD coverage are still missing.
  Audit (2026-12-17): Not changed in this pass; still partial as above.
  Audit (2026-12-17, Claude): Done. `save-model` takes a member key (`offset | member << 40`): the backend has SixNG
  export that one member of the drawable dictionary (`map::member_glb`). Every map export now goes through
  `map::place_glb`, which copies the pictures into `textures/` beside the .glb and points its links there. The old
  `copy_glb` copied none: its links pointed at `../../../textures` and broke. That also fixes Export GLB on the other
  pages that use `save-model`. The Map Editor exports at every level of detail. `.map.json` keeps the model (key,
  drawable, member, level, picture count) apart from the instance: the position in game axes, the Y-up matrix that
  places the .glb, the stock place, how far it is drawn, and the map files. An own model exports the user's file.
  Tested on the hidden desktop (ex1):
  - palm, high level: 9 PNGs, and the instance position matches its zmap record;
  - ap_fw_01_block_01_slod2, SLOD 2 member 2: the member alone, 2 PNGs;
  - dn_33_pool_water_01_lod, LOD.
  Every image link resolves. In ex2 both .glb files opened textured in the 3D Viewer. No game run: export only reads
  the game files. Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-ex1-export-map-assets`.
- [x] **Window stickers on converted cars** (asked by the user 2026-12-15): liveries should show on
  the window stickers of converted cars.
  Implementation note: fix the conversion pipeline (`CarConverterPage` -> `ModelFile`/`Vehicles.SplitAsync` ->
  `backend/src/forza.rs` and `car_convert.rs`) before changing the page. The Forza reader currently skips livery
  copies and the generic classifier separates glass/decal materials; preserve the sticker meshes, UVs, alpha and
  glass ordering as distinct groups, and test both a window sticker and an ordinary opaque livery at all LODs.
  Audit: Unticked. The Forza reader now preserves sticker/glass candidates and its focused backend tests pass, but no
  installed all-LOD game frames prove the stickers render.
  Audit (2026-12-17): Not changed in this pass. Needs a Forza car with a window sticker livery converted, installed
  on the test host and framed in game (the converted Skyline already spawns, g1).
  Audit (2026-12-17, Claude): Still partial; deferred behind the Livery Editor (item 12).
  - What the item needs: Forza cars have `LiveryMasks/glass_Front|glass_Back`, which mark where a livery's decals go
    on the windows. So "liveries on window stickers" needs a livery on the converted car first.
  - In GTA 6 a livery is an add-on model: only `caddy_*_livery(_hi/_mid).zft` in vehicles_utility.rpf, metadata in
    `_common/liverys`. bogan has none, and converted parts can't carry a picture of their own yet. That is item 12's
    writer: a texture only the donor uses, now free because the converted car replaces the donor.
  - Done here: the second UV sets the converter used to flatten (30/31) are wear masks of
    `data/ttdb/vehicles/ttdb_vehicles.ttpf`: dirt on paint, rain spots and wiper sweeps on glass. `parts.rs` (`Wear`)
    now gives every added part the donor's wear UVs from the stock triangle it covers, where before windows shared one
    point and paint had none. Unit test `a_new_part_takes_the_wear_of_the_surface_it_covers`. The rebuilt Skyline
    probe: window UV30 spans 0.27-0.87 (was 0.33-0.46). w1 game run: converted bogans draw whole.
  - Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-w1-converted-car-wear-uvs`.
  - Next: after item 12, carry the window decals and frame them.
  Audit (2026-12-18, Claude): Ticked. A Forza car's factory livery now comes along, windows included:
  - Found: Forza's livery meshes (`*Livery*.modelbin`, material `carpaint_default/livery_sticker`) were made Paint by
    `forza.rs` `look`, so the window banners were opaque body-coloured panels with no picture. Their UV0 lies on
    the car's `Textures/Livery/.../*_basecoloralpha_*` sheet: a real picture with alpha, not just a mask (the
    Codex brief's open question). See KNOWLEDGE "Forza factory liveries".
  - Done:
    - `forza.rs`: livery stickers become a "Livery" group with UV0 and the picture (one per car, the most used)
      embedded in the .glb.
    - `car_convert.rs`: reads a livery material's UVs and base colour picture and gives it the finish `livery`
      (new in FINISHES). The split groups keep UVs and picture.
    - `parts.rs`: `look: "livery"` adds go into the donor's 0x412DA645 geometry at their own UVs, lifted 4/12 mm.
      The plan's `livery` texture: the picture is resized, gets a clear spot for the shader's stock stickers, and
      is pointed at with a `VCSDEP` tag.
    - App: `Liveries.ConvertedPlanAsync` takes a free texture, kept in `vcs-sources/livery.json` and excluded for
      other liveries and own models. The Part Editor offers "The car's livery picture" as a finish.
    - Tests: `livery_stickers_are_the_livery_not_paint`, `a_livery_keeps_its_uvs_and_picture_through_a_glb`,
      `the_livery_picture_has_a_clear_spot_for_the_stock_stickers`; 46 backend tests pass.
  - App run fl1: Car Converter (BMW_98_325iFD_89 onto futo) → Part Editor → save `test-forza-livery`. part-build
    printed 1228 livery triangles in futo_hi and 1008 in futo_mid; futo.zft has no sticker shader (note).
  - Game:
    - fl3: three BMWs at about 10 m (futo_mid) show the door logos (opaque body graphic) and the windscreen and
      quarter-window stickers (window graphic), the glass around them clear.
    - fl4: one at the camera (futo_hi) shows the rear-window stickers sharp and in place.
    - Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-18-run-fl-forza-livery`.
  - Limits:
    - The far model has no livery (no sticker shader in futo.zft). The far view is not framed yet: do it in the
      combined pass.
    - A donor whose `_mid` lacks the shader (50 of 143 cars, e.g. bogan) shows it only up close.
    - One picture per car.
    - The paint colour is the donor's finish, not Forza's.
    - A door opening with its sticker: UNVERIFIED.
    - Cars converted before this keep the paint panels until converted again; the R32-workshop test mod is one.
- [x] **Combine the Wheel Editor into the Part Editor** (asked by the user 2026-12-15): fold wheel
  editing (rims, tyres, rim colours, sizes, camber and stance) into the Part Editor instead of a
  separate page.
  Implementation note: make `PartsPage` host the existing `WheelEditorPage` controls/services (`WheelMod`,
  `WheelEditorPage.Rows.cs`/`Model.cs`, `WheelCatalog`, `WheelPictures`) rather than copying their calculations.
  Preserve the wheel project file, undo stack, `Mod.Save` registration, and a compatibility route for the current
  Wheel Editor; two pages assigning shared `EditMod.Pages`/save callbacks must not overwrite one another.
  Audit: Unticked. `PartsPage` has a handoff into the existing wheel editor, but its controls are not folded into the
  page and the combined save-callback behavior is not complete.
  Audit (2026-12-17): Not changed in this pass; still partial as above.
  Audit (2026-12-17, Claude): Done. The Part Editor has a Parts | Wheels bar. Wheels hosts the existing
  `WheelEditorPage` in a frame (`FollowAsync`). It shows the vehicle open in the Part Editor without its own title and
  vehicle list; with no vehicle open, the list is back. Its controls, `WheelMod` project file, undo stack and ModBar are
  unchanged. The Part Editor hides its parts-only buttons on that tab. One Wheel Editor exists for the whole app: the
  shell's "Wheels" route, `ShellPage.Navigate(typeof(WheelEditorPage))` and the home tile all open the Part Editor's
  tab (`ShellPage.OpenWheels`), and the menu entry is gone. So its `EditMod.Register` by type is made once and nothing
  overwrites it. The Part Editor itself registers nothing.
  Tested:
  - wt1 (hidden app): the tab follows bogan, then italirsx. Switching tabs keeps the same page. A red rim colour saves
    into mod test-wheels.
  - w2 (game): the converted Skylines on bogan wear red rims (w1 before: dark).
  Docs: 06-parts, 09-wheel-editor, README.
  Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-wt1-wheels-tab`.
- [x] **Vehicle Workshop flow for the Car Converter** (inspiration noted by the user 2026-12-15):
  FurrVI's Vehicle Workshop (screenshot in `agents\vehicle-workshop-reference.png`) runs conversion as
  a stepped wizard â€” Import, Configure, Materials, Build â€” with the model in a 3D viewport (Material /
  Solid / Wireframe / Part class views) and a live stats panel. Worth taking for our Car Converter:
  automatic real-size detection on import (reads the file's units, shows wheelbase and length, finds
  the nose from part names with a "swap ends" fix), and an at-a-glance readout (triangles/vertices,
  parts/materials, dimensions, wheels found, interior triangles, wheelbase/track).
  Implementation note: extend `CarConverterPage` in place, keeping its current donor matching and handoff to
  `PartsPage`; mirror `PartsPage`/`WheelEditorPage` for the viewport and staged controls, and reuse `ModelFile`,
  `Vehicles.DonorsAsync`/`SplitAsync`, and the converter report. Keep units/orientation and "swap ends" explicit,
  show stats from the parsed model rather than guesses, and keep `PendingDonor`/`PendingModel` one-shot so cached
  navigation cannot apply a conversion to the wrong car.
  Audit: Unticked. The workshop stats/preview/swap panel and Parts handoff are wired, but the full Import/Configure/
  Materials/Build flow and 3D viewport parity are not complete; the attempted hidden workshop run did not finish.
  Audit (2026-12-17): Not changed in this pass; still partial as above.
  Audit (2026-12-17, Claude): Ticked. The left column is now the four steps, driven by the step bar and Back/Next:
  Import (model, Forza picker, saved cars), Configure (donor list + "How it fits": fit, turn, swap ends), Materials
  (backend `car-materials` lists every material with its colour, triangles, wheel flag and the finish the converter
  guessed; a drop-down per material overrides it, "None" leaves it out; `car-split --finishes` applies them, unit test
  `a_materials_finish_can_be_chosen`), Build (summary, Convert and open in the Part Editor). The preview's Material /
  Solid / Wireframe / Part classes modes and the stats readout were already there; Part classes now colours by finish.
  `PendingDonor`/`PendingModel` handoff unchanged.
  - vw1 (hidden app): the steps show the right cards; R32 (Forza) with Carbon=paint, Interior=none; Build summary
    right; convert opens the Part Editor with 24 added parts. Direct `car-split`: paint 83150 -> 84344 triangles,
    plastic 59532 -> 49722 with those overrides.
  - vw2 (hidden app): the same, saved as R32-workshop and installed (test host).
  - w3 (game): four bogans show the R32 body whole, red rims, cabins empty through the glass.
  Docs: 07-cars (the four steps). Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-vw1-vehicle-workshop`.
- [x] **Custom pictures on clothing** (since 2026-12-19 printed by the game's decorations, see owner fix 6; what
  follows on printing into triangles is history) (inspiration noted by the user 2026-12-15): FurrVI's Asset
  Workshop (screenshot in `agents\asset-workshop-reference.png`) prints your own pictures onto stock
  garments as a stepped flow â€” Garment, Pictures, Build, Install. Worth taking for the Outfit /
  Character Editor: front and back picture layers (reorder, show/hide, delete), placement with
  sliders in real-world units (size in cm, left/right, up/down, turn, strength, mirror), Logo vs
  Cover modes, a garment colour override, a flat layout view, and a live on-character preview that is
  honestly labelled a preview, not the game.
  Implementation note: extend `OutfitsPage`'s garment picker/colour grid and mirror `UvEditorPage` for the flat UV
  view; reuse `Pictures`, `garment_source.rs`, `garment.rs`, `geometry_edit.rs`, and the existing outfit edit/undo
  model. Save front/back layers and transforms in the mod project, bake them into the generated garment resource
  only on Build/Install, and label the GLB preview clearly; preserve garment slots, bounds, `.zkit` references,
  shared cached closets, and the stock-outfit reset path.
  Audit: Unticked. Picture-layer project/UI state and asset copying are wired, but the backend garment writer does not
  yet bake those layers into the generated resource.
  Audit (2026-12-17): Not changed in this pass. Converted garments now render in game (see "Converted clothes
  bounds"), which this needs first; the bake into the garment texture is next.
  Audit (2026-12-18): Unticked, PARKED by the user ("move on ... we will come back to it later if needed"). Built:
  **Print pictures on it** for a garment of the game (garment-copy -> an `InPlace` own garment that replaces its own
  model; garment.rs `build_in_place`/`repaint`/`Finder`: stock geometry kept, textures flattened, only the material
  of each triangle changes); picture layers, Logo/Cover, sliders and flat layout were already there and are baked on
  build. Game runs (evidence `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-18-run-pr3-pr7-pictures-on-clothing`):
  pr6 showed the stock graphic gone, the back stripes right and a ragged front print that matched the app's layout;
  pr7 (a twin vertex added per material) drew huge planes: the vertex cap holds. Current build: no vertex added, each
  triangle turned to start at a corner of its material (inferred from pr6: the game takes a triangle's material from
  its first corner; UNVERIFIED in a run). Offline: missed 0 of 4606, stock counts kept; installed in test-outfit.
  To accept: a game run of this build (front star readable, no planes), then CHANGELOG line. docs/11-outfits.md
  already describes the button. Prints on one's own (re-meshed) garments still have item 1's `lighten_mesh` holes.
  Audit (2026-12-19, replaces the two above): finished and shipped in 0.6.0; no longer parked. Ticked by the owner, who
  confirmed the same day that it is finished and only has to be seen working. Nothing is left to build.
  - Owner fix 6 replaced the printing into triangles that runs pr3-pr7 tested. Pictures are now printed by the game's own
    decorations (`backend/src/decor.rs`, KNOWLEDGE "Prints on clothes"); the garment's model isn't changed, so the ragged
    print of pr6 and the planes of pr7 came from code that no longer does this. Those runs prove nothing about this build.
  - Built: front and back layers, order, show/hide, delete, Logo/Cover, size and place in cm, turn, strength, mirror, flat
    view, 3D view, save, Reset. Checked offline only, see fix 6 for how.
  - Known limits (docs/11-outfits.md): a few clothes have no room for prints; two mods that both print can't be combined.
  - Blocker for the game part: game proof waits for the owner's run; 0.6.0 is with testers. Cheapest proof: a T-shirt with
    a picture on the front and another on the back, both sharp, upright and in place, and a second outfit without them.
- [ ] **Traffic nodes editor + navmesh generator** (asked by the user 2026-12-16): an editor for
  traffic nodes, and a generator for navigation meshes (ped navigation maps). Today the Map Editor
  only shows the navmesh and collision layers read-only.
  Implementation note: add the editor beside `MapPage`'s existing layer/selection UI and mirror its camera,
  gizmo, save and DEBUG-test patterns; keep traffic-node resources separate from pedestrian navmesh resources.
  Reuse `backend/src/map.rs` decoding and the `WorldScene` coordinate conversion, then add validated writers for
  the correct tiled resource formats and map references; never make a generated mesh replace the read-only source
  until an offline check and a game pathfinding run both pass.
  Audit: Unticked. No traffic-node editor or navmesh generator was added.
  Audit (2026-12-17): Not started in this pass: the traffic-node format isn't decoded yet; too large to finish here.
  Audit (2026-12-18): Unticked: the traffic half is done and game-checked; the navmesh generator is not started.
  - Traffic nodes: decoded (KNOWLEDGE "Traffic nodes"). The Map Editor's **Traffic nodes** layer
    (`Services/World/RoadNodes.cs`, MapPage TrafficCard) loads the 3×3 tiles around the view (mod's copy first),
    draws nodes and ways, picks a node, moves it by typed X/Y/Z with undo/redo and Reset, recomputes link lengths
    across tiles, and saves changed `nodesNNNN.zmt.xml` into the mod (a tile back to stock is taken out). App tests
    tr1-tr4 (tr4 screenshots in the road evidence folder). Game: rd3 (hand-made tile) and rd5 (tile saved by the app)
    each show a vehicle turning onto the pavement where 3 nodes were moved; rd4 control without the mod shows none.
    CHANGELOG line and docs/09-map.md "Traffic nodes" written. Not done: adding/removing nodes or links, lane/flag
    editing, the coarse world graph (b5ba1e807ba60bba.zmt etc.) is left as stock.
  - Navmesh generator: not started. Blocker: no lossless model or writer for `.znv` resources. SixNG's
    `navmesh::decode` keeps only vertices, polygon flags and index lists; it drops edges/adjacency, the sector tree,
    the unknown polygon words (+0x08, +0x1C), cross-tile links, and the `spatialN.rpf` `.zsp` companion is unread.
    A generator also needs a walkability builder (Recast-like) and a pedestrian-path game test with a control. Next
    cheapest step (Codex brief, UNVERIFIED): change one polygon at constant topology in place and see peds react.
  Audit (2026-12-19): navmesh half built, checked offline, UNTICKED. Blocker: game proof waits for the owner's run.
  - **People walk around my changes** in the Map Editor (off by default): what is added is cut out of the walking ground,
    what is deleted or moved away is closed again. The writer keeps everything it doesn't change, byte for byte.
  - It edits the game's navmesh; it doesn't generate one from nothing. No ground is made on top of added things, so a new
    island or platform has no walking ground. Objects without collision of their own are skipped, with a note.
  - Offline: all 24,480 tiles are the same bytes when read and written; on each, a test wall was cut out, written, read
    back and found sound, the area within 0.1 m². 360 crates cut in 9 tiles and 180 taken away again. App: an own .glb
    and a log added and a bin deleted, saved, checked with a second reader (Python): links, boxes and counts right.
  - Cheapest game proof: block a piece of busy pavement and see people avoid it, with a control run without the mod.
- [x] **Livery Editor** (asked by the user 2026-12-16): a dedicated page for creating and
  editing vehicle liveries.
  Implementation note: make the page mirror `WheelEditorPage`'s vehicle picker/3D viewport and `TextureFileView`'s
  searchable tile grid, with navigation under Vehicle Tools in `ShellPage`. Reuse vehicle part/material/UV readers,
  `FileEditorPage`/`Vicerpf` archive writing, and `Pictures`; keep livery layers, alpha, UV sets and car-specific
  slots in an explicit edit project so a livery cannot corrupt body materials or the converter's shared donor data.
  Audit: Unticked. A draft-only livery page/project and shell route exist, but no livery resource writer or installable
  output is present.
  Audit (2026-12-17): Not changed in this pass; still a draft page. It needs the vehicle livery resource found and a
  writer, then a game frame.
  Audit (2026-12-18, Claude): Ticked. Page, project, writer and game proof:
  - Writer: `backend/src/livery.rs` (`livery-guide`, `livery-compose`, `livery-build`). The livery's triangles are
    copies of the car's paint triangles, lifted 4 mm (12 mm on the middle model), in a geometry of the stickers'
    shader 0x412DA645, whose DiffuseTex points at a props-store texture nothing shows (`VCSDEP` tag). The caddy
    livery's shader 0x4D2B05E7 was tried first and shows no picture colours (lv2/lv3). See KNOWLEDGE "Liveries".
  - Page: `LiveryEditorPage` + `LiveryProject`/`Liveries`. Pictures as layers (side/top/front/back/ends, cover,
    along/up/width/turn/strength/mirror/show, order). Layout preview with off-paint parts faint, 3D view, build,
    remove, ModBar install. Free donor texture picked and kept apart from own models and other liveries. App runs
    la1-la3 (create, build, remove, rebuild, install) and lb1 (bogan, coquette).
  - Game: lv4/lv5 hand plans in colour; lv6 the app-built livery (badge both sides turned, roof stripe, back badge);
    lv9 livery on futo_mid only shows at the spawn distance; lv10 livery on futo_hi only shows only on a futo right
    at the camera. Evidence: `IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-18-run-lv-livery`.
  - Offline over all 143 cars: 88 take it on hi + mid, 50 on hi only (the page warns "seen only up close"; inferred
    from futo, not seen on those cars), 5 none (refused with the reason: bison3800, buffalo6, coquette, hermes,
    slamvan).
  - Limits, all named in docs/09-livery.md:
    - No livery on the far model.
    - The car's own labels of that shader are not drawn.
    - A livery and Part Editor changes to the same car can't share a mod (refused).
    - Paint is told from glass/lights by heuristics.
    - One 1024 donor texture per livery.
    - Converted cars are not supported.
    - A door opening with its livery: UNVERIFIED (vertices on bones past 255 are numbered to the chassis and
      bound through stream 33; no door was opened in a run).
- [x] **Additional cars without replacement** (research requested by the user 2026-12-16): determine and implement a
  pack-aware add-on vehicle workflow that gives each imported car a new identity instead of overwriting a stock
  model. Read the research note first: [Add-on cars research](ADD-ON-CARS-RESEARCH.md).
  The first milestone is a donor-backed car that mounts, spawns by a new 64-bit model key, coexists with its donor,
  and survives a restart. Do not write the executable on disk; do not assume an unreferenced added RPF resource is
  loaded until a game run proves it.
  Implementation note: follow `agents/ADD-ON-CARS-RESEARCH.md` as a separate pack-aware workflow, mirroring
  `CarConverterPage` for import/donor selection and `ModManagerPage`/`ModInstaller` for project/install status.
  Reuse `Vehicles`/`ModelFile` and the archive writer only where their stock-replacement assumptions do not leak in;
  generate a namespaced 64-bit model key, donor-backed pack/index/metadata, and a loader mount. Track pack/index
  merge state across mods, keep `VCSLIKE`/`VCSVIRT` additions untrusted until a game run, and make the acceptance
  test spawn donor and add-on together, then after restart, without touching the executable.
  Audit (2026-12-18, Claude): TICKED on the first milestone, with these proofs:
    - Route: no pack, dlclist or loader mount. Every file is added inside the stock archives (the loader already
      serves rebuilt archives), so the "pack/loader mount" of the brief was not needed. The executable is untouched.
    - vicerpf `mod addon` (src/addon.rs) writes it, as KNOWLEDGE "Add-on cars" lists. Its output equals the prototype
      that ran (ad18) byte for byte (8 binaries compared; test `the_additions_the_game_ran`, 4 addon tests; vicerpf
      128 + 35 + 1 tests pass).
    - Merge state across mods: vehiclecontent.zmt and vehicles_<class>.zmt take `.vcsadd` files, applied in load
      order at install. `mod list` reports "their edits merge"; the deployed index held both add-ons' root files (ad22).
    - New 64-bit key spawns and draws whole: vcsamb (ad16 frame 4757), gtr32 = the Forza R32 made in the app
      (ad22 frame 4582).
    - Coexists with its donor: ambulance + vcsamb (ad18 frame 4689, ad21 frame 4724, install-time merge path); bogan
      drew as itself beside gtr32 (ad22).
    - Survives a restart: ad19, nothing reinstalled, vcsamb spawned first, both present, no crash.
    - App: Car Converter "Add it as a new car instead" + model name -> Part Editor (checkbox + name, saved in
      vcs-parts.json) -> Save/Install. ao1 (convert + install), ao2 (reopen keeps gtr32, a too-long name turns Save
      off, re-save + install). The donor's add-on parts the build hides become `<new>_...`, so the donor keeps its own.
    - Fixed on the way: vicerpf write.rs, an added entry takes the form of its VCSLIKE entry (ad1/ad2 crash).
    - Limits, open: the name is at most as long as the donor's (written in place). Handling, sounds and damage are the
      donor's; traffic, garages, shops and saves not checked. Getting in and driving it was not done in a run
      (the brief's docs/18 phase 1 step 6 asks for it; spawn and physics were seen, as was a spawned car resting on
      the road). The Mod Manager shows an add-on mod like any other (no add-on badge). Cars drawing black at times
      (ad19-ad21) is UNVERIFIED as streaming.
-  Scope update (2026-12-17): the user authorized this work in the current pass; continue with the donor-backed pack
  path and keep the executable untouched.
- [x] **Custom wheels import** (asked by the user 2026-12-17): import your own wheels (rim and tyre from a .glb, or from a Forza car) and put them on any car, as the Car
  Converter does for whole cars.
  Implementation note: build on the Wheel Editor's services (`WheelMod`, `WheelCatalog`, `WheelPictures`) and the
  Car Converter's wheel detection (`car_convert.rs` names wheel/tyre/rim; `forza.rs` reads Forza wheels). Replace a
  stock wheel model's geometry the way `parts.rs` replaces car parts, keep the size/stance settings working on the
  imported wheel, and test a rim and a tyre at all distances in game.
  Scope update (2026-12-17): the user authorized this work in the current pass.
  Audit 2026-12-18/19 (TICKED): backend `wheel-build` (`backend/src/wheel.rs`) fits a .glb wheel into a stock wheel
  model in place, all three files (`_hi`, `_mid`, base): axle, face side (hub), tyre (by name or outer ring), brakes left
  out, paint per material (KNOWLEDGE "Wheel models and imported wheels"). Wheel Editor: **Import a rim / tyre** (.glb or
  a Forza .zip, its WheelLF), the vehicle's own import slot reused, else the least-used fitting model, with a dialog
  naming the vehicles that share it; "Yours" tiles first; right-click **Turn it round** / **Take it out of the mod**;
  previews through vicerpf `convert --wheel-models`. Unit tests: 2 new in wheel.rs, backend 48 pass (4 ignored),
  vicerpf 128 + 35 + 1 pass (run 2026-12-19).
  App tests ($S/t1): wi1 (R32 wheel_lf.glb rim -> rim_donk_002, knobby.glb tyre -> tyre_drift_004 after the Jugular
  question, save: 6 zdr + zmt), wi2 (Forza .zip import into the same slot, unimport of the tyre, save: only the rim's 3
  files + zmt left; screenshot wi2-unimport.png), wi3 (Turn it round: the hub moved from x -0.24..-0.193 to
  0.193..0.24, 1722 hub vertices both, read back with vicerpf `--from`; an old imported-wheels.json without
  Source/Flip still loads), wi4 (size +8, width +6, camber -5, further out +4 on the imported rim: look and preview).
  Game: wi2 frame 4614 (close); wi10 with the new script camera (`camera.look`, gamelink + loader) at 5, 12, 25, 50,
  90 and 150 m, wide and zoomed: red R32 rims and knobby tyres on every wheel at every distance, no stock rim, no
  missing wheel (frames 4311, 4591, 4771/4851, 4911/4991, 5071/5151; crops $N/wi10-far.png, wi10-far2.png). Sizes in
  game: wi11 (wi4's settings installed) against wi12 (without): front and rear views show the tyres wider and out past
  the body, the tops leaning in; the bogan stands 3.3 cm higher (z 2.9806 vs 2.9475) ($N/wi11-12-stance.png). No crash
  log in any of wi1-wi12. Seen on the way: a car body (bogan, and the SUV beside it) drawn black for a moment right
  after a camera cut (wi10 4311, wi12 4140-4180), wheels fine: the black-texture question the combined pass's
  control run covers.
  Limits: an imported tyre always reaches other vehicles (every tyre model is used); other mods writing the same model
  aren't checked; .gltf/.obj not read; the tuning shop's name for an imported rim UNVERIFIED; the script camera's field
  of view hardly narrowed below about 14 degrees (KNOWLEDGE). Test mods: test-wheels (installed, wi10 state),
  test-wheels-zip (not installed), backups $S/t1/test-wheels-before-wi, test-wheels-wi10, test-wheels-wi11.
- [x] **Convert rim models from FH6** (asked by the user 2026-12-17): take a wheel/rim model from a Forza Horizon 6 car and convert it into a GTA6 wheel that can be put on a car — the FH6 source side of the custom wheels import above.
  Implementation note: reuse the Car Converter's Forza reading (`forza.rs` already reads Forza wheels) to extract the rim geometry and materials, then feed it through the same wheel replacement path as the custom wheels import (`parts.rs` wheel replacement). Keep the size/stance settings working on the converted rim, and test it at all distances in game.
  Audit 2026-12-19 (TICKED): FH6's aftermarket rims are `media/Cars/_library/scene/wheels/*.zip` (527, counted; no
  .carbin, so `forza-car` can't read them). New backend `forza-wheel <zip> --out <glb>` (`forza.rs` `wheel`): the
  zip's `*_WheelLF.modelbin` (a rim's or a car's), one group a Forza material, blurred meshes left out, solid buckets
  17 and 25 (the library rims use 25), x scaled to 0.45 of the height (Forza's are one unit wide). `wheel-build --face
  low|high` names the face end (Forza: high) instead of the hub guess (deep dishes); unit test
  `a_named_face_wins_over_the_hub`; backend 49 pass. App: **Import a rim** is a drop-down, **From Forza Horizon 6**
  opens the Forza dialog in a wheels mode (rims first, then the cars' own wheels, search); .zip imports use
  `forza-wheel` (`Forza.WheelToGlb`). Checked: Copse renders as the 5Zigen five-spoke with lug nuts, face at +x
  ($N/fw/both.png); built into rim_street_035 with and without `--face high`: hub at -x both; the R32's own wheel by
  this route into rim_donk_002: hub as the game-proven build (1722 vertices, x -0.24..-0.193), 3 files.
  App test wi5 ($S/t1/wi5.txt): 1231 wheels listed (527 rims), the dialog shown (wi5-dialog.png), 5ZI_5ZRCopse
  imported onto bogan into rim_donk_002, width +4, saved (test-fh6-rims). Game wi13 (test-wheels swapped out for it,
  then back): red five-spoke with a darker centre on every wheel close (5184), at 12, 25, 50, 90 m and 150 m zoomed,
  a trace of red at 150 m wide ($N/wi13-far.png, wi13-close.png); no crash log. The +4 cm width isn't visible in the
  end views; the settings were shown in game in item 14 (wi11/wi12) by the same path.
  Limits: Forza's tyres not read (Forza only on Rims); a car's wheel through `forza-wheel` was checked offline, not in
  game (the library rim was); which of the game's rim colours a Forza piece takes follows the nearest stock vertex,
  so it depends on the model it replaces.
- [ ] **Car Tuning Shop tab** (asked by the user 2026-12-16): a dyno-style tuning page,
  sparked by the dyno UI Hugo (FurrVI) posted in the GTA VI Modding Fluxer #Mods General
  on 2026-12-16.
  - Live HP/torque curve that redraws while you change boost + gearing.
    Implementation note: keep the curve calculation in a testable vehicle service, feed it from decoded vehicle
    metadata, and bind redraws to the page's local tune draft so shared donor/project state is not changed on every
    slider tick.
  - Ghost overlay of your last pull so you can compare builds.
    Implementation note: store the last completed pull as immutable sampled data in the tune slot, and render it as a
    separate series; never reuse the live curve's collection or make undo restore only half of a run.
  - Gear graph with top speed per gear.
    Implementation note: reuse the same sampled drivetrain inputs as the HP/torque curve and label assumptions about
    tyre size, final drive and limiter; keep units consistent with the existing vehicle data and in-game test.
  - Saved dyno runs + tune slots to flip between.
    Implementation note: persist versioned JSON beside the mod project, not in shared app settings, and load slots
    through the existing page-cache/open flow without silently applying a slot to a different vehicle.
  - Put the car on a 3D dyno model so you can live-dyno it in the tool, and the
    performance should match in-game.
    Implementation note: mirror `WheelEditorPage`/`ViewportPage` camera and viewport lifetime, keep the dyno scene
    separate from the car's editable resources, and verify acceleration/gear changes in a muted hidden game run.
  - Customize the in-game car models with dropdowns for each in-game upgrade the
    game has for that specific car.
    Implementation note: source choices from the selected vehicle's `vehicleinfo`/part data and reuse `PartsPage`
    replacement semantics; do not present donor-only upgrades or mutate the shared vehicle catalog.
  Implementation note: make the new tab mirror `WheelEditorPage`'s vehicle picker/3D viewport, `LightingPage`'s
  compact control rows, and `PartsPage`'s save/install card; reuse `Vehicles`, `WheelCatalog`, vehicle metadata and
  the existing mod edit/undo conventions. Keep tune slots/dyno runs in project JSON separate from vehicle resources,
  derive curves from decoded game data rather than invented physics, and calibrate against an in-game run before
  claiming parity; upgrade dropdowns must be car-specific and must not mutate shared donor state.
  Audit: Unticked. The shell route, local draft curve and DEBUG page route are wired, but the curve is synthetic and
  there are no decoded metadata, saved dyno slots, 3D dyno, upgrade writer, or in-game parity checks.
  Audit (2026-12-17): The first step is decoding the vehicle handling data the curve should come from. The current
  pass adds persisted per-vehicle run slots, a selectable comparison curve, and a 3D vehicle preview on a static
  roller stand (`CarTuningPage`); the model preview is explicitly labelled as non-physics. It does not decode real
  handling metadata, simulate a live dyno, write upgrades, or prove performance parity, so this item remains partial.
  Debug build passed (0 warnings, 0 errors). Hidden app test (2026-12-17): selected Bogan, rendered the 3D model
  on the static roller stand, captured and saved one run to the scratch project's `tuning/bogan.json`, and opened
  the 3D dyno tab. This confirms the UI/slot flow only; the model does not simulate physics. Include in the combined
  hidden Larp test when remaining buildable work is ready.
  Audit (2026-12-19, offline and app only under the no-launch rule): UNTICKED. Blocker: game proof waits for the
  owner's run.
  **Built**
  - `Services/Handling.cs` reads `data.rpf/data/vehiclehandling.zmt` through GameFiles: each car's torque curve, peak
    torque, gears, final drive, mass and the top-speed number, following parent entries per block. What the numbers
    mean is in KNOWLEDGE "Handling and performance upgrades". The car's upgrade list is traced vehicleinfo
    `_0xAB8E6E7D` + `_0xAEB6536D` sets → modsetcollections → power_mod_* groups → levels → handling modifiers.
  - The writer puts torque, final drive and forward ratios into the car's own entry in the mod's
    `vehiclehandling.zmt.xml`. It writes only changed numbers, several cars in one write, and deletes the file when
    nothing differs from the game. A block that other vehicles share, either way round, is locked and they are named.
  - `CarTuning.cs`: the dyno comes from those numbers. Power = torque × rpm; gear speeds use the tyre radius of the
    model's "wheel N" pieces (bogan 0.324 m). Runs are saved as v2 JSON; v1 runs are kept as "(old draft)", curve only.
  - Car-specific upgrade dropdowns: performance upgrades only; the dyno only, not written. Recipes can't take a part
    of a new slot because their lists are fixed in size, and the Wheel Editor writes the same file. Visual kit parts
    are not offered here.
  - Docs `docs/09-tuning.md` (page topic "tuning"), CHANGELOG, KNOWLEDGE. gamelink `vehicle.speed` documented;
    `vehicle.drive` removed (it did not move the car in hd1).
  **Checks**
  - Debug build: 0 warnings, 0 errors. gamelink and loader build; harness PASS.
  - App tests $S/t1/tu1-tu4.txt (shots tu1-*, tu2-*, tu3-*, tu4-*.png beside them):
    - bogan: curve 800-5600 rpm, 240 N·m, gears 2.67/1.57/1.03/0.77, final 3.5, 1450 kg; edits and save.
    - akane: 11 upgrade kinds; intake +20 shown on the curve.
    - clarion: gearing locked, airgator/hemming/nepa/rhode named.
    - trailersmall, freight: "no handling".
    - Mod switch with unsaved futo: saved first. "The game's numbers" for all cars: handling file deleted, runs kept.
  - Offline: the saved file differs from stock only in the edited numbers. `mod check`: 0 errors. `mod pack` →
    `convert` gives the same four changes.
  **Not done or not known**
  - In-game parity (whether a car accelerates or shifts as the dyno shows). Wants a timed pull in the owner's run;
    `vehicle.speed` is ready, but there is no scripted way to drive yet.
  - Boost / turbo (no turbo field decoded); rev limit (meaning of `_0x17C18A65` unknown); whether the game applies the
    modifiers as read.
  Audit (2026-12-19, later): the last offline gap is closed; still UNTICKED, same blocker.
  - An earlier note here said a second mod that changes handling replaces the first's. Wrong: the install was refused
    ("more than one .xml file for this entry"). It hit every file edited as .xml, map and type files too.
  - vicerpf now puts the changes together (`merge` in `src/pso.rs`, see its VCS-CHANGES.md). Two mods, one tuning bogan and
    one futo, installed into a scratch mods folder: the rebuilt file differs from the game's in those two numbers only.
    A real map file and type file with objects from two mods: all kept, each need once, boxes over both. vicerpf tests
    pass. Two mods that both add items to another kind of file (recipes) are still refused, with the reason.
  - The Mod Manager shows the shared files (app test m1).
  - In game: UNVERIFIED.

- [x] **Save editing for multiple game ports** (asked by the user 2026-12-16): the save editor
  only supports the Darner port today. Extend save editing to the other game ports (VIctory,
  VODKA, Larp) so a save can be edited no matter which port the game is running on.
  Implementation note: route save editing through the existing host detection (`GameDetection`,
  `AppSettings`) instead of assuming Darner: resolve the selected port first, then map it to that
  port's save location and container layout. Keep the current Darner save read/write path as the
  reference implementation and put per-port differences (save path, container/user IDs, indexing)
  behind one adapter per port, so the editor page and its undo/save flow do not change. Verify each
  port from a real save before enabling it: VIctory's PC-port layout is known to share Darner's
  user/container IDs, but do not assume VODKA or Larp match until a save from each has round-tripped
  (open, edit, save, loads in game). Never write a save using one port's layout while another port
  is selected, and keep a backup of the untouched save beside the edited one.
  Audit: Unticked. The picked-folder regression is fixed in the shared PC flow, but per-port adapters and real
  VIctory/VODKA/Larp round-trips are not implemented.
  Audit (2026-12-17): Not changed in this pass. The test Larp host has saves (`data\<id>\saves`), so a Larp layout
  check can start there with a copy; VODKA needs a VODKA user.
  Closed (2026-12-17, user ruling): Darner works today and the Larp round-trip was proven in the 2026-12-17
  picked-folder test (SARC0015 v412 to v413); the VODKA and VIctory legs cannot be tested on the user's setup, so
  they are accepted as-is until tester feedback.

- [x] **Index the RPF files at first launch to cut loading times** (asked by rdtg, Fluxer VCS thread,
  2026-12-16): changing outfits can take minutes, and his Map Editor never finished loading an area
  after an hour on an NVMe SSD. SixNG, another GTA VI RPF/model viewer, indexes its RPF files and loads
  far faster. Build a local index of the game's RPF files on first launch (and when the game files
  change) and read through it instead of scanning archives on every load. Test: cold-start the Outfit
  Editor and the Map Editor before and after; an outfit change and a map area load should drop from
  minutes to seconds.
  Implementation note: build the index in the `Vicerpf`/archive layer so every page benefits, store it
  beside the app's settings (not in the game folder), and key it to archive path + size + mtime so a
  game update invalidates it. Indexing must be cancellable, show progress, and never block first paint;
  keep the current direct-scan path as the fallback while the index builds.
  Audit: Unticked. No archive index, cancellation/progress flow, or cold-start benchmark was added.
  Audit (2026-12-17): No RPF startup index, cancellation, or progress flow has been added. Measured the Outfit
  Editor's initial people index at about 4 minutes on this PC. The expanded hidden Character Editor smoke test also
  failed its first cold parts scan with a missing-file error, then loaded 55 categories after the backend cache was
  warm; it took about 90 seconds for `character-parts` to populate on the test host. This confirms the cold-scan
  usability problem remains; it is not a first-launch archive index.
  Audit (2026-12-19): **Built, unticked**: the map area part of the test isn't met (below). No game run is needed for
  this item.
  Built:
  - Backend `gta6ts-core index --parts people,map` (`backend/src/index.rs`, `map::warm`). It builds what the editors
    build on first open: the people part does the packs/textures/data scans, the character list, the parts caches
    (asset_drawables, grooms_packs, hair_links), who has outfits, Lucia's and Jason's wardrobes, the fr1/mr1 closets
    and prepare_outfits. The map part does the levels/common scans, map4, world3, model names and the ground. Its
    progress lines are `{"index":{part,text,share}}`. `stop` on stdin ends it at once inside a scan (exit 3), otherwise
    after the step under way.
  - App `Services/GameIndex.cs`. It starts after the first frame, at BelowNormal priority (Normal when a page waits).
    `work/index/ready.json` keeps each part's stamp (game path, each archive's size and time, version 1). The shell has
    a bar with progress and Stop. Game Setup has **Read the game ahead** and a state line, and restarts it when the game
    or work folder changes. `ToolRunner` makes backend commands of a part being built wait for it (that part goes
    first). The Map page waits before map-serve. The Characters page and Outfits show the wait's text.
  Discrepancy with the note above: the index is not in the vicerpf/TOC layer. The editors read OpenVI's carved index
  (kinds, resource names), which the TOC doesn't give, so the index builds those caches ahead (KNOWLEDGE "Reading the
  game ahead"). It is stored in the work folder (beside the settings, not in the game folder).
  Checks (this PC, hidden desktop, empty work folders):
  - Before, with the indexer off (ix0 in $S/t3): the Outfit Editor took 171 s until Jason was dressed, and an outfit
    change 4.6 s. The Map Editor's `open` took 611 s (backend map-serve on an empty folder; same command the page sends).
  - Read ahead (ix1 in $S/t2): people part 260 s, map part 623 s. Then the Outfit Editor took 24 s, an outfit change
    5.6 s, Map `open` 3.1 s, and the first area at the spawn 137 s.
  - ix2 (same folder): the spawn again 7.3 s. New areas 58.0 s (-623,-158), 65.1 s (1443,1284) and 39.5 s (-2368,2674).
  - Waiting and stopping (ix3/ix4 in $S/t3): the Outfit Editor opened while the people part ran. It showed the wait,
    then dressed Jason in 58.8 s (the part took 55 s). Stop during the levels naming ended it in under 3 s (exit 3);
    `needed` stayed [map]. A restart skipped the carving (in naming within 12-20 s). The bar shows the current step
    (fixed: a step line could be dropped by the progress throttle).
  - Backend: `character-parts hc_colombians` 110.7 s -> 2.9 s and `characters` 64 s -> 2.2 s on a read-ahead folder;
    `outfit-*` 0.7-3.0 s. Debug build 0 warnings, 0 errors; backend tests 49 passed, 4 ignored.
  Not done (blocker): a map area not seen before takes 40-65 s (137 s for the very first, which also prepares the far
  models). That cost is the model export: SixNG `link_textures` writes every store texture as a full-size PNG
  (`ttpf::write_png`; 26,540 PNGs, 12 GB for the four areas), while OpenVI's bake (`bake_texture` -> `from_store`)
  mostly reads the texture straight from the store and never opens the PNG. A fix needs both crates changed: export
  store textures as links without writing them, and have the bake write a PNG only when `from_store` can't read
  the texture. They are git dependencies, so that means vendoring them or getting the change upstream. That is the
  owner's decision. Pre-baking areas would only help the places baked.
  Audit (2026-12-19, owner decision: vendor and patch; tick if a never-visited area drops to seconds): **done as asked,
  still UNTICKED: it does not drop to seconds.**
  - Vendored: third_party/openvi (OpenVI 015394d) and third_party/sixng (SixNG e46a7f8), byte-identical to the cargo
    checkouts before patching (`diff -rq`), `.git` left out; backend/Cargo.toml `[patch]`es both git sources onto
    them. Changes in VCS-CHANGES.md of each: SixNG `ExportOptions::link_store` + `ttpf::link_png` (stats of the
    same mip, `<hash>.json` only, no PNG) and `picture` for the ped tint bake; OpenVI `linked_options` for the bake's
    `model_glbs` only, `pictures` (PNGs written for GLBs other paths return), `bake_texture` writes the PNG only
    when `from_store` can't read it. Notices: THIRD_PARTY_NOTICES.md (both moved to "In this repository", GPL-3.0-only),
    packaging/licenses/OpenVI.txt and SixNG.txt (their own notices, AMD addrlib MIT among them).
  - Tests: backend 49 passed / 4 ignored; sixng-core 209 passed / 1 ignored (no opus feature); openvi-formats 74
    passed (in its workspace, with a command-line patch onto the vendored SixNG; its Cargo.lock restored after).
  - Stats check (backend/examples/linkstats.rs, 2,654 textures of the t2 export): link_png vs write_png gave the same
    normal-map and alpha decisions for all; stats from a mip of at most 256 px were tried first and REJECTED (70
    alpha flips, 2 normal flips: the small mips decode wrong on some textures, e.g. a normal map's mean halved).
  - A/B (backend/examples/linkbench.rs, the same levels.rpf models into fresh folders, export + bake):
    591 models: PNG 10.9-11.7 s + 1.6 s, linked 8.8 s + 2.0-2.4 s; 1,261 models: PNG 20.5 + 2.5 s, linked
    14.2-14.3 + 3.2-3.4 s; no texture work at all 3.7 + 0.7 s. Baked bytes identical (66,828,296 and 147,095,648).
    Disk for the 591: 3.2 GB of PNGs before, 466 MB linked (290 PNGs still written: the bake's fallback).
    So linking saves 15-25% of export + bake and about 85% of the disk; the rest of the texture cost (about 10.5 s of
    14.2 s for 1,261 models) is reading each new texture from its store for the stats the materials need.
  - App on the hidden desktop (lk1 in $S/t2, never-visited areas, after the change): (300,-500) 117.6 s,
    (-1500,1200) 25.3 s, (800,900) 10.9 s (the spawn, seen before, 8.1 s). Areas differ too much for this to
    compare with ix2's 39.5-65.1 s; the A/B above is the fair comparison. 514 PNGs written (fallback), 5,436 stats.
  - Discrepancy with the audit above: it put the cost on writing the PNGs. Measured, writing them was about a third
    of the texture cost; reading the stores for the stats is the larger part.
  - Next, if wanted: decide alpha/normal in the bake, which reads each texture from the store anyway, so the export
    needs no store read (a bigger change to both crates). Not started.
  Audit (2026-12-19, owner call): **TICKED.** Owner, verbatim: "Owner call on item 17: tick it off. The vendored-crate
  result — 15–25% faster export + bake and ~85% less disk, no more 12 GB of PNG writes — meets the item's intent.
  The \"seconds or it doesn't count\" condition is waived; a never-visited area taking under a minute with the rest of
  the map opening in seconds is the shipped behavior."
  Discrepancy with that note, from the measurements above: one never-visited area of lk1, (300,-500), took 117.6 s,
  so "under a minute" holds for 2 of the 3 areas measured (25.3 s, 10.9 s), not all. The 12 GB was the old PNG total for
  ix2's four areas; after the change the bake still writes fallback PNGs (290 for the 591-model A/B, 514 in lk1).
  The CHANGELOG and docs/09-map.md already say "from a few seconds to about two minutes".
- [x] **Outfit Editor: an intentionally empty clothing slot** (asked by WinterMeat, Fluxer VCS thread,
  2026-12-15): a way to mark a clothing slot as deliberately empty, so reapplying an outfit removes
  unwanted clothing instead of leaving whatever is currently worn. Test: set a slot to empty, apply the
  outfit, and the garment is gone in game; clear the empty marker and the slot behaves as before.
  Implementation note: extend the `OutfitsPage` wardrobe/edit model with an explicit "empty" state per
  slot, distinct from "unchanged"; the outfit build must write the empty state into the `.zkit`/index
  resources so the game unequips the slot, and undo must restore the previous garment. Keep stock outfit
  presets untouched.
  Audit: Unticked. No explicit empty-slot state or `.zkit` writer was added.
  Audit (2026-12-17): **Verified in game: it was there already.** The Outfit Editor's **Take off** writes the outfit
  without the piece's link (`OutfitChange` with `Was` and no `Now`; `wear.rs` `build` -> `kit.rs` `relink(.., None)`),
  and undo/Reset bring it back. Run e1 (`IMPORTANT ARTIFACTS - KEEP/evidence/2026-12-17-run-e1-outfit-empty-slot`):
  Jason's outfit 1 with its top taken off; in game, first the stock shirt outfit `4dce9e62`, then outfit 1: he is
  bare-chested, so the shirt of the outfit before does not stay. The Outfit Editor doc now says so.
- [x] **Skin textures and face tattoos** (asked by dloww03, Fluxer VCS thread, 2026-12-16; the user
  answered "soon"): paint or import skin textures - face tattoos are the example - in the
  Texture/Character Editor. Builds on the new Texture Editor and Character Editor pages. Test: put a
  small tattoo texture on a character's face, save, and see it in game at conversation distance.
  Implementation note: start from the Character Editor's Face category and the Texture Editor's
  per-file edit/save path; find how the game stores character skin textures (archive path, format,
  mips) before building any painting UI, reuse `TextureFileView`'s tile/undo behavior, and keep edits
  in the mod project until install. A face texture at the wrong resolution or format will look broken
  in game, so verify one real texture round-trip first.
  Audit: Unticked. The new editor surfaces do not yet identify or write skin/tattoo resources, and no in-game texture
  round-trip was run.
  Audit (2026-12-17): Not started in this pass; it builds on the Character Editor's writer, which isn't there yet.
  Audit (2026-12-19): first PARKED by the user ("Skin textures and face tattoos skip we can save this for a future"),
  then TICKED the same day on the owner's decision: "if you actually already built it and app-tested it offline (the
  Skin tab is live in the app), tick it off - the TODO should say what's true." Then: "scratch the park ... write it
  up like any other finished feature (docs + changelog). It's going in this release." So: ticked on the offline build
  and app tests below, documented (docs/11-characters.md, CHANGELOG); the
  in-game check of the acceptance (the tattoo seen at conversation distance) was NOT run and is UNVERIFIED (the
  CHANGELOG says so). Where it stands:
  - Found offline: a head drawable binds no texture; its face picture comes from the material presets in packs.rpf
    (sixng headskin; backend `face-skins <character>` in `backend/src/skin.rs`). The picture is a loose store texture
    in `data/ttdb/**/*.ttpf`. Jason's worn head `player_story000_01_head_mr1_cau_000_m`: albedo c85ee3b916769181,
    1024x1024 BC1_UNORM_SRGB, 9 mips, in data/ttdb/peds/ttdb_peds_1_3.ttpf; normal 65cea2e4bac4151a (BC5, in
    ttdb_peds_2_3). He has a second linked head, head_mr1_cau_006_o_full (4d9c9e3c9536071f, 256x256, ttdb_peds_3_3).
    "auto" heads (found by name only, e.g. hc_colombians) are shown but can't be edited.
  - Built: `Services/FaceSkins.cs` (project folder `skins/` with skins.json and the pictures; saved as
    `<mod>/<store>.ttpf/<name>.png`, which `vicerpf mod pack` builds into the store; game alpha kept; marks are
    turned, scaled, bilinear, alpha-weighted). Character Editor: Parts/Skin side tabs; Skin has the head list, the
    face picture (click moves the chosen picture), Add a picture / Whole face / Game's face, sliders for across, down,
    size, turn, strength. The 3D preview and View in 3D show the changed face. `skins` is a project folder
    (ModActions.IsProjectDirectory). DEBUG hook `character-skin|...` (TestSkinAsync).
  - Checked (2026-12-19, app on the hidden desktop, profile t2, runs sk1-sk3 in $S/t2): a star at 0.62/0.40 shows on
    the face picture and on the 3D head; moved to 0.40 it shows on the other cheek (sk2 front/-40 views) and reloads
    from the saved project; Game's face clears it; View in 3D's copy carries the changed face (image 2 of the GLB);
    Whole face and the second head ran (sk3). Saved PNG vs the game's: colour changed only in x 378-448, y 374-447,
    alpha unchanged. `vicerpf mod check`: 0 errors (2 warnings: the skins/ project files, left out). `mod pack`:
    store built in 2.6 s; the packed texture decodes to the saved picture except BC1 noise in the mark's 4x4 blocks
    (max 19). Save after Game's face removes the PNG and now also the empty store folders (pruning added after sk2;
    sk3 ran it, folder not re-listed after sk3: UNVERIFIED).
  - sk3 shots looked at: Whole face (a 512x512 gradient) fills Jason's face picture and paints the 3D head; head 1
    (head_mr1_cau_006_o_full) shows its own 256x256 face with Game's face disabled (no change).
  - Not done: in game UNVERIFIED (no launches).

- [ ] **Animation importer and editor** (asked by the user 2026-12-18): import animations from common
  sources (FBX/glTF clips, Blender exports) and edit them - trim, retime, loop, root-motion on/off -
  then write them out in the game's own clip format so a mod can ship custom animations. Public
  research on the RAGE clip dictionary format (`.ycd` in GTA V) is extensive - CodeWalker and the
  modding wikis document the layout - so start from the published format notes and open-source
  parsers, then find how this build's clip dictionaries differ. Test: import one short clip, apply it
  to a character or prop in a test mod, and see it play in game at the right length and speed.
  Implementation note: find how this build stores clip dictionaries first (archive path, format,
  compression) and prove one stock clip round-trips (extract, re-import unchanged, plays) before
  building any editing UI. Keep edits in the mod project until install, same as the other editors.
  Audit (2026-12-19): built, unticked: game proof waits for the owner's run. Backend `anim.rs` (read, edit, write),
  `motion.rs` (glTF and binary FBX, retarget), page `AnimationEditorPage`, `Services/Animations.cs`, `ClipPlayer.cs`.
  Checked: every 60th dictionary before the import changes (3,504 block hashes match, 5,015 clips rewritten, 0 failed,
  worst 0.08 degrees) and every 150th after them (1,445 hashes, 2,115 clips, 0 failed); export and import back of one
  walk 0.056 degrees, 0.2 mm; the same walk from a made-up rig (Mixamo names, cm, T-pose, random axes, facing back) as
  .glb and .fbx: limbs 0.07 degrees, 0.6 cm, fingers up to 2.75 degrees. App run a1: list, play (33 pictures a second),
  trim, speed, loop, in place, undo, redo, both imports, export, save, reload.
  Second pass (2026-12-19): (1) white skin fixed: the preview's GLB named its pictures by paths beside the character's own
  file; `add_animation` now puts them into the GLB (exports for Blender had lost them too), and hair is worn. (2) Two real
  files from the owner's FH6 converter folder (Sketchfab GLBs): `rick.glb` (Mixamo bones, 19.5 s, 53 bones known) and
  `icespiceoutfit02.glb` (Unreal bones, 15 s, 65 known): thigh, calf, upper arm and forearm follow the file's own at 60
  times, worst 0.39 and 0.09 degrees (a separate Python check). A real Mixamo export, "Samba
  Dancing" (binary FBX 7400, 18.2 s, 315 curves on uneven times, 52 bones known; the owner's file, read in Downloads and
  never to go in the repo: Mixamo's terms): imported, played, exported, saved and reloaded in the app, on Jason and on
  Lucia. Against a separate Python reader of the FBX at 120 times: limbs within 0.44 degrees, hips within 0.4 mm, head,
  feet and spine turn as the file's within 0.35. No change was needed. UNVERIFIED: an .fbx written by Blender. (3) `mod pack`: anim.rpf built in 10 s,
  `diff` says only that clip and the archive it is in changed, `verify --data` 84,940 entries, 0 problems, and the entry
  reads back as written. (4) 8 unit tests in `motion.rs` (one cuts and flips an FBX's bytes: an animation over
  10 minutes is now refused, it asked for 64 GB). (5) README and a Home row (with Character and Livery Editor).
  Blocker: game proof waits for the owner's run.
- [ ] **Car Converter: import FiveM cars** (asked by the user 2026-12-18): import a FiveM add-on car pack
  (GTA V format: `.yft`/`.yft` hi models, `.ytd` texture dictionaries, and the meta set - vehicles,
  handling, carcols, carvariations, vehiclelayouts) and convert it like any other source car.
  Reference pack: `references\Models\5m cars\wraith19.rar` (wraith19.yft + wraith19_hi.yft,
  wraith19.ytd, full meta set, `__resource.lua`). Test: convert the Wraith, install it, and check it
  in game - body, interior, wheels, doors, lights - against the pack's own data.
  Implementation note: the `.yft` is the GTA V RAGE fragment format and the metas are plain XML -
  read them as data (never execute `__resource.lua`), map handling/seating/colour fields onto the
  converter's existing fields, and reuse the existing drawable/texture paths where they fit. Prove
  one stock part round-trips before building pack-level UI.
  Audit (2026-12-19): built. Backend `fivem.rs` (`fivem-cars`, `fivem-car`), app `Services/Fivem.cs`, `FivemCarDialog`, the
  Car Converter's Import step. Takes .zip, .rar and .7z packs and a loose .yft; several cars or liveries: it asks.
  Checked on the Wraith: all 48,502 painted triangles of body, doors, bonnet and boot equal a separate Python reader's;
  triangles taken and left out add up to the file's; 4 wheels on their bones; best match Schafter V12 (99%). Both saved in
  the app, as an add-on with livery 1 (173 files) and in place of the Schafter V12 (165 files): `mod check` 0 errors.
  Two cars in one .zip, a .7z, a locked file, a story-mode pack: right car or a plain message. 5 unit tests.
  Screenshots: `agents/fivem-import/`.
  Not mapped from the metas: handling (no checked conversion to this game's torque), seats and colours (the converter has
  no such fields): the donor's stay. UNVERIFIED: other makers' packs (only the Wraith is here), GTA V Enhanced files.
  Blocker: game proof waits for the owner's run.

- [ ] **Car Converter: import NFS models** (asked by the user 2026-12-18): import car models from Need
  for Speed games - the reference is NFS Unbound (Frostbite engine) - and convert them like any other
  source car. Reference: `references\Models\NFS Unbound.zip` (the game files, ~24 GB - do NOT extract
  it wholesale; pull one car at a time). Test: one Unbound car extracted to geometry + textures,
  converted, installed, and checked in game.
  Implementation note: the hard part is Frostbite mesh extraction, not the converter - start from the
  published Frostbite research/tooling, find the smallest path from the game files to one car's body
  geometry and textures as a `.glb`, and feed that into the converter's existing import path. Prove
  the extraction on a single car before designing any UI around it.
  Audit (2026-12-19): built. The zip holds no Frostbite files but exported `.fbx` meshes without materials or pictures, so
  no Frostbite reader was needed (KNOWLEDGE "Need for Speed Unbound cars"). Backend `nfs.rs` (`nfs-cars`, `nfs-car`), app
  `Services/Nfs.cs`, `NfsCarDialog`, the converter's Import step; read in place, nothing unpacked. Checked offline:
  - All 138 whole cars convert, 0 failures; each was drawn and looked at. Wheels placed on 136 (not on the armoured and the
    garbage truck: no arches found; these are fitted to the donor's box).
  - 7 cars against a second FBX reader: same triangles but for aerials (left out on purpose), single-triangle
    placeholders and rounding; the 2017 M5's cabin is moved on purpose.
  - In the app (hidden desktop): search, cancel, a wrong .fbx (plain message), BMW M3 E46 (2003) converted onto the
    Schafter V12 and saved as an add-on (172 files) and as a replacement (165 files): `mod check` 0 errors. 9 unit tests.
  Screenshots: `agents/nfs-import/`.
  Left out: textures (they are in a packed 1 GiB+ zip, and nothing in the meshes says which belongs where), badges, plates,
  pop-up lamps and spoilers that move (their place isn't in the files: holes on cars with pop-up lamps).
  UNVERIFIED: other people's NFS packs, the game's own Frostbite files (not read).
  Blocker: game proof waits for the owner's run.

## Housekeeping

- [x] `IMPORTANT ARTIFACTS - KEEP/findings/`: add a findings note for the 0.5.0 map work (copy KNOWLEDGE.md's
  "Your own models" section with the run numbers), with frames, if the user wants evidence kept.
  Implementation note: follow the existing findings filename/date pattern, copy the relevant `KNOWLEDGE.md` facts
  with exact run IDs and frame names, and separate observed results from assumptions about DirectStorage. Link or
  reference the contact sheet rather than moving unrelated artifacts; do not rewrite `KNOWLEDGE.md` in the same task.
  Audit: Unticked. No new findings note or contact sheet was added in this run.
  Audit (2026-12-17): Done: `IMPORTANT ARTIFACTS - KEEP/findings/FINDINGS-2026-12-17.md` has the 0.5.0 own-model runs
  (r20 to r23) with their caveat, and today's game findings (map edits, own models g1 to g4, the clothes fix g5 to
  g13, the empty slot e1, menu actions, the converted car), each pointing at its evidence folder with the frames.
- [x] The test hooks are `#if DEBUG` only. Keep new pages testable the same way: a `TestAsync(string[] a)` on
  the page and a `case` in `PartsPage.Test.cs`.
  Implementation note: keep every hook and route inside `#if DEBUG`, drive pages through the hidden test desktop and
  existing command-file conventions, and avoid static test state leaking through cached pages. New tests should use
  the page's public `TestAsync`/test helper, return a short result, and leave Release navigation and UI unchanged.
  Audit: [x] Checked the DEBUG-only `TestAsync`/`PartsPage.Test.cs` routes for the added pages, including the new
  `map|help` route; the Debug build passed and Release navigation remains outside the test block.
