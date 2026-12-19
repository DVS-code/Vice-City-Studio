# Cars in Blender

How the game's cars are put together, which tool to use, and how to change a car or its interior in Blender.

## Which tool for what

- **Move, hide or exchange parts**: the [Part Editor](06-parts.md). It needs no Blender.
- **Put a car of your own into the game**: the [Car Converter](07-cars.md). It takes the whole car as one `.glb`.
- **Reshape a car of the game**, outside or inside: [Model Swap](10-model-swap.md), as described here.

**Export GLB** in the [Vehicle Browser](05-vehicles.md) is for taking a car out of the game, to render it for example. To bring changes back in, use the export button of Model Swap.

## How a car of the game is made up

Forza has a file for each part. Here one file holds nearly the whole car: body, doors, glass, lights, seats, dashboard, steering wheel and engine. So there is one `.glb` to edit, and the interior is in it.

The same car comes three times, for three distances:

- `elegy_hi.zft` is the car up close. Start with this one.
- `elegy_mid.zft` and `elegy.zft` are what you see from farther away.

Not in these files:

- **Wheels** are shared by all cars. You see them in Blender, so that you know where they sit, but changes to them aren't taken.
- **Tuning parts** (bumpers, bonnets, spoilers, skirts) are files of their own, such as `elegy_body_kit_widearch_bumf_l_01_hi.zft`. A car can come with some of them already fitted.

## Step by step

1. In the [Archive Browser](04-archives.md) open `levels.rpf`, then `levels`, `americas`, `vehicles` and the car's class, such as `vehicles_cars_sport.rpf`. Type the car's name into the filter, choose the file that ends in `_hi.zft` and press **Swap: replace this**.
2. In Model Swap press **Export glTF to edit**. The folder with the `.glb` opens.
3. In Blender: **File**, **Import**, **glTF 2.0**. Make your changes.
4. **File**, **Export**, **glTF 2.0**, with the format **glTF Binary (.glb)**. Give it a new name, or the next export writes over it.
5. Back in Model Swap choose **This model, edited as glTF** and your file. Press **Build and check**.
6. Do the same for the `_mid` file and the one without an ending, with the same mod name. Otherwise the old car shows from farther away.
7. Press **Install** once, at the end.

Cars lie in the game's largest archive. The first install writes a new copy of it, which takes some minutes and about 76 GB of free space. Later installs and uninstalls change only what they need in that copy and take seconds.

## Rules in Blender

- **Anything goes**: moving points, adding and deleting them, or exchanging the whole exterior. The app sees by itself whether the mesh was rebuilt, so there is nothing to tick any more.
- **Export the whole car**, not only what is selected. What isn't in the file is taken off the car.
- **Leave the car where it is**, at its size and facing the same way. Leave the skeleton alone.
- **Materials decide what a piece is made of.** The car's own are called `drawable0_shader0`, `drawable0_shader1` and so on. Give every new piece the one of a part that should look the same: the paint, the glass, the leather. A piece with a material of your own takes the one of the piece nearest to it.
- **New points move with the old ones nearest to them.** Build a new door where the old door was, and it opens like it. Bone weights made in Blender aren't used.
- **Up to 65,535 points and 65,535 triangles for each material.** Sharp edges and UV seams count extra. If it is too much, Model Swap says which material; make that one lighter with Blender's **Decimate**.
- With modifiers, open **Data**, **Mesh** in the export window and tick **Apply Modifiers**. Leave **Compression** off.

## What stays as it was

- Textures and colours: a piece uses the game's material, with your UVs.
- What you bump into, and the shape in ray-traced shadows and reflections.
- The outline from far away, until the `_mid` and the plain file are changed too. The `_mid` file holds some coarser versions that always keep their old shape.

## Common questions

- **One .glb, or every part on its own?** One, with the whole car. Collections in Blender make no difference.
- **I exchanged the whole exterior. Does that work?** Yes. The old pieces go when they aren't in your file, and the new ones take the materials you gave them.
- **Does it work for interiors?** Yes, seats and dashboard are in the same file and work the same way.
- **The new piece has the wrong colour or is see-through.** It has the material of another part. Give it the material of a part that looks right and export again.
- **The change doesn't show.** The car may be wearing a tuning part over it, or you are far enough away to see the `_mid` file.

Tested in the game with files from Blender 4.2: a moved seat, new pieces and removed body panels.
