# Car Converter

Puts a car model of your own, or one from the internet, onto a car of the game.

It goes in four steps, shown at the top of the page. **Next** and **Back** move between them, or click a step.

1. **Import**: choose the model (`.glb`, `.gltf`, `.obj`, a `.zip` with one, or a pack of FiveM or Need for Speed cars). A `.glb` with the car broken down into parts works best: see **Preparing the model** below.
2. **Configure**: choose the game car it replaces, the donor. The best matches by wheels and body are listed first; **Other vehicle** takes any. Under **How it fits** choose how it is scaled, and tick **Swap ends** when its front comes out at the back.
3. **Materials**: every material of the model is listed with its colour, how many triangles use it, and the finish of the game car it gets: paint, glass, headlight, tail light, metal, rubber, plastic or livery. The converter's own choice is already set; change it where it guessed wrong. **None (left out)** leaves those parts out of the car, an interior you don't want for example. **Part classes** in the preview shows the finishes in colour.
4. **Build**: check the summary and press **Convert and open in the Part Editor**. In the [Part Editor](06-parts.md) you can still move or remove parts. Save and install it like any other mod.

## Going on with a saved car

A car you converted and saved is not converted again. Open it as it was saved:

- on the Car Converter, under **Saved conversions**: pick it and press **Open in the Part Editor**. **All saved mods…** lists every one;
- or in the Part Editor, with **Open saved** at the top.

Change it, then save and install it again.

## Cars from Forza Horizon 6

If you have Forza Horizon 6 on this PC, its cars can be put into GTA VI directly: press **Forza Horizon 6…** in the Import step, pick a car and go on with **Configure**. Nothing has to be unpacked or prepared. If the game isn't found by itself, choose its folder at the bottom of the list.

- You get the car as it is sold, without body kits, with its interior.
- Doors, bonnet and boot open if they do in Forza.
- A car with a livery of its own in Forza (race and drift cars: numbers, sponsors, window banners) keeps it, on the paint and on the windows. It shows up close and from a few metres; far off the car is plain. It needs a donor whose models have the game's sticker material: on some cars only the closest model has it, and then the livery shows only with the camera right at the car (the build's notes say so). Badges and stitching are still left out.
- Forza keeps the size of the tyres elsewhere. It is worked out from the wheel arches; if a car stands too high or too low, choose **To the wheels, same proportions**.
- Many Japanese and British cars have the steering wheel on the right. The driver still sits where the donor's does.
- Forza's files are only read. The cars belong to its makers: use them for yourself and don't share the converted mods.

A car's `.zip` from `media\Cars` can also be opened in the [3D Viewer](03-viewer.md), or added as a part in the [Part Editor](06-parts.md).

## Cars made for FiveM (GTA V)

Choose the pack as you downloaded it (`.zip`, `.rar` or `.7z`) in the Import step. If it is unpacked already, choose the car's `.yft` file and leave its `.ytd` beside it. A pack with several cars, or a car with liveries, asks you which to take. Then go on with **Configure**.

- You get the body with its interior, glass and lights. Doors, bonnet and boot open.
- **Livery**: the car's own liveries can be printed on its paint. Like every livery it shows up close; far off the car is plain, in its paint colour.
- The wheels, brakes, handling, seats and sound are those of the game car you choose, not the pack's. Badges and number plates are left out.
- The pack's scripts are never run, and its files are only read.
- **It can't be read?** Some makers lock their cars for FiveM (asset escrow), and those can't be converted. Packs for GTA V's story mode (a `dlc.rpf`) and for GTA V Enhanced aren't read either: look for the car's FiveM version for the older game.
- The cars belong to their makers: ask before you share a converted one.
- This converter has not been tested in the game yet.

## Cars from Need for Speed Unbound

This takes the packs of exported models that people share, where every part of a car is an `.fbx` file of its own (`car_bmw_m3e46_2003_hood_seta_mesh.fbx`). Choose the pack's `.zip` in the Import step: it isn't unpacked, so a very large one is no problem. Search for a car, pick it, and go on with **Configure**. If the pack is unpacked already, choose any `.fbx` of the car.

- You get the car as it is sold, without the tuning shop's parts, with its interior. Bonnet, boot and the front doors open; the rear doors only on some cars.
- It comes without pictures: paint, glass, lamps, chrome and plastic get the finishes of the game car you choose. Badges and number plates are left out.
- Parts that move in Need for Speed, such as pop-up headlights and some rear wings, are left out, because the files don't say where they belong. A car with pop-up headlights has holes there.
- The tyres aren't in the files. Their size is worked out from the wheel arches; if a car stands too high or too low, choose **To the wheels, same proportions**.
- The game's own files can't be read, only such exported models. Other `.fbx` models have to be saved as `.glb` first.
- The cars belong to the game's makers: use them for yourself and don't share the converted mods.
- This converter has not been tested in the game yet.

To change a car of the game instead, see [Cars in Blender](07-editing-cars.md).

## Preparing the model

Export the car as a **`.glb`**, exterior and interior together, **broken down into parts**: the body, each door, the bonnet, the boot, the glass, the lights and the wheels each an object of their own. Don't join it into one mesh, and don't use `.obj` for it.

A car joined into one mesh (what an `.obj` export usually is) still converts, but:

- **nothing on it opens**: doors, bonnet and boot stay shut, because there is no door to hang on the car's hinges;
- **its paint can come out patchy**, with dirt-like blotches, because body, glass and trim can't be told apart.

The same car exported as a `.glb` in parts comes out right. The Car Converter warns you when a model is an `.obj`, is one single part, or has no door, bonnet or boot.

Collections in Blender make no difference, but names do:

- **Names say what a thing is.** The app looks for words in the names of materials and objects: `paint` or `body`, `glass` or `window`, `wheel`, `tyre` or `rim`, `headlight`, `taillight`, `interior`, `chrome`, `rubber` and so on. What a material's name says counts most.
- **What should open** has to be an object of its own: each door with `door` in its name, the bonnet with `bonnet` or `hood`, the boot with `trunk`, `tailgate` or `bootlid`. A car that is one single mesh works too, but nothing on it opens.
- **Leave the wheels in.** They are used to find the car's size and place, and are then exchanged for the donor's.
- **Only one level of detail.** Delete the simpler copies that game models often bring along (`LOD1`, `LOD2`).
- **FBX** has to be saved as `.glb` first, with Blender for example. Only the parts of Need for Speed cars are read as they are.

## What it does

The model is turned to face forward, scaled and set on the donor's wheels. Paint, glass and the rest go to the donor's matching materials. It is made lighter for each level of detail, for close up and far away.

## A new car instead of a replacement

**Add it as a new car instead** makes the converted car a car of its own, which you spawn by its own name. It is built on the game car you choose and keeps its handling, sounds and damage. The game car stays as it is. See [Adding cars without replacing a stock model](18-add-on-vehicles.md).

## What stays the donor's

- the rims and tyres
- handling, seats, sound and number plate
- what you bump into, and the shape in ray-traced reflections

The donor's own spoilers, skirts, splitters and other add-ons are hidden, because they would stick out of the new body. Fitting one in a tuning shop therefore shows nothing.

The textures of the model aren't carried over. Its paint, glass and the rest are plain, in the donor's finishes. The one exception is a livery: a material whose name has "livery" in it and that has UVs and a picture (the base colour texture of a .glb) gets the finish **livery** and is printed with that picture. A car has one livery picture.

## Its UVs

A converted car opens in the [UV Editor](09-uv-editor.md) with **Open converted car**. Its plain parts have all their points in one spot on the texture, so a picture on them shows one colour: select the islands and press **Flatten** first.
