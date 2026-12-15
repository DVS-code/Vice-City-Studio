# Changes for Vice City Studio

This is [vicerpf](https://github.com/0x000NULL/vicerpf) 0.3.0 by Ethan Aldrich (MIT), commit `62e74ffe65a8e58dc17b4f789e8894d5fab30143`, with these changes:

A raw resource file in a mod may end with a 16-byte tag, `VCSVIRT\0` and the size of its virtual block as a u64. Its physical block can then be another length than the entry's, which models with more or fewer vertices need. See `virtual_tag` in `core/src/write.rs`, and `src/modpack.rs`.

Taking an edited XML of a large PSO resource back is faster: items added to arrays of plain values are put in all at once, and line numbers are worked out only for messages. The vehicles' recipes (`lights_and_vehicleinfo.zmt`, 129 MB as XML) took over ten minutes, now seconds. See `grown` in `src/pso.rs`.

`convert --wheels <parts>` writes only the wheels of a vehicle, as a recipe of these parts has them, for the preview of the Wheel Editor. The rims and tyres come in pieces, one for each number that the paints tell apart (`by_paint`, `Geometry::paint`). The wheels follow the size features' track, camber and rim offset too. See `stand` in `src/vehicle.rs`.

An item can be added to an array of references (the objects of a map file) whose last item holds lists of its own: it is made from the last one that doesn't. See `Arr::from` in `src/pso.rs`.

An array of 64-bit ids is shown in XML beside its header (`items`), and ids added there are added to it. The list of the type files that a map file needs has such an array beside it, one id for each. See `more_ids` in `src/pso.rs`.

A resource can be added to an archive, as a new entry, when its file says where its virtual block ends (the tag above): it takes the location record of the archive's first resource of its type, with the sizes of its own blocks, and that resource's inline columns (the group tag 0x90456C0FBC4D5746 among them) and arrays (the list of what it depends on among them); it has a hash32 only when that resource has one. Contents that end with `VCSLIKE\0` and an entry's name hash, before the tag above, take those of that entry instead (`like_tag`): the Map Editor names the model it copies. `add` reads the tag too. The Map Editor adds the user's own models this way. See `plan` in `core/src/write.rs`.

Its `.github` folder is left out.
