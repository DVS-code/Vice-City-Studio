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

The result is a `.glb`. The easiest way in is the [Outfit Editor](11-outfits.md), which keeps the model's own picture:

1. Choose the character and one of the outfits.
2. **Add**, **Model file**, and pick the `.glb` as a **Full outfit**.
3. Take off what shows through, such as shoes, a hat or hair. Then **Save** and **Install in game**.

The character's own head stays under it, so a model with a helmet or mask looks best. The model is made lighter where the game has less room than it needs.

To replace a single part, such as a head, use [Model Swap](10-model-swap.md). It takes the shape only: the part keeps its old colours.
