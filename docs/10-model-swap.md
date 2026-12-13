# Model Swap

Replaces one file of the game with another, or with an edited version of itself.

1. **Entry to replace**: choose it in the [Archive Browser](04-archives.md) with **Swap: replace this**.
2. **Replacement**: another file of the game, a file on your PC, or the same model edited as glTF.
3. **Build and check**, then **Install**.

The replacement has to be of the same kind. Swapping like for like is safest: a head for a head, a top for a top.

## Editing a model in Blender

1. Press **Export glTF to edit** and open the file in Blender.
2. Change it, but leave it in its place and at its size. Export it as `.glb`.
3. Choose **This model, edited as glTF** and the file.

If you only moved points, everything else stays as it was. If you added or removed points, tick **The mesh was rebuilt**. The new mesh may not be heavier than the original; if it is refused, reduce it with Blender's Decimate.
