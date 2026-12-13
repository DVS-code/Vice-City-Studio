# Character Converter

Puts a character model of yours on the skeleton of a character in the game.

1. Choose who to replace, here or in the [Character Browser](11-characters.md). The model takes that skeleton and height.
2. Choose your model: `.glb`, `.gltf` or a `.zip` with one scene. It has to be rigged (have a skeleton). Mixamo, VRM and most Sketchfab characters work.
3. Choose a folder and press **Convert model**.

The bones are matched by name. If one is wrong, change it in the bone map the converter writes, and choose that file as **Bone map**.

## Getting it into the game

The result is a `.glb`. It goes into the game part by part (head, upper body, lower body, hands, feet) with [Model Swap](10-model-swap.md): each part replaces the same part of the character, as a rebuilt mesh. Splitting a whole character by itself isn't possible yet.
