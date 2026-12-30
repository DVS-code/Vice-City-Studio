# Map Editor

Shows the whole map of the game, and lets you move, copy, remove and add what stands on it.

Press **Open the map**. The map is read once, the first time the app starts (see [Reading the game ahead](02-setup.md#reading-the-game-ahead)). That takes about 10 minutes on our test PC, 10 to 20 on a slower one. When it is done, the map opens in seconds. If you open it before then, it waits for the reading to finish.

The first time you look at a part of the map, its models are prepared, which takes from a few seconds to about two minutes, depending on how much is there. After that, that part shows in a few seconds.

## Looking around

- Drag to look. **W A S D** fly, **Q** and **E** go down and up, Shift is faster. The wheel changes the speed.
- **Go to** takes you to coordinates (`x, y` or `x, y, z`) or into an interior by its name, or the number it has when its name isn't known. It also finds objects: type a part of an object's name and pick one from the list, nearest first. Objects placed in groups, such as most trees, and those inside interiors aren't listed. A click on the small map goes there too.

## Layers

**Roads**, **Lights**, **Sea**, **Collision**, **Navigation** and **Traffic nodes** are drawn over the world. Collision is what the game lets you stand on and bump into. Navigation is where people walk. Traffic nodes are what cars drive along. The last three can be changed (see below).

**Interiors** shows the rooms inside buildings. **Story changes** shows what the story puts into those rooms for a while, such as wrecks and rubble; it is off, since you don't see that in free play.

## How the view is drawn

Objects show their bumps, shine, metal, glass and glow, and the ground its grass, sand and asphalt. Rooms are lit by their own lamps, floors mirror what is in the picture, and at night the street lights nearest to you light what is below them.

Keep the camera still for a moment and the picture gets finer: softer shadows, smooth edges, and darker corners where little of the sky is seen. When it is done nothing is drawn until something changes. While you fly, a slow graphics card leaves out the darker corners, the glow around bright lights and most reflections by itself.

The game lights things its own way, so expect it to look a little different there.

## Ray traced pictures

**Ray traced** draws the view with real light: lamps that light the room, reflections in floors and glass, and soft shadows. Move the camera as always; once it rests, the picture is drawn over the view and gets cleaner the longer you wait. After a long way it may begin again once, when everything near has been read. **Save picture** saves it as a PNG.

It needs a graphics card with DirectX 11. The first picture of a place takes the longest, because its materials are read then. The game itself lights things its own way, so expect it to look different there.

## Time of day

**Time of day** below the layers moves the sun, and the sky, haze and light change with it: a low sun from the east in the morning, a golden one at about 19:30, and from about 20:00 to 6:00 the night, with the street lights on. The clock is that of a summer day in Vice City: the sun is highest at 13:00.

**Shadows** below it: objects cast shadows in the sun, and see-through parts such as leaves and fences let it through. They reach about 600 metres around you, farther objects are lit without them. The box also switches the shadows of lamps and the darker corners. Turn it off for a faster view on a slow graphics card.

## Level of detail

- **As in the game** shows each object in the detail the game uses at that distance. **Detail distance** brings the full models in sooner or later.
- **Full models only**, **LOD** and **SLOD 1** to **SLOD 4** show one level alone. The SLOD levels are the simple models used for the far distance.

## Editing

- Click an object to select it. Move, turn or resize it with the arrows, rings and boxes, or type numbers on the right.
- **Add object** adds another: search for it, and it is put where the middle of the view points. The list shows a picture of each model.
- The game has some objects several times on one spot. They change together.
- **Duplicate** (Ctrl+D), **Put on ground**, **Delete** (Del) and **Reset** are on the right. Ctrl+Z and Ctrl+Y undo and redo.
- **Save**, then **Install in game**.

## Changing an asset

Click an object and press **Edit asset**. It opens alone on a grey stage, ray traced.

- **Drag** to turn it, drag with the right button to move it, and use the wheel to zoom.
- Click a part of it, or pick a material from the list on the right. Then change its colour, picture, bumps, roughness, metal and glow, or draw it as glass or with holes.
- **Edit in Blender** opens it in Blender on this PC. Change the shape and save there (Ctrl+S), and the model here follows. **Replace with a file…** takes another model in its place.
- Ctrl+Z and Ctrl+Y undo and redo.
- **Use in the map** puts it in the place of the object you clicked. **Use for all … of them** does that for every copy on the map.

Then **Save** and **Install in game**. The result is a model of your own (see [Your own models](#your-own-models)), so it needs version 1.0.2.1 of the game to be more than a stand-in for a small prop. It has one level of detail, and moving parts of the game's model no longer move. What people bump into is a box around small things and up to 16 boxes for larger ones; **Solid** changes that.

## Redoing the inside of a building

1. Press **Go to** and pick an interior, or fly into one. The **Interior** card on the right tells how many things and rooms it has.
2. **Clear this room** or **Clear all rooms** takes the furniture out, that of every group too. Walls, floors, doors, windows, curtains, stairs and lamps on walls and ceilings stay. The editor goes by the names of things, so look around after it: click what is left over and delete it, or undo with Ctrl+Z.
3. **Clear leftover collision** takes away what still blocks the way: built-in furniture has its collision in a file of the building, and you would bump into nothing. Press it again when you have taken out more.
4. **Add object** puts in things of the game or your own models. They become a part of the room they stand in.
5. **Save**, then **Install in game**. **Put everything back** makes the interior the game's again.

**Groups** lists things the game shows or hides together, for example before and after a mission. They are other versions of the room, and the game may show several of them. **Clear** empties all of them, whether you see them in the editor or not.

What to know:

- Some homes have two versions, one of them for after the end of the story. Change both if you want to see your work in both.
- Your own models in an interior need version 1.0.2.1 of the game.
- The game puts some things there itself while it runs, on top of what you build: the weapons on a wall, pool balls and cues, weights in a gym, lift cars. The editor can't take those out.
- The light of a room comes from its lamps' models. Hiding a lamp, or a model whose name ends in `_lp`, makes the room darker.
- What was never meant to be seen can look odd once it is bare: under the car turntable of the garage in Brickell Key the floor has yellow and violet paint. Put something over it.
- Cars parked in a garage, and things a mission puts there, are not part of the building and stay.
- Tested in the game so far: one building, the garage and office in Brickell Key, emptied completely, with a stool of the game and a display case of our own put in. Other buildings may hold surprises: start with one room, and please report what you see.

## Where people walk

With **Navigation** on, the ground people walk on is drawn in pieces.

- Tick **People walk around my changes** and the walking ground follows what you do on the map. What you add is cut out of it, so people go around. Where you move or delete something, the ground is closed again.
- Click a piece of ground and press **Block it** to keep people off it. It turns red. Click it again and press **Let people walk here** to undo that.
- **Save** puts the changed pieces of the map into the mod, and tells you about anything it left as it was.

What to know:

- People only go around things that are solid. Flat signs and similar objects have nothing to bump into, so the ground under them stays.
- People don't walk on top of what you add: a platform, a bridge or stairs of your own get no walking ground.
- Kerbs and other things up to 35 cm high are stepped over.

This hasn't been tested in the game yet, so please report how people move.

## Taking collision out

A deleted or moved house leaves its collision behind: an invisible wall. With **Collision** on you can take it out.

1. Click the wall. Its size is shown on the right.
2. Press **Take this surface out**, or **Take out all joined to it** for everything connected to it. Point at that button to see how much that is.
3. What is taken out turns red. Click it and press **Put it back** if it was too much.

Mind the size before you take out ground: a road can be one surface of 60 metres, and everything falls through where it was. While **Collision** or **Navigation** is on, a click picks the layer before the object behind it; turn the layer off to select objects.

This hasn't been tested in the game yet either.

## Traffic nodes

With **Traffic nodes** on, the road nodes near the view are drawn as white crosses, with blue lines for the ways between them. Cars drive from node to node along those lines.

- Click a node to select it. Its place is on the right: type a new one to move it. The ways to it follow, and moved nodes and their ways turn orange.
- **Reset** puts it back. Ctrl+Z and Ctrl+Y undo and redo while traffic nodes are shown.
- **Save** keeps the changed road tiles in the mod. A tile whose nodes are all back where they were is taken out of it again.

Keep a node on something a car can drive on. Cars follow a moved node even onto the pavement or into a hedge, and get stuck there. New nodes and new ways can't be made yet.

## Your own models

Under **Add object**, **Your own model (.glb or .obj)…** puts in a model you made, for example in Blender. With enough of them, and the game's own objects around them, you can build a place of your own, such as a new island.

1. In Blender, export the model as **glTF Binary (.glb)**. 1 Blender unit is 1 metre, and the model's origin is the point it stands on. An **.obj** works too, with its .mtl and its pictures (PNG, JPEG, TGA, BMP or DDS) where the .mtl says they are: it is made into a .glb with the pictures in it. If Blender is on this PC, **.blend**, **.fbx**, **.dae**, **.stl** and **.ply** files are taken as well: Blender makes the .glb in the background.
2. Press **Add object**, then **Your own model (.glb or .obj)…**, and pick the file. It is put where the middle of the view points. Move, turn, resize and duplicate it like any other object. A file with several objects asks first: **Separate objects** puts in each one in its place, to move one by one; **One model** keeps them together.
3. **Solid**, on the right, chooses what people and cars bump into. See below.
4. **Save** builds it into the mod, then **Install in game**.

The .glb is copied into the mod's folder (for an .obj, the .glb made of it). When you export it again to that copy, the next save builds it again.

What to know:

- **Each material wears its own picture** (base colour texture), or its plain colour, as in the Map Editor. Each picture is made square, 1024 by 1024 pixels, and is a new one of its own. A material with no picture or colour is drawn in the game's grey concrete. A model can have 64 pieces: one for each material, more for heavy ones. With more materials than that, similar ones are joined.
- A picture may repeat as often as you like, until cutting the model for it would add more than 200,000 triangles.
- **Cut-outs**: where a picture's alpha is see-through (leaves, fences, a truss drawn on a flat card), the game leaves that part out, when its material isn't set to Opaque (in Blender: Alpha Clip or Alpha Blend). Half see-through parts are drawn either solid or not at all, not as glass.
- Each material is built as a model of its own, all placed together: the game draws one picture per model.
- Export with the faces pointing out (Blender's default). A face turned inward is drawn dark.
- **Solid** is the same for all copies of a model:
  - **A box around it**: one block around the whole model, at the size you place it. You can stand on its top, and you bump into its sides. An arch or a roof on posts is solid underneath too.
  - **Its shape, in boxes**: up to 16 boxes that follow the model, for a house to walk into or a table to look under. Slopes become steps.
  - **Nothing**: one walks and drives through it.
- Models you added before version 0.7.1 weren't solid in the game. Open the mod here, save it and install it again.
- The game draws it to 300 metres away.
- Each model is new to the game: Vice City Studio's mod loader has the game load it when the game starts. That needs version 1.0.2.1 of the game.
- With another version, each different model takes over a small prop of the game that is placed only a few times, and the mod takes that prop away from where it stood. The mod keeps which prop it took in `own-models.json`, and the prop comes back when you delete your model. This way hasn't been tested in the game yet.

## Saving a model out of the map

Select an object and press **Export model**, then pick a folder. It works at every level of detail: a distant version is saved as itself.

- `<name>.glb` is the game's model (not the preview the page draws), and `textures/` beside it holds its pictures, as PNG files. Blender and other glTF tools open it with its pictures.
- `<name>.map.json` tells where this object stands, as opposed to the model, which every copy of it shares. It holds the level of detail, the member of a model group the model is (the game keeps many distant versions together in one file), the position in game axes, a matrix that places the .glb where the object stands, and the map files that place it.
- For one of your own models, the .glb is the file you gave.

## What to know

- Some objects are only there for a part of the story or during an event. The app says so when you select one.
- If the list of your changes in a mod (`map.json` or `layers.json`) is damaged, a red bar says so and the app doesn't write over it. Put a copy of the file back, or start a new mod.
- The collision of buildings and of the ground is in files of its own and stays where it was: a moved house leaves an invisible one behind, and you walk through the new one. You can take the old one out (see [Taking collision out](#taking-collision-out)). Trees, street furniture and other small objects bring theirs along.
- The work folder grows as you look around, because the models are kept there. It can be deleted at any time; [Game Setup](02-setup.md) says where it is.
