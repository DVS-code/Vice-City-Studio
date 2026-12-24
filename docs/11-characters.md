# Character Browser

Every character, pedestrian and animal, put together from its parts.

- Choose an outfit, then open the character in the [3D Viewer](03-viewer.md) or export it as one `.glb` with its skeleton.
- **Use as converter target** takes its skeleton to the [Character Converter](12-character-converter.md).

The first character you open takes about a minute longer: the app looks up once which clothes, skin and hair belong together. Once the game has been [read ahead](02-setup.md#reading-the-game-ahead), that is done already.

Some bodies have no skin picture of their own in the game's files, because the game paints them while it runs. They are shown in the colour of the character's face. Hair is drawn with far fewer strands than in the game. For some hairstyles it isn't known which strands they are made of; those people wear the closest style that is known. Eyebrows and eyelashes are the game's own strands where the app can tell which belong to the character, and otherwise ones of the same kind, so their shape can differ a little from the game's. A beard is drawn with the game's strands for that style, fine and see-through, over the stubble the game paints on the face.

## Character Editor

Change what a character wears, part by part.

1. Pick a character. Jason and Lucia are at the top of the list.
2. Pick a category. Under each one you see what is worn of it.
3. Pick a part, or **None** to wear nothing there: the preview shows it at once. The search looks through every category.

**Undo** and **Redo** step through your changes.

**Save** keeps what the character wears as a look in your mod, under the name you give it. Without a name it gets one of its own; with the name of a look you saved, it takes that one's place. **Saved looks** puts a look on again, and the bin beside it deletes it. A look changes nothing in the game by itself: **Put on an outfit…** puts its clothes on one of the character's outfits, through the [Outfit Editor](11-outfits.md). What that outfit has and the look doesn't, such as a jacket, comes off. The face, the hair and the body stay as they are unless the look has other hair, and parts that can't be in an outfit are left out.

### Skin and face tattoos

The **Skin** tab, beside **Parts**, changes the picture a character's face is painted with: put a tattoo or any picture on it, or replace the whole face.

1. Pick the character, then open **Skin**. **Head** lists the character's heads; the one it wears is first, marked **(worn)**. Under it you see which picture the face uses, its size and format.
2. **Add a picture…** puts a picture on the face. A PNG with a clear background works best. It starts in the middle of the face picture.
3. Click on the face picture to move the chosen picture there, or use the sliders: **Across**, **Down**, **Size**, **Turn** and **Strength**. The face picture and the character in the preview show each change.
4. Add more pictures the same way. Pick one in the list to change it, or **Remove this picture**.
5. **Whole face…** puts a picture of your own in place of the whole face picture. It is scaled to the face picture's size. Lay it out like the game's face picture, which you see here, or the face comes out jumbled.
6. **Save** writes the face into your mod. **Game's face** takes every change of that face away.

Good to know:

- The face picture is laid out flat. A picture near its middle lands on the cheeks and nose. Check the 3D preview from the side as well as the front.
- When the text under the head says the same picture is on other heads, those heads wear this face picture too, so they change with it.
- Some heads are marked as found by name only. The game may not use that picture for them, so they can't be changed here.
- Your pictures are kept in the mod's `skins` folder, so you can change them again later. That folder is not put into the game.
- Face pictures and tattoos have not been tested in the game yet.
