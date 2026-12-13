# Changes for Vice City Studio

This is [vicerpf](https://github.com/0x000NULL/vicerpf) 0.3.0 by Ethan Aldrich (MIT), commit `62e74ffe65a8e58dc17b4f789e8894d5fab30143`, with one change:

A raw resource file in a mod may end with a 16-byte tag, `VCSVIRT\0` and the size of its virtual block as a u64. Its physical block can then be another length than the entry's, which models with more or fewer vertices need. See `virtual_tag` in `core/src/write.rs`, and `src/modpack.rs`.

Its `.github` folder is left out.
