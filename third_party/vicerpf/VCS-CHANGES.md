# Changes for Vice City Studio

This is [vicerpf](https://github.com/0x000NULL/vicerpf) 0.3.0 by Ethan Aldrich (MIT), commit `62e74ffe65a8e58dc17b4f789e8894d5fab30143`, with these changes:

A raw resource file in a mod may end with a 16-byte tag, `VCSVIRT\0` and the size of its virtual block as a u64. Its physical block can then be another length than the entry's, which models with more or fewer vertices need. See `virtual_tag` in `core/src/write.rs`, and `src/modpack.rs`.

Taking an edited XML of a large PSO resource back is faster: items added to arrays of plain values are put in all at once, and line numbers are worked out only for messages. The vehicles' recipes (`lights_and_vehicleinfo.zmt`, 129 MB as XML) took over ten minutes, now seconds. See `grown` in `src/pso.rs`.

`convert --wheels <parts>` writes only the wheels of a vehicle, as a recipe of these parts has them, for the preview of the Wheel Editor. The rims and tyres come in pieces, one for each number that the paints tell apart (`by_paint`, `Geometry::paint`). The wheels follow the size features' track, camber and rim offset too. See `stand` in `src/vehicle.rs`.

Its `.github` folder is left out.
