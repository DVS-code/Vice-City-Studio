# Adding cars without replacing a stock model

A converted car, or one made in the Part Editor, can be a car of its own. You spawn it by its own name, and the game car it is built on (the donor) stays as it is.

## Make one

**From a 3D model or a Forza car:** in the [Car Converter](07-cars.md), tick **Add it as a new car instead** and type a model name. Then convert the car, and **Install in game** from the Part Editor.

**From a car of the game:** open it in the [Part Editor](06-parts.md), make your changes, tick **Add it as a new car** and type a model name. Then **Save** and **Install in game**.

## The model name

- It can be at most as long as the donor's. For a longer name, pick a donor with a longer one.
- Lower-case letters, digits and `_`, starting with a letter. It can't end in `_hi` or `_mid`.
- It has to be a name the game doesn't use yet.
- Give each of your cars a name of its own. Several can be installed together.

## Its name in the game

**Name in the game**, in the Part Editor, is what the game shows when you get in: the maker first, then the car, such as `Annis Godzilla`. Left empty, the car has the donor's name. It is the same in all 13 languages of the game.

## Spawn it

Use the name in a [script](09-scripts.md):

```lua
vehicle.spawn("mycar")
```

## What it takes from the donor

Its sounds and damage. Choose a donor that is close in size.

If you give the new car an engine sound from Forza or GTA V, only your car gets it, and the donor keeps its own. That works for three new cars at a time, as the game has three car sounds to spare. From the fourth on, the donor sounds the same as your car, and saving tells you so.

Its handling starts as a copy of the donor's. Tune it in the [Car Tuning Shop](09-tuning.md) and only your car changes. A car you made with an earlier version gets this when you save it again in the Part Editor.

It isn't in traffic. It is in the game's list of all cars, which garages and the phone's car app go by. Whether they and the tuning shops take it hasn't been tested.

## Take it out again

Uninstall the mod in the [Mod Manager](13-mods.md). The donor was never changed.
