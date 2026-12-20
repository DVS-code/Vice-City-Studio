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

## Spawn it

Use the name in a [script](09-scripts.md):

```lua
vehicle.spawn("mycar")
```

## What it takes from the donor

Its handling, seats, sounds and damage. If you give the new car an engine sound from Forza, or tune it, that changes the donor too. Choose a donor that is close in size and drives the way you want.

It isn't in traffic. Whether garages and tuning shops take it hasn't been tested.

## Take it out again

Uninstall the mod in the [Mod Manager](13-mods.md). The donor was never changed.
