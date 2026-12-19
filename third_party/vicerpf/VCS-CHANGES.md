# Changes for Vice City Studio

This is [vicerpf](https://github.com/0x000NULL/vicerpf) 0.3.0 by Ethan Aldrich (MIT), commit `62e74ffe65a8e58dc17b4f789e8894d5fab30143`, with these changes:

A raw resource file in a mod may end with a 16-byte tag, `VCSVIRT\0` and the size of its virtual block as a u64. Its physical block can then be another length than the entry's, which models with more or fewer vertices need. See `virtual_tag` in `core/src/write.rs`, and `src/modpack.rs`.

Taking an edited XML of a large PSO resource back is faster: items added to arrays of plain values are put in all at once, and line numbers are worked out only for messages. The vehicles' recipes (`lights_and_vehicleinfo.zmt`, 129 MB as XML) took over ten minutes, now seconds. See `grown` in `src/pso.rs`.

`convert --wheels <parts>` writes only the wheels of a vehicle, as a recipe of these parts has them, for the preview of the Wheel Editor. The rims and tyres come in pieces, one for each number that the paints tell apart (`by_paint`, `Geometry::paint`). The wheels follow the size features' track, camber and rim offset too. See `stand` in `src/vehicle.rs`.

An item can be added to an array of references (the objects of a map file) whose last item holds lists of its own: it is made from the last one that doesn't. See `Arr::from` in `src/pso.rs`.

An array of 64-bit ids is shown in XML beside its header (`items`), and ids added there are added to it. The list of the type files that a map file needs has such an array beside it, one id for each. See `more_ids` in `src/pso.rs`.

A resource can be added to an archive, as a new entry, when its file says where its virtual block ends (the tag above): it takes the location record of the archive's first resource of its type, with the sizes of its own blocks, and that resource's inline columns (the group tag 0x90456C0FBC4D5746 among them) and arrays (the list of what it depends on among them); it has a hash32 only when that resource has one. Contents that end with `VCSLIKE\0` and an entry's name hash, before the tag above, take those of that entry instead (`like_tag`): the Map Editor names the model it copies. `add` reads the tag too. The Map Editor adds the user's own models this way. See `plan` in `core/src/write.rs`.

`convert <entry> --from <file>` converts a mod's version of an entry: its contents come from the file (the tag above read), and the rest, its name and the textures and names it refers to, from the archive. The UV Editor reads converted cars this way. See `from_file` in `src/convert.rs`.

A resource's contents may end with `VCSDEP\0\0` and a texture's hash, any number of times, before the tags above: the texture goes into the archive's chunk 4 and into the entry's own list of what it depends on, so the game streams it with the entry. This works for new entries and for replaced ones. Chunk 4 is `{u32 count, u32 kind, u64 sorted hashes}`; its kind is 2 in the props archives and 1 in the vehicles' (vehicles_cars_coupe.rpf), and either is kept as it is. See `dep_tags` and `own_deps` in `core/src/write.rs`.

An added entry is stored in the form (resource or plain file) of the entry its `VCSLIKE` tag names, not that of the archive's first entry of its type: vehicle_metadata.rpf's first .zmt is a PSIN file and every vehicleinfo a resource, and an added vehicleinfo stored as a file crashed the game. See `liked_form` in `plan`, `core/src/write.rs`.

`mod addon <game> --like <donor> --name <new> -o <mod>` writes an add-on vehicle into a mod folder: a copy of a stock vehicle under a new model name (at most as long as the donor's), every file added beside the donor's, and built models of the donor (`--models`) used in place of its own, its add-on parts included. The vehicle index and the class manifest get a new converted form, `<entry>.vcsadd` (JSON: `root_files` for vehiclecontent.zmt, `models` for vehicles_<class>.zmt), which every installed mod's are applied from, in load order, so add-on mods merge. `checksum` in `src/pso.rs` is `pub(crate)` for it. See `src/addon.rs`, and the `.vcsadd` arm of `src/unconvert.rs`.

`convert --wheel-models <folder>` draws vehicles with the wheel models of that folder (`<name><level>.zdr`, read with the tag above) in place of the archive's: the Wheel Editor's pictures of a mod's own rims and tyres. See `WHEEL_FILES` in `src/vehicle.rs`.

Several mods can change one PSIN file or PSO resource through `.xml` files; before, the second mod was refused. Each file is compared with the game's own, what each changed is put together, and the later mod wins where two changed one value. Map and type files take the items every mod adds, and the boxes of a map file are as large as any mod made them. For other entries only one mod may add items, since the game finds them by number. See `merge` in `src/pso.rs`.

Its `.github` folder is left out.
