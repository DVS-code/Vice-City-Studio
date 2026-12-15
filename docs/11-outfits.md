# Outfit Editor

Changes what characters wear, with clothes of the game or your own.

1. Pick a character on the left, then one of the outfits.
2. Under **Wearing**, pick a piece and **Change** it, **Take off** or give it other colours. **Add** puts on another piece.
3. **Save**, then **Install in game**.

**Worn in the game as** has the colours and patterns the game itself uses for the piece. **Colours** sets your own.

**Wear in every outfit** puts a piece into all outfits of the character.

## Your own clothes

- **Forza Horizon 6…** lists the clothes of your own copy of the game.
- **Model file** takes a `.glb`, `.gltf` or `.obj`, or a `.zip` with one, from Blender or the web. Pick what it is: a top, trousers, shoes and so on.

The new piece is fitted to the character's body. Then, on the right:

- **Takes the place of**: the piece of the game whose model it replaces.
- **Fit**: size, width, depth, place and turn, if it sits wrong.
- **Meshes**: leave out parts of the model that don't belong, such as the mannequin.

## What to know

- Your own clothes replace a model of the game. Everyone who wears that model gets the new one, not only your character. Pick a piece that few people wear.
- A model made for a body in a similar pose, arms down or a little out, fits best.
- The clothes move with the body but don't flutter like the game's loose ones.
- An outfit you changed is seen when the character wears it. To put it on from a [script](09-scripts.md), right-click it in the list and copy its id: `player.outfit("3ba7edf3")`.
