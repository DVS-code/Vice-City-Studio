# Changes for Vice City Studio

This is [OpenVI](https://github.com/TheoBIET/OpenVI) by Théo BIET (GPL-3.0-only), commit `015394dd6b3264337bd38309b1f2b24510648945`, with these changes:

The map's models are exported with the textures of the stores linked, not written as PNGs (`linked_options` in `crates/openvi-formats/src/model.rs`, SixNG's `ExportOptions::link_store`). The bake reads them from the stores (`from_store`); a texture it can't read from there gets its PNG written then, and compressed from it (`bake_texture` in `crates/openvi-formats/src/bake.rs`). Before, every texture of every model of an area was written as a full-size PNG first (12 GB for four areas), and most were never opened.

The other exports that share the models' folder write the PNGs a GLB names when they are not there, since the map may have exported that model first (`pictures` in `crates/openvi-formats/src/model.rs`; used by `model_glb` and by `model_glbs` in `crates/openvi-formats/src/area.rs` when it is not for the bake).

An outfit's texture replacements are kept apart by part (`finish_options` in `crates/openvi-formats/src/outfits.rs`, SixNG's `ExportOptions::part_remap`), and the number of a look (`look_key`) has a version, so looks made before are made again.

`model_glbs` (`crates/openvi-formats/src/area.rs`) no longer holds its lock through the export: a model that another request exports is waited for (`Exported`, `Taken`), and `glbs.json` is written aside and renamed. The exports of models ask for `lean` ones (`options` in `crates/openvi-formats/src/model.rs`).

A model's picture inside its GLB (an image with a `bufferView`, as Blender and Vice City Studio write them) is baked too (`embedded_texture` in `crates/openvi-formats/src/bake.rs`); before, only one beside the GLB was, and a model with its pictures inside was drawn in plain colours. The number of a baked model has a version for it, so models baked before are baked again.

Vice City Studio's backend builds against this copy and against `third_party/sixng` (`[patch]` in `backend/Cargo.toml`).

Its `.git` folder is left out.
