# Model Swap

Replaces one file of the game with another, or with an edited version of itself.

1. **Entry to replace**: choose it in the [Archive Browser](04-archives.md) with **Swap: replace this**.
2. **Replacement**: another file of the game, a file on your PC, or the same model edited as glTF.
3. Give the mod a name, press **Build and check**, then **Install**.

The replacement has to be of the same kind. Swapping like for like is safest: a head for a head, a top for a top.

Several files can go into the same mod: give it the same name each time, and install it once at the end.

## Editing a model in Blender

1. Press **Export glTF to edit** and open the file in Blender.
2. Change it, but leave it in its place and at its size. Export the whole model as `.glb`, under another name.
3. Choose **This model, edited as glTF** and the file.

If you only moved points, everything else stays exactly as it was. If you added or removed points, the new mesh takes the place of the old one. The app sees by itself which of the two it is.

- What isn't in the file any more is taken off the model.
- A piece looks like the material it has. Keep the names the materials came with (`drawable0_shader0` and so on), and give new pieces one of those.
- Textures, colours and bone weights from Blender aren't carried over. New points follow the bones of the old points nearest to them.
- One material holds up to 65,535 points and as many triangles. If it is too much, use Blender's **Decimate**.
- Clothes, heads and hair have room for about as many points as they had. A heavier mesh is made lighter to fit.
- Clothes and heads have three files: one with `+hi` in its name for near, one without, and one with `+lo` for far. Swap all three, or the old one shows at a distance.
- For clothes of your own, the [Outfit Editor](11-outfits.md) is easier: it does all three and keeps the picture.
- Water can't be edited this way.

For cars there is more to know, such as the three files of each car: see [Cars in Blender](07-editing-cars.md).
