# Part Editor

Moves, turns, resizes, hides and replaces the parts of a vehicle. Its **Wheels** tab is the
[Wheel Editor](09-wheel-editor.md): rims, tyres, rim colours, sizes and stance of the vehicle open here. They are saved
in a mod of their own, with the Mod name at the bottom right of that tab.

## Choosing and moving

- Click a part to select it, Ctrl + click to select more.
- Choose **Move**, **Rotate** or **Scale**, then drag the handles. Hold Ctrl to go in steps.
- The boxes on the right take exact numbers.
- Drag the background to look around, Shift + drag to move sideways.

- **Copy to other side**, **Flip left and right**, **Duplicate** and **Remove** are on the right too. **Reset** puts a part back.

## New parts

- **Replace** puts another part in the place of the selected one; **Add part** puts a new one on the vehicle.
- A part can come from any other vehicle of the game, or from a 3D model of yours (`.glb`, `.gltf`, `.obj`, `.zip`).
- **Finish** is what it is made of: metal, body paint, glass, rubber and so on.

## Saving

Give the mod a name, press **Save mod**, then **Install in game**. **Open saved** at the top brings a saved mod or a converted car back later, the newest first. All levels of detail are changed, so the part is also there from far away.

Saving builds the car new. Changes made to it since in the [UV Editor](09-uv-editor.md) are taken out, so change UVs last.

To reshape a part, or the whole car, see [Cars in Blender](07-editing-cars.md).

## What to know

- The textures of an imported model aren't carried over. It takes the material you choose.
- What you bump into keeps its old shape, and so do ray-traced shadows and reflections. Keep big changes near the car's outline.
- A vehicle has room for a certain amount of detail. A heavy model is made lighter to fit.
- Some cars get their wheels and bumpers from a tuning kit when the game spawns them. A bare test spawn shows them without.
