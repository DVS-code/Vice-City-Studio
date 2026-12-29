# Changes for Vice City Studio

This is [SixNG](https://github.com/holdmysocks/SixNG) by holdmysocks (GPL-3.0-only), commit `e46a7f81053ced73e253cb693bde383efe86aa3f`, the revision OpenVI pins, with these changes:

`ExportOptions::link_store`: with it, the textures of the texture stores are linked and not written. The GLB names the PNG a normal export writes (`textures/ttpf/<hash>.png`), and the material is chosen from the texture's stats as before, but the PNG itself is not written. The stats come from `ttpf::link_png`, which decodes the same mip as `write_png` and saves only `<hash>.json`. Vice City Studio's map turns it on, because its bake reads the textures straight from the stores; a normal export writes the PNGs as before. A later export that wants the picture writes it then (`write_png` does, since the PNG is not there). On 2,654 textures of a map export, `link_png` and `write_png` gave the same stats decisions (normal map, alpha used) for every one. See `link_png`, `saved_stats` and `readable` in `crates/sixng-core/src/ttpf.rs`, and `link_textures` in `crates/sixng-core/src/export.rs`.

`ExportOptions::lean`: with it, only what a viewer needs is written, not `buffers/*.bin`, `sys.bin` and a `.json` for each texture. `ttpf::link_png` keeps the stats of linked textures in memory and in one `linked.jsonl` per folder instead of a `<hash>.json` each.

The ped tint bake (`bake_ped_tint`) writes the PNGs it reads when they were only linked (`picture` in `crates/sixng-core/src/export.rs`).

Every `ExportOptions { .. }` in the workspace (core, `sixng-cli`, `sixng-gui`) sets `link_store: false` and `lean: false`.

`ExportOptions::part_remap`: texture replacements for one part only, by its name (`link_textures`). The ones in `tex_remap` count for a whole outfit, so when two parts bind the same stand-in, one got the other's: an upper body was given the skin of the legs.

An item's normal map is the second texture of its colour parameter (field `d689b17f`), as in the head presets: no item has a field named "Normal", so faces from outfit items had no normal map and no garment's normal was swapped (`wardrobe::variations` and the `tex_remap` of `crates/sixng-core/src/wardrobe.rs`).

`Part::sets` keeps an item's colour and normal textures by slot, and `wardrobe::remap_on` makes its texture overrides for another drawable of the same archive: `pedlook` puts the item's skin on the whole skin mesh in place of a cut, since a cut with two colour textures got no override and the body was left one flat colour (Lucia; `crates/sixng-core/src/pedlook.rs`).

`KfProp::values_at` and `PtfxParticle::offset`: where each key's value and each particle rule start in the system page (not serialized), so Vice City Studio's backfire editor can write new colours, sizes and flame textures into the game's `veh_core` effect list (`crates/sixng-core/src/ptfx.rs`).

`hairlink::exact` links a hairstyle to its grooms by the game's own ids: a hair asset's GUID is the 64-bit name hash of its placeholder drawable, and the ids in its piece table are those of its groom files. `CONTENTS` is a hook through which Vice City Studio gives it the names' hashes. The walk by order and shape stays as the fallback, and is not cached. The cache is `hair_links_exact.json` (`cache_name`; `crates/sixng-core/src/hairlink.rs`).

`pedlook` finds an item's model by its id (the hash of the model's name), except for heads, whose items name the shared base head; `LookPart::state` keeps the item's state (`crates/sixng-core/src/pedlook.rs`).

`wardrobe::Part` also has `dye` (tag `b28c2b3f`) and `decorations` (tag `d9f1087b`), and `pedlook` gives an outfit's dyes to its hair, its prints to `LookPart::decorations` and its tattoos to `Outfit::tattoos`.

`hairtone::display` uses the power 0.7, fitted to the game's own picture of Lucia's hair (`crates/sixng-core/src/hairtone.rs`).

A material's `extras.values` in the GLB name six constants of its shader that a renderer needs beside the textures: `emissivemultiplier`, `7ab0fd74`, `823d5749`, `bumpiness`, `1c250a16` and `2054b735` (`crates/sixng-core/src/export.rs`).

Its `.git` folder is left out.
