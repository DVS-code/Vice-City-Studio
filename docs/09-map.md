# Map Editor

Shows the whole map of the game, and lets you move, copy, remove and add what stands on it.

The first time, press **Open the map**. It is read once, which takes 10 to 20 minutes. After that it opens in seconds.

## Looking around

- Drag to look. **W A S D** fly, **Q** and **E** go down and up, Shift is faster. The wheel changes the speed.
- **Place** goes to coordinates (`x, y` or `x, y, z`) or into an interior by its name. A click on the small map goes there too.

## Layers

**Roads**, **Lights**, **Sea**, **Collision** and **Navigation** are drawn over the world. Collision is what the game lets you stand on and bump into. Navigation is where people walk.

## Level of detail

- **As in the game** shows each object in the detail the game uses at that distance. **Detail distance** brings the full models in sooner or later.
- **Full models only**, **LOD** and **SLOD 1** to **SLOD 4** show one level alone. The SLOD levels are the simple models used for the far distance.

## Editing

- Click an object to select it. Move, turn or resize it with the arrows, rings and boxes, or type numbers on the right.
- **Model** adds another: search for it, and it is put where the middle of the view points.
- **Duplicate** (Ctrl+D), **Put on ground**, **Delete** (Del) and **Reset** are on the right. Ctrl+Z and Ctrl+Y undo and redo.
- **Save**, then **Install in game**.

## Your own models

Under **Add object**, **Your own model (.glb)…** puts in a model you made, for example in Blender. With enough of them, and the game's own objects around them, you can build a place of your own, such as a new island.

1. In Blender, export the model as **glTF Binary (.glb)**. 1 Blender unit is 1 metre, and the model's origin is the point it stands on.
2. Press **Add object**, then **Your own model (.glb)…**, and pick the file. It is put where the middle of the view points. Move, turn, resize and duplicate it like any other object.
3. **Save** builds it into the mod, then **Install in game**.

The .glb is copied into the mod's folder. When you export it again to that copy, the next save builds it again.

What to know:

- It is drawn in the game's grey concrete: the colours and textures of the .glb aren't used yet.
- It has no collision yet. You walk and drive through it, so it can't be a floor to stand on.
- The game draws it to 300 metres away.

## What to know

- The collision of buildings and of the ground is in files of its own and stays where it was: a moved house leaves an invisible one behind, and you walk through the new one. Trees, street furniture and other small objects bring theirs along.
- The map's archive is 76 GB. Installing a map mod makes a second, changed copy of it, so that much must be free on the drive of the mods folder. It takes a few minutes.
- The work folder grows as you look around, because the models are kept there. It can be deleted at any time; [Game Setup](02-setup.md) says where it is.
