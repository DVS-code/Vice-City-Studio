# Animation Editor

Plays the game's animations on Jason, Lucia or anyone else, changes them, poses them by hand, or puts your own in their place.

1. Pick an animation under **Often used**, or search on the left and pick a clip below.
2. Change it on the right.
   **Someone else…**, in the list of who is shown, plays it on any other character.
3. **Save**, then **Install in game**.

## Changing a clip

- **Start** and **End** cut the clip. **Speed** plays it faster or slower.
- **Blend end into start** makes it loop without a jump.
- **Mirror** changes left and right. **Backwards** plays it from its end.
- **Stay in place** takes the movement over the ground away.
- **Import animation…** takes the movement from a `.glb`, `.gltf` or binary `.fbx` file with a person's skeleton. Bones are recognised by their usual names, such as Mixamo's.
- **Do the same to all clips here** changes every clip of the group. A walk or a way of standing is several clips, for speeds, turns and the foot in front, and the game picks among them.

A changed clip is changed for everyone in the game who uses it. Clips of cutscenes can't be changed.

## Posing by hand

Turn on **Pose by hand** and click a joint, or choose the part in the list.

- **Turn**: drag a ring. Hold Ctrl for steps of 5 degrees.
- **Move**: drag an arrow, or the joint itself. It works on the whole body, the hands and the feet; the arm or leg follows.
- The pose is added to the movement: he still breathes and shifts his weight under it.
- The first key of a part holds for the whole clip. Go to another time and pose again for a second key: the part moves from one to the next.
- The marks above the time line are the keys, yellow for the part you chose. Click one to go there. **Set key** keeps a part as it is at this time.
- Fingers show when their hand is chosen.

## A clip of your own

**New clip from this…** adds a clip beside the game's own, with the changes you made, and leaves the game's as it was. Nothing in the game plays it by itself: a [script](09-scripts.md) does. **Copy for a script** gives you the line, such as:

```lua
player.animation("gameplay@locomotion@male_type@arrest@handsup@unarmed@normal", "my_wave", true)
```

## Blender

**Export GLB** saves the character with the clip, to change in Blender and import again.

## What was checked in the game

Changed idles and walks, imported movement, poses with keys, mirrored and reversed clips and new clips all play on Jason. Lucia's clips were only checked in the app.
