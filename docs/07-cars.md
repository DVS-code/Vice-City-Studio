# Car Converter

Puts a car model of your own, or one from the internet, onto a car of the game.

1. Choose the model (`.glb`, `.gltf`, `.obj` or a `.zip` with one).
2. Choose the game car it replaces, the donor. The best matches by wheels and body are listed first; **Other vehicle** takes any.
3. Press **Convert and open in the Part Editor**. In the [Part Editor](06-parts.md) you can still move or remove parts.
4. Save and install it like any other mod.

## Cars from Forza Horizon 6

If you have Forza Horizon 6 on this PC, its cars can be put into GTA VI directly: press **Forza Horizon 6…**, pick a car and go on with step 2. Nothing has to be unpacked or prepared. If the game isn't found by itself, choose its folder at the bottom of the list.

- You get the car as it is sold, without body kits, with its interior.
- Doors, bonnet and boot open if they do in Forza.
- Badges, stickers and stitching are pictures in Forza, so they are left out.
- Forza keeps the size of the tyres elsewhere. It is worked out from the wheel arches; if a car stands too high or too low, choose **To the wheels, same proportions**.
- Many Japanese and British cars have the steering wheel on the right. The driver still sits where the donor's does.
- Forza's files are only read. The cars belong to its makers: use them for yourself and don't share the converted mods.

A car's `.zip` from `media\Cars` can also be opened in the [3D Viewer](03-viewer.md), or added as a part in the [Part Editor](06-parts.md).

To change a car of the game instead, see [Cars in Blender](07-editing-cars.md).

## Preparing the model

Export the **whole car as one** `.glb`, exterior and interior together. Collections in Blender make no difference, but names do:

- **Names say what a thing is.** The app looks for words in the names of materials and objects: `paint` or `body`, `glass` or `window`, `wheel`, `tyre` or `rim`, `headlight`, `taillight`, `interior`, `chrome`, `rubber` and so on. What a material's name says counts most.
- **What should open** has to be an object of its own: each door with `door` in its name, the bonnet with `bonnet` or `hood`, the boot with `trunk`, `tailgate` or `bootlid`. A car that is one single mesh works too, but nothing on it opens.
- **Leave the wheels in.** They are used to find the car's size and place, and are then exchanged for the donor's.
- **Only one level of detail.** Delete the simpler copies that game models often bring along (`LOD1`, `LOD2`).
- **FBX** has to be saved as `.glb` first, with Blender for example.

## What it does

The model is turned to face forward, scaled and set on the donor's wheels. Paint, glass and the rest go to the donor's matching materials. It is made lighter for each level of detail, for close up and far away.

## What stays the donor's

- the rims and tyres
- handling, seats, sound and number plate
- what you bump into, and the shape in ray-traced reflections

The donor's own spoilers, skirts, splitters and other add-ons are hidden, because they would stick out of the new body. Fitting one in a tuning shop therefore shows nothing.

The textures of the model aren't carried over.
