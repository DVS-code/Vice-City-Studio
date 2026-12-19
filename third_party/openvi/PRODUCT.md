# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Three audiences, in this order of weight, all working on **their own copy** of the game files:

- **Modders and data-miners**: explore archives and look for hidden content (a model never placed on the map, a text
  label never shown, a vehicle with handling data and no spawn), with ids and hashes.
- **Curious fans**: look at vehicles, characters, weapons, clothes, animations, the map and the world without knowing
  the formats.
- **Tool developers**: need decoded formats and local exports (glTF, PNG, DDS, JSON, CSV) for their own projects.

The maintainer is a fullstack developer, not a game or shader developer, and judges the UI by eye.

## Product Purpose

OpenVI is a desktop **file explorer** for the files of games built on the RAGE engine, in the OpenIV tradition, that
grows into a **data-mining workbench**. It reads GTA VI today; GTA IV, GTA V and RDR 2 are wanted and not supported
yet. The explorer is the backbone: folders, RPF9 archives, resources by type with recovered names, previews
(3D models, textures, text, audio), local exports. Game-data features that are not about one file are **sections**
(tabs) beside it, sharing the same viewers.

Goals, in order:

1. **Explore** the folders and RPF9 archives of the user's own install: tree, grouped details list, path bar, filter,
   history, status bar.
2. **Look inside archives**: resources by type with recovered names; preview 3D models, textures, audio and game
   text; export glTF, PNG / DDS, JSON / CSV locally.
3. **Data mining**: find vehicles, weapons, missions and hidden content, with their ids and hashes. _Hidden content_
   means present in the files but referenced by nothing the player sees.

Success: a user opens their install and finds, previews and exports what they are after, faster than by hand.

## Positioning

Free, open-source (GPL-3.0-only), cross-platform (Tauri, Windows, macOS, Linux), read-only, built clean-room. It
decodes what is not encrypted and skips encrypted blocks untouched. Neighbours are CodeWalker (world and map editing)
and RageForge (inspection, Windows only, no exports); OpenVI pairs exploring with exports and per-domain sections.

## Operating Context

- Large installs: `levels.rpf` alone holds hundreds of thousands of entries and a first scan takes minutes. Scans and
  exports are cached; every long step reports progress.
- The archive table of contents is encrypted: names come from resource metadata and hashes, so lists are partly
  unnamed (shown by offset, dimmed).
- Sections today: Explorer, Vehicles, Characters, Clothes, Weapons, Animations, Text, Audio, Cutscenes, Map,
  Interiors, and a 3D World fly-through.
- Updates ship through GitHub releases with in-app auto-update.

## Capabilities and Constraints

- Read-only: no editing, no decryption, no keys. Rewriting RPF9 archives is out of reach: their table of contents is
  encrypted.
- Non-goal: anything that would draw a cease-and-desist (decryption, keys, circumvention, shipping or publishing game
  files or extracted assets).
- Clean-room rules and what the repository may hold: [docs/LEGAL.md](docs/LEGAL.md). Test fixtures are synthetic.
- No Rockstar logo, typeface, or "VI" lettering that imitates the game's logo.
- Undecided: per-version index and diffs between game versions (needs a way to read the game version); code signing
  (macOS notarisation, Windows).
- Later: a generated catalog on the GitHub Pages site (names, hashes, categories: facts only, never assets);
  modding through a PC compatibility layer's file overlay.

## Brand Commitments

- A **dense desktop tool**, not a casual app: no tabs-and-cards look, no marketing copy in the app.
- Layout in the OpenIV tradition: folder tree left, grouped details list right, path bar and filter on top, status
  bar at the bottom.
- Dark colour scheme; Barlow and Geist Mono; magenta to violet to cyan accent. The look is recorded in
  [DESIGN.md](DESIGN.md).
- English for code, comments, docs and commits; the maintainer is addressed in French.

## Evidence on Hand

- Screenshots and clips of OpenVI at work (`docs/media/`, README, website), taken on the maintainer's own copy. The
  repository holds no game files, extracted assets or keys.
- Timings measured on the maintainer's install are in [docs/HANDOFF.md](docs/HANDOFF.md), which also lists what has
  never been seen on real data.

## Product Principles

1. **Explorer first.** Every feature is a view or panel the explorer's viewers can show; sections reuse them.
2. **Facts, not assets.** Publish names, hashes and categories; never game files or extracted assets.
3. **Never block, never jump.** Loading keeps what is on screen and reserves the final layout.
4. **Dense and keyboard-first.** Information density over decoration; everything reachable by keyboard.
5. **Say what is unverified.** Features not yet seen on complete game files are marked as such.

## Accessibility & Inclusion

- Keyboard navigation in lists (arrows, Enter, Backspace) and a reduced-motion setting (`data-reduce-motion`) exist.
- No formal standard is set yet; whether to target WCAG 2.1 AA is undecided.
