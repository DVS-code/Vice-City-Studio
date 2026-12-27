# Model Swap

Replaces one file of the game with another, or with an edited version of itself.

1. **Entry to replace**: choose it in the [Archive Browser](04-archives.md) with **Swap: replace this**.
2. **Replacement**: another file of the game, a file on your PC, or the same model edited as glTF.
3. Give the mod a name, press **Build and check**, then **Install**.

The replacement has to be of the same kind. Swapping like for like is safest: a head for a head, a top for a top.

A person's eyes, teeth, brows and hair are models of their own, so they stay when you swap the head.

Clothes and heads have three files: one with `+hi` in its name for near, one without, and one with `+lo` for far. **Near and far files too** swaps all three at once.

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
- New clothes, longer sleeves and whole characters belong in the [Outfit Editor](11-outfits.md): it fits them to the body and keeps the picture. Here a longer sleeve would bend with the upper arm. The app says so when a new mesh lies far from the old one.
- Water can't be edited this way.

### Checking a rebuilt mesh

**Build and check** lists points, triangles and topology before and after writing each rebuilt geometry. Open edges have one incident face. Non-manifold edges have more than two. Winding conflicts have two faces that traverse their shared edge in the same direction. These counts join identical decoded positions within one geometry so a UV or normal split does not count as a hole. Open edges and opposite-facing pairs can be deliberate, and these counts do not measure surface fit, shading, collision or visibility in the game.

The log also identifies unmatched glTF primitives by mesh and primitive number, material and LOD. It distinguishes a skipped primitive from another entry (such as a car wheel) from a primitive assigned to a nearby geometry because its original material name is missing or unavailable at that detail level. The target geometry tells you which buffer received the assignment attempt. The usual refusal messages still say which rebuilds failed.

The backend JSON from `model-edit` on its rebuild path and from `model-replace` includes `meshQuality` and `unmatchedPrimitives` when those lists have entries. Geometry numbers are zero-based buffer indices in the resource. A `null` before or after value means that mesh could not be read for the topology comparison. Kept and cleared geometries are counted separately. The desktop log displays up to twenty unmatched entries per resource.

For cars there is more to know, such as the three files of each car: see [Cars in Blender](07-editing-cars.md).
