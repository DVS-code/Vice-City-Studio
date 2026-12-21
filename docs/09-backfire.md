# Backfire Editor

Changes the flame cars blow out of their exhaust, and the pops they make. The flame can take any colour and be made
bigger or smaller. The pops can be Forza Horizon 6's backfire sounds, from your copy of the game.

The game has one backfire for all cars, so this changes it for every car, trucks too.

1. **Colour**: turn on **Your own** and pick a colour, or click one of the colours above the wheel. Off keeps the
   game's orange.
2. **Size**: how big the flame is against the game's. 2 is twice as big.
3. **Sound**, under **Pops**: one of Forza's backfire sounds (V8, I4, Rotary and others), or **The game's own**.
   **Play one** plays one of its pops.
4. **Which pops**: each car of the game has either bangs or crackles, or no pops. Change all of them, or only one kind.
5. **Save**, then **Install in game**.

The picture on the left is a sketch, to show the colour and size: the flame in the game looks different. **Reset** puts
the game's own backfire back.

## When cars backfire

A car backfires when it has performance parts (engine, exhaust, turbo, transmission) and you lift off the throttle at
high revs, such as after a burnout or at speed. Not every lift-off gives a flame: the game picks at random.

## What it changes

- The flame is the game's particle effect `veh_exhaust_backfire` in the vehicle effects
  (`data.rpf/data/effects/ptfx/fxlists.rpf/veh_core.zpt`). The mod carries that file with the colour and size you chose.
  A colour of your own also makes the flame white before it is coloured, as the game's tinted flames are.
- The pops are recordings in `core.resident/vehicles.extras.awc` that the cars share. Forza's sounds take their place,
  each pop matched to a Forza sound of about its length, and made about as loud as the game's own. They are in the
  mod's list of sounds, so the [Sound Editor](07-sounds.md) shows them too.
- Forza's sounds are read from Forza Horizon 6's folder (`mediapc/audio/FMODBanks`). The app finds the game where Steam
  or the Xbox app put it, or where you pointed it in **Game Setup**. Without it, only the game's own pops are offered.

## What to know

- The sparks that fly with the flame stay orange.
- Two mods that change the backfire can't both be installed: the last one in the load order wins.
- The flame and its size were seen in the game. The pops were put into the game's sounds and the game ran with them,
  but they were not listened to there.
