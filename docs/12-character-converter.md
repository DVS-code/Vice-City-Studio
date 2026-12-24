# Character Converter

Puts a character model of yours on the skeleton of a character in the game.

1. Choose who to replace, here or in the [Character Browser](11-characters.md). The model takes that body's pose, size and place. Animals can't be replaced.
2. Choose your model: `.glb`, `.gltf` or a `.zip` with one scene. It has to be rigged (have a skeleton).
3. Choose a folder and press **Convert model**.

**Pose preview** shows the result. It stands as the game's character does, with its arms a little out. Animations and shape keys (facial expressions) are left out.

## Bones

The bones are matched by name. Skeletons from Mixamo, VRM and VRoid, Unreal, Blender's Rigify, Source, 3ds Max's Biped, Character Creator, GTA V and most Sketchfab characters are recognised.

If the converter says that bones were not found, or one is wrong:

1. Open the file ending in `_bones.json` in the export folder with a text editor. It lists your model's bones and the game's bone each one goes to.
2. Write the game's bone behind yours, for example `"Bone_12": "SKEL_L_Hand"`. With `""` a bone goes with the one above it.
3. Choose that file as **Bone map** and convert again.

These have to be there: `SKEL_Pelvis`, `SKEL_Head`, and for `L` (left) and `R` (right) each `SKEL_L_UpperArm`, `SKEL_L_Forearm`, `SKEL_L_Hand`, `SKEL_L_Thigh`, `SKEL_L_Calf` and `SKEL_L_Foot`.

## Getting it into the game

1. Press **Put on an outfit**. The [Outfit Editor](11-outfits.md) opens, and the character wears your model in place of their clothes, hair, head, hands and feet.
2. To have it on all their outfits, press **Wear in every outfit**. Without it, only the outfit chosen on the left has it.
3. Press **Save**, then **Install in game**.

The model keeps its own picture. It is made lighter where the game has less room than it needs. Faces don't move: the head turns, but the mouth and eyes stay still.

Characters without outfits in the game, such as many passers-by, can't wear it: choose another one.

The result is also in the export folder, as a `.glb`. In the Outfit Editor, **Add**, **Model file** and **Full outfit** puts it on someone later.

To replace a single part, such as a head, use [Model Swap](10-model-swap.md). It takes the shape only: the part keeps its old colours.
