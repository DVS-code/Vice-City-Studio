# Outfit Editor

Changes what characters wear, with clothes of the game or your own.

1. Pick a character on the left, then one of the outfits.
2. Under **Wearing**, pick a piece and **Change** it, **Take off** or give it other colours. **Add** puts on another piece. Shoes, trousers, hats and gloves take the place of what is worn; a top goes over it.
3. **Save**, then **Install in game**.

The lists show a picture of each garment, and of each colour it comes in.

**Worn in the game as** has the colours and patterns the game itself uses for the piece. **Colours** sets your own.

**Wear in every outfit** puts a piece into all outfits of the character.

A piece you **Take off** leaves its place empty: when the character puts on that outfit in the game, what they wore there before comes off too.

## Your own clothes

- **Forza Horizon 6…** lists the clothes of your own copy of the game.
- **GTA V or FiveM clothes…** lists the clothes of a folder, or with **File…** those of a pack as you downloaded it: `.zip`, `.rar`, `.7z` or `.oiv` (`.ydd` with its `.ytd` beside it). They come with their colours. Packs for GTA V's story mode, with the clothes inside an `.rpf`, can't be read: look for the FiveM version. Locked ones (asset escrow) can't be read. This has only been tried with clothes made for the test.
- **Model file** takes a `.glb`, `.gltf` or `.obj`, or a `.zip` with one, from Blender or the web. Pick what it is: a top, trousers, shoes, a hat, glasses, a mask, a necklace, a bracelet or watch and so on.

A **Full outfit** can be a whole character, such as one from the [Character Converter](12-character-converter.md). If it has a head, hands or feet of its own, the character's own and what is worn there come off. They stay in the list under **Wearing**: **Reset** brings one back.

The new piece is fitted to the character's body. Then, on the right:

- **Takes the place of**: the piece of the game whose model it replaces.
- **Fit**: size, width, depth, place and turn, if it sits wrong.
- **Keep its own picture**: prints the piece's own texture on it, so its pattern, logos and seams stay. It is on for clothes that come with one. Without it, the piece gets plain colours.
- **Meshes**: leave out parts of the model that don't belong, such as the mannequin.
- **Picture layers**: your own pictures on its front or back. See below.

## Pictures on clothes

Your own pictures go on the front or back of a piece, printed the way the game prints its own T-shirts.

1. Choose the piece under **Wearing**.
2. For a piece of the game, click **Print pictures on it**. Your own clothes have **Picture layers** already.
3. **Add picture** and pick a file (`.png`, `.jpg` and so on). A clear background in a `.png` stays clear.

- **Logo**: as wide as **Size**, about the middle of that side. **Left / right** (as you look at it) and **Down / up** move it, in centimetres.
- **Cover**: over the whole side.
- **Turn**, **Strength** (how much of the cloth it covers) and **Mirror**.

Each picture has a row: the box shows or hides it, the arrows move it over or under the others (the first is underneath), the pencil changes it and the bin deletes it. Under the rows, the piece is shown flat from the front and the back; the 3D view shows it on the character.

On a piece of the game, only the outfit you changed gets the pictures. They take the place of any print the game had on that piece. **Reset** brings back the piece as the game has it. A few clothes have no room for prints, and the app says so.

### Calibrated sleeves and nape

Choose **Print pictures on it → Picture layers → Import print plan** on the exact same in-game model. Import replaces the picture list after confirmation. It keeps the garment colours you selected. Use a local JSON file with `inPlace: true`, the exact `replaces` model name and a `pictures` array. Each file name must refer to a PNG beside the JSON. Include any ordinary Front and Back layers that you want to keep.

For each of `LeftSleeve`, `RightSleeve` and `Nape` use at most one prepared square sheet (128, 256, 512, 1024 or 2048 pixels) with a clear outer edge. Supply `file`, `side`, and `uvMatrix` with six numbers [a, b, c, d, e, f]. The second UV set (slot 29) maps to the sheet at (aU + cV + e, bU + dV + f) from the top left. Optionally add `uvNormal`, a matching PNG with the horizontal and downward slope in red and green. The matrix sets size, position and orientation. Use the pencil to edit it. Composite multiple details for one sleeve before import.

The centre check catches missed and wrong-facing islands. Check the entire design on each mesh level for other overlaps. Left and right refer to the wearer. A different fit, sleeve length or tucked state can need a new matrix. The flat view and the character preview show colour. Relief goes into the outfit build. For command-line use, run `garment-build` from the folder containing the plan with `--prints`, then pass the resulting sheets to `outfit-build`. These commands build offline files.

A picture is as sharp as its file: use one at least 500 pixels wide. Ordinary front or back pictures on one side share 1024 by 1024 pixels, so a small logo beside a large picture is less sharp.

The pictures are saved in the mod, with it, as new pictures of their own: no picture of the game goes, and mods that print on clothes can be used together.

## What to know

- Your own clothes replace a model of the game. Everyone who wears that model gets the new one, not only your character. Pick a piece that few people wear.
- A model made for a body in a similar pose, arms down or a little out, fits best.
- Folds and shine come along when the model has pictures for them (normal and roughness maps).
- While someone wears a mask, the game takes their hat and glasses off.
- Under a wide top, such as a hoodie, a bit of the shorts can show at the lower back.
- The clothes move with the body but don't flutter like the game's loose ones.
- The game colours clothes by up to eight materials, with no picture of their colours. Your own clothes get the colours of their textures that way, triangle by triangle. To keep the texture itself, tick **Keep its own picture**. For a logo or a photo, use **Picture layers**.
- An outfit you changed is seen when the character wears it. To put it on from a [script](09-scripts.md), right-click it in the list and copy its id: `player.outfit("3ba7edf3")`.
