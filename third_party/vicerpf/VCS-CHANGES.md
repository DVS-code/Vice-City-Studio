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

A `.vcsadd` beside any other file holds `{"words": [[offset, was, now], ...]}`: u32s changed where they are, every installed mod's in load order, refused when the game's file doesn't have `was` there. The sound table of which car sounds how is changed this way. See `words` in `src/unconvert.rs`.

`convert --wheel-models <folder>` draws vehicles with the wheel models of that folder (`<name><level>.zdr`, read with the tag above) in place of the archive's: the Wheel Editor's pictures of a mod's own rims and tyres. See `WHEEL_FILES` in `src/vehicle.rs`.

Several mods can change one PSIN file or PSO resource through `.xml` files; before, the second mod was refused. Each file is compared with the game's own, what each changed is put together, and the later mod wins where two changed one value. Map and type files take the items every mod adds, and the boxes of a map file are as large as any mod made them. For other entries only one mod may add items, since the game finds them by number. See `merge` in `src/pso.rs`.

A `.vcsadd` beside a PSO resource can also name the items it changes: `{"copies": [...], "lists": [...], "values": [...]}`, where a path goes from the root by member and `[<name's hash>]` is the item of an array with that name. `copies` adds a copy of an item under a new name with some values and lists of its own, `lists` replaces a list of hashes (it can be emptied, and an empty one filled), `values` one value; `was` must be what the game has, else the file is refused as made for another version. They go straight into the data, and those of several mods are put together, the later mod's where two change the same thing. An edited XML that changes only values and lists of hashes takes the same way, so the vehicles' recipes (130 MB as XML) go in within a second or two. See `src/pso/items.rs` and the PSO arm of `src/unconvert.rs`.

`vehicles <game> -o <json>` writes what Vice City Studio needs of all vehicles at once, straight from the data: recipes and parts, rims and tyres, light records with their groups of lamps, the light models, and the tuning options with the model, the bone and the hidden bones of each, and the paints of the bodies (`paints`: each paint part with its slot, layer, palette and colour, and the sets that hold some). `--with <mod folder>` reads it as that mod changes it. See `src/pso/cars.rs`.

`convert --wheels <parts> --with-vehicle` writes the whole vehicle with those wheels instead of the wheels alone. See `WITH_VEHICLE` in `src/convert.rs`.

A PSO resource that grows has its virtual block padded to whole 64 KiB. The game gives a virtual block two pieces of memory, its whole 64 KiB parts and the rest, and they need not be neighbours; the line between them moves with the size, and a list across it crashed the game while loading. `verify --deep` and every install refuse a resource with a list across the line, and a mod's file that says where its virtual block ends (the tag above) is padded on the way in. See `one_block` and `across` in `src/pso.rs`, and `settled` in `src/modpack.rs`.

What is added to a PSO resource starts where a struct of its region would: a region is an array of its type, and the game walks it from its first byte to its last by the struct's size. It was put at a multiple of 16, which left a region of 24 or 40 byte structs with bytes between two of them. A region that would not be whole is refused. See `Doc::unit` in `src/pso.rs`. mods.json says which `writer` built the archives, and those of an earlier one are built again instead of being taken for unchanged. See `WRITER` in `src/mods.rs`.

`mod addon --changes <json>` gives the new vehicle's own data the changes of such a `.vcsadd`, written for the donor's names, and `--info-only` writes that data again without the models. See `src/addon.rs`.

`mod addon` gives the new vehicle handling of its own: `vehiclehandling.zmt.vcsadd` (`{"handling": [{"like", "name", "values": [{"at", "now"}]}]}`) puts a copy of the donor's entry, with numbers of its own, at the end of the game's, and the new vehicleinfo names it for the body and for the engine. `--sound <hash>` names another car whose sound it has. A PSIN file takes `.vcsadd` files and XMLs together, the XMLs first. See `src/pso/handling.rs`.

A texture can be added to a texture store: `<store>.ttpf/<16 hex digits>.new.png` (or `.dds`). It takes the descriptor bits of a texture of its shape, and a key that isn't the store's own number (`_i_n`: `key & n == i`) is refused. See `added` in `src/ttpf.rs`.

A label can be added to a text table through its JSON, not only changed. See `apply` in `src/texttable.rs`.

A `.vcsadd` beside `data/sticker_layout_presets.zmt` holds `{"sticker_places": [{"like", "shape", "name", "at", "size"}]}`: a place on the glass more, made after one of the game's, with its middle and size in the glass's UVs. Those of several mods are put together. See `add_place` in `src/addon.rs`.

`{"records": ["<file>"]}` in a `.vcsadd` puts every record of another resource at the end of the list of this one. `mod addon` puts a new car into the game's list of all vehicles so. See `records` in `src/pso/items.rs`.

`mod addon --title <name> --maker <maker>` gives a new car a name of its own in the game's 13 languages, under labels of its own (`labels` in `src/pso/handling.rs`), and makes the pools larger that the game keeps vehicles' models in (`data/gameconfig.zmt`; two cars of one donor filled them, and the game stopped while loading). A `.vcsadd` with `words` can be beside a PSIN file too. Donors whose name the game writes in capitals work, and so do donors' parts that are plain models (`.zdr`). `stickers --free` is gone.

An archive that is a file of its own is rebuilt with 1 MiB of room after its TOC (`SPARE` in `core/src/write.rs`), so later patches fit. Patches wait in memory up to 1 GiB (`HELD` in `src/modpack.rs`), and an install stops before it starts when the drive has too little room (`free_space`).

`--small` with `mod install`, `mod uninstall` and `mod redeploy` writes the rebuilt archives as sparse files that hold only what the game's own don't. Only Vice City Studio's mod loader (version 5 on) can serve them. See `core/src/thin.rs`.

`vehicles` also writes the colour of every shine (tint) and the parts that say what a paint is like, by their slots. See `FINISH` and `SHINE` in `src/pso/cars.rs`.

`mod addon` gives the new vehicle's skeletons numbers of their own (`own_skeletons` in `src/model.rs`), and refuses a name of which a record's hash is in the game's list of all vehicles already (`same_records` in `src/pso/items.rs`).

An install, uninstall or redeploy stops before it builds anything when a running game has one of the archives open, or Vice City Studio's loader in it its log: the loader shares the archives for deleting. An archive is built again when the game's own file it is of has another length or time (`game_archives` in mods.json). See `in_the_way` and `archive_inputs` in `src/mods.rs`.

An install puts the true count of vertices into a mod's models (`recount` in `src/model.rs`): files Vice City Studio wrote up to 0.7.0 have the old mesh's, and the game's light went black around them.

A sound of another length than the one it replaces gets its last sample's number too (`last_sample` in `src/awc.rs`), as the game's own have it.

Its `.github` folder is left out.
