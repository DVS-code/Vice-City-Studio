# UV Editor

Changes where each part of a model lies on its texture. Use it to move a stripe, make a pattern larger, or fit a model to a texture of your own.

1. Press **Open** and pick a model of the game: a vehicle, a piece of clothing, a prop. For a car of the Car Converter, press **Open converted car** (see **Converted cars** below).
2. Pick a piece on the left, or click it on the model.
3. Select something on the layout and move it. The model shows the change at once.
4. **Save**, then **Install in game**.

## On the layout

- Click an island to select it. Shift + click adds one. Drag over an empty place to select all that lies inside.
- **Points** selects single points instead of whole islands.
- Drag the selection to move it, its corners to resize it, the round handle to turn it.
- Arrow keys move it by one pixel of the texture, with Shift by ten.
- The wheel zooms. Drag with the right button to move the view. **Show all** goes back.
- **Snap** keeps to the pixels of the texture.

## Other tools

- **Texture** shows a checker or your own picture on the piece. That is only for looking; to change the game's texture, use the [File Editor](08-files.md).
- **Save layout** saves the lines as a see-through picture, to paint a texture over.
- **Tile x2** repeats the texture twice as often. **Flatten** lays the selected islands out new.

## Converted cars

**Open converted car** lists the cars of the [Car Converter](07-cars.md) that you saved in the Part Editor. The car's own mod becomes the one you edit, and its new body opens, not the game's.

- The plain parts of a converted car have all their points in one spot. Select everything on a piece and press **Flatten** to lay it out; then move and size it as usual.
- **Reset** goes back to the car as it was converted.
- Change UVs last: saving the car again in the [Part Editor](06-parts.md) builds it new and takes the UV changes out.

## What to know

- The versions of the model for far away are changed along with it.
- The shape of a model can't be changed here. For that, see [Model Swap](10-model-swap.md).
- A texture is often shared by several models. Moving the layout changes only the model you opened.
