# Car Tuning Shop

A dyno for the game's cars. Put a car on the rollers, run it up through its gears, and read its power and torque. Then
change the torque and the gearing and run it again. **Save** puts the new numbers into the mod; for a car you converted, that is the car's own mod.

1. Pick a car on the left. It goes onto the rollers.
2. **Start run**. The car works up through the gears, then pulls at full throttle to the end of its range in the gear
   picked beside the button. The sheet below draws its power (blue) and torque (orange) as it goes.
3. The top left shows the most power and torque, and the engine speeds they came at. Point at the sheet to read it
   anywhere along the curve.
4. Change the sliders under **Tune**: the torque, the final drive and each gear. Then **Run again**.
5. **Save**, then **Install in game**.

The box **Model** below the list puts the car you [converted](07-cars.md) onto it on the rollers, or **The game's own**. A
converted car drives with the numbers of the game car it is on, so they are tuned together. That goes for a car
[added as a new car](18-add-on-vehicles.md) too.

**Stop** ends a run early. Drag in the view to look around the car, and double-click to go back.

## Comparing runs

**Keep run** puts the run in the list on the right. Click a kept run to draw it dashed behind the next ones, and to see
the difference in power and torque. The arrow beside it puts its settings back into the sliders.

## The sound

You hear the car's own recordings from the game. With a car you [converted](07-cars.md), you hear the ones in its mod, so
an engine sound you brought from Forza plays here too. Cars without recordings that can be played here, such as electric
ones, get a sound made up from their torque curve.

The speaker button has the volume, and made-up engines to try: four cylinders, V8, V12, diesel and so on. That choice
changes only what you hear here. To change a car's sound in the game, use the [Sound Editor](07-sounds.md).

## What the numbers are

- The curve is the game's own. The engine's torque is given at about ten engine speeds, as a share of its peak torque.
  The peak torque is read as N·m because it fits the cars (Futo 147, Bogan 240, Mule 877). Power is worked out from it.
- Each gear shows its ratio and the road speed at the end of the engine's range. It uses the tyre size of the car's
  model and assumes no wheelspin.
- The rollers weigh on every tune of a car the same, so more torque gives a quicker pull. The seconds compare tunes of
  one car; they are not its acceleration on the road.
- Drag, grip and weight transfer are not simulated.

## Upgrades the game offers

**Upgrades to try** has the performance upgrades the game's shops offer for the car: exhaust, intake manifold,
camshafts, pistons and so on, each with its levels. Most cars have only the exhaust; some have all eleven kinds.

Pick a level and run the car to see what it does. Upgrades are not saved into the mod: you fit them in a shop in the
game.

## Shared handling

Some vehicles take their gearbox (or engine) from a handling entry that other vehicles share. Changing it would change
those vehicles too, so its sliders are locked and the page names the vehicles. Among the cars this is rare; it mostly
happens with planes, boats, bikes and trailers.

## In the mod

- The numbers go into the mod's copy of `data.rpf/data/vehiclehandling.zmt` (as `vehiclehandling.zmt.xml`). Only the
  cars you change are changed in it. **Reset** puts a car back to the game's numbers; when no car is changed any more,
  the file is removed from the mod.
- Kept runs are in the mod's `tuning` folder, one file per car. They are not installed into the game.
- Several installed mods can each tune cars. Where two change the same number of the same car, the mod later in the
  [load order](13-mods.md) wins.
- Not yet tested in the game: whether a car drives with the new numbers as the dyno shows.
