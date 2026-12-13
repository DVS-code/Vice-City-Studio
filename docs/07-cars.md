# Car Converter

Puts a car model from the internet onto a car of the game.

1. Choose the model (`.glb`, `.gltf`, `.obj` or a `.zip` with one).
2. Choose the game car it replaces, the donor. The best matches by wheels and body are listed first; **Other vehicle** takes any.
3. Press **Convert and open in the Part Editor**. In the [Part Editor](06-parts.md) you can still move or remove parts.
4. Save and install it like any other mod.

## What it does

The model is turned to face forward, scaled and set on the donor's wheels. Paint, glass and the rest go to the donor's matching materials. It is made lighter for each level of detail.

## What stays the donor's

- the rims and tyres
- handling, seats, sound and number plate
- what you bump into, and the shape in ray-traced reflections

The textures of the model aren't carried over. An FBX file has to be saved as `.glb` first, with Blender for example.
