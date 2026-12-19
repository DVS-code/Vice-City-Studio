# Plan

What is left to build, from the handoff, the design critique of 2026-11-28 (23/40) and a comparison with RageForge and
CodeWalker. Each item ends on its own branch and, when it is a feature, its own version. Out of scope: editing game
files, decryption, Bink playback, a command line tool.

## 1. Critique fixes

- [x] Values that can be selected and copied (hash, offset, path); copy path and reveal after an export
- [x] Keyboard and assistive technology: tab list, tree, live status, global shortcuts
- [x] One route per section (history, selection, filter kept), grouped tabs with hints
- [x] Shared error panel and explicit empty states
- [x] One type scale, one primary action per view, one selection style; flat floating panels in the world view
- [x] Stop indexing and batch exports; cost stated before a long action
- [ ] Stop inside one scan
- [x] Sortable columns and a visible search in the explorer

## 2. Viewers (RageForge)

- [x] Hex viewer
- [x] Bink 2 headers
- [x] Shaders: effects, techniques, programs and what they declare
- [ ] Shaders: disassembly
- [x] Categories (Mining, Archives: each type opens as a search)
- [x] Context menu

## 3. World and map (CodeWalker)

- [x] Roads and path nodes
- [x] Navigation meshes (opened in 3D, not a map layer)
- [x] Collisions (opened in 3D, not a map layer)
- [x] Lights
- [x] Height map and sector grid
- [x] Interiors as 3D scenes
- [x] The game's LOD hierarchy: the whole map as a tree of stand-ins
- [x] Prop batches: vegetation and the distant city
- [x] Drawing in a few calls, textures in the game's own compressed blocks
- [x] Weather and time cycle from the game data (light, haze, fog)
- [x] Roads, lights, collision and navigation meshes as layers of the world; finding a model there
- [ ] Shadows, water, clouds and rain in the world
- [ ] Grass (the grass batches)
- [ ] First exports faster: textures straight from the stores, without PNG
- [x] Select an entity in the world; saved places; render modes

## 4. Sections

- [ ] Wardrobe items, weapon finishes
- [ ] Whole cutscenes
- [x] Audio names
- [x] Vehicle comparison
- [ ] Vehicle batch export
- [x] Texture channels and mips
- [x] Names by hash
- [x] Outfit editor: swap parts, tints, variants, body shape, hair, presets, export
- [ ] Outfit editor: tints 2 and 3, skin hidden under clothes

## 5. Exports

- [x] DDS and whole texture dictionaries
- [x] Batch export of a filtered list
- [x] Metadata as JSON
- [x] Captures of the 3D view

## 6. Data mining

- [x] Differences between game versions
- [x] Search by type, size, offset, pattern
- [ ] Search in contents
- [ ] What uses a texture
- [x] Archive statistics
- [x] Hash calculator
- [x] Models nothing places

## 7. OpenVI's own engine (no more `sixng-core`)

Each module is adopted once it reads a real install the same as SixNG; then SixNG's is dropped.

- [x] Archive reads and resources; metadata; map files; level-of-detail links
- [ ] Archive scan (the carving of zlib streams) and its index
- [ ] Models (drawables, fragments, dictionaries) straight to the GPU's bytes, without glTF or PNG
- [ ] Textures and their stores (untiling, BC packing), materials and shaders
- [ ] Collision, navigation meshes, paths, lights, height map, time cycle
- [ ] Characters, outfits, hair, body shapes, tints
- [ ] Animations, cutscenes, audio, text, names, shaders, vehicles, weapons
- [ ] Glossary of what was learnt, so that later formats do not need SixNG

## 8. World, next (ideas from Leonida Unfolded's renderer, not its archive access)

- [x] Sun shadows near the camera (one map that follows it)
- [ ] Shadows in cascades, farther; contact shadows (one map near the camera for now)
- [x] The sea: waves, reflections of the sky, glint of the sun
- [ ] Inland water away from sea level, foam on shores
- [x] Sky by scattering, clouds as the weather says
- [ ] Impostors for distant vegetation (the world's tree already stands for the skyline)
- [x] Dynamic resolution while moving
- [x] On foot, held by the collision
- [ ] The game's own visual settings (fade lengths, distances)
- [x] A frame-rate bench on a fixed route
- [ ] A sample island without game files, for the website

## 9. Quality

- [x] Frontend tests (pure modules, `node --test`)
- [ ] Code signing (needs certificates from the maintainer)
