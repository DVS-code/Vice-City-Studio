# Scripts

Small programs in [Lua](https://www.lua.org/manual/5.4/) that run in the game. A button of a menu starts them ([Menu Editor](09-menus.md)), or they start with the game.

- **New script** has some that work. **Insert** writes a function for you.
- `start.lua` runs by itself when the game has started. Every other script waits for a button, or for `include`.
- **Save** looks for mistakes: code Lua can't read, and functions that don't exist. Whether a script does what you want only shows in the game.
- [Neon](19-neon.md) can write a script for you. Tell it what should happen, and on which key.
- **Log** shows what the scripts said and what went wrong in the last run.

Scripts belong to the mod named at the bottom right and go into the game with it. If the mod is installed already, **Save** is enough: a button runs the new version at once.

## Example

```lua
-- start.lua: F6 repairs the car
game.ready()
while true do
  if key_down("F6") and player.vehicle() then
    vehicle.repair()
    game.notify("Repaired")
    wait(500)
  end
  wait(0)
end
```

A loop needs a `wait`, or the game stands still. A script that never waits is stopped.

## Functions

**Script**

- `wait(ms)`: goes on later; `wait(0)` on the next frame
- `game.ready()`: waits until you are in the game
- `key_down("F6")`: whether a key is held
- `log(...)`, `print(...)`: writes into the log
- `save(name, text)`, `load_saved(name)`: keeps a text, also for the next run of the game
- `include("other.lua")`: runs another script of the mod
- `open_website("https://…")`: opens the browser

**Screen and world**

- `game.notify(text)`: a message at the edge of the screen
- `game.help(text, ms)`, `game.subtitle(text, ms)`: help box, subtitle
- `game.message(title, text, seconds)`: large words across the screen
- `game.time()`, `game.time(h, m)`: reads or sets the clock
- `game.freeze_time(true)`: stops the clock
- `game.weather("RAIN")`: sets the weather; without a name the game decides again. `SUNNY`, `CLEAR`, `MISTY`, `FOG`, `CLOUDS`, `OVERCAST`, `OVERCASTDARK`, `DRIZZLE`, `SHOWER`, `RAIN`, `THUNDER`, `THUNDERSTORM`, `HURRICANE`
- `game.slow_motion(0.3)`, `game.traffic(0)`: speed of the game, amount of traffic; without a number back to normal
- `game.explosion(x, y, z)`: an explosion
- `game.waypoint()`, `game.set_waypoint(x, y)`: reads or sets the waypoint
- `game.vehicle_names()`, `game.weapon_names()`: all names, one on each line

**Player**

- `player.position()`: x, y, z
- `player.heading()`, `player.heading(90)`: reads or sets the direction, in degrees
- `player.teleport(x, y, z)`, `player.to_waypoint()`: goes there
- `player.heal()`, `player.invincible(true)`: health
- `player.wanted()`, `player.wanted(0)`: reads or sets the stars
- `player.weapon("WEAPON_PISTOL", 250)`: gives a weapon and ammunition
- `player.outfit("3ba7edf3")`: puts an outfit on; the [Outfit Editor](11-outfits.md) shows its id
- `player.vehicle()`, `player.enter(car)`: the car you are in, or puts you into one
- `player.walk_in(car)`: walks to the car and gets in by the door
- `player.animation(group, clip)`: plays an animation once. `true` after them repeats it, a second `true` moves only the arms and chest, and a number
  after that is the speed. `player.animation()` stops it. **Copy for a script** in the [Animation Editor](11-animations.md) gives the names

**Vehicles and other things**

- `vehicle.spawn("italirsx")`: puts a car in front of you. With `x, y, z, heading` after the name, it goes there. It comes as one of the game's
  own versions of that car, with lamps that work
- `vehicle.spawn_recipe("italirsx", recipe, x, y, z, heading)`: puts a certain version of it there; `vehicle.recipe(car)` gives a car's
- `vehicle.repair(car)`, `vehicle.flip(car)`: without a car, the one you are in
- `vehicle.boost(20)`: a push, in metres a second
- `vehicle.speed(car)`: how fast a car goes, in metres a second (times 3.6 for km/h)
- `vehicle.engine(car, true)`: starts or stops the engine
- `vehicle.lights(car, true, false)`: headlights, then high beams, on or off
- `vehicle.door(car, 0, true)`, `vehicle.dirt(car, 0)`: opens a door, or sets how dirty the car is
- `vehicle.shop(car)`: what the car's mod shop offers, engine, exhaust and turbo too: one line each, the item, its
  category and whether it is fitted
- `vehicle.item(car, item, true)`: fits an item of the shop (a number from `vehicle.shop`, such as `0x83fd8e1a`);
  `false` takes it off. It takes a few seconds before the car has it
- `fx.fire("veh_exhaust_backfire", car, x, y, z, size)`: plays a particle effect of the game once, at `x, y, z` from the
  middle of a thing (metres to the side, forward, up). `r, g, b` after the size (0 to 1) colour it, if the effect takes
  a colour. `fx.play` does the same for effects that scripts have loaded, and `fx.list()` lists those
- `ped.spawn("player_story000_00", x, y, z, heading)`: puts a person there. It gives back `false` while the model loads: ask again
- `ped.outfit(person, id)`: puts an outfit on Jason (`player_story000_01`) or Lucia (`player_story000_00`) after `ped.spawn`; they are invisible until they have one. Without an id they get a look of the game's own. Other people stay invisible: the game doesn't load their clothes
- `ped.animation(person, group, clip)`: the same as `player.animation`, for somebody else
- `entity.position(car)`, `entity.move(car, x, y, z)`, `entity.turn(car, 90)`, `entity.heading(car)`, `entity.delete(car)`: where a thing is
- `model.info("prop_am_utilitypole_02a")`: whether the game has that model, whether it is loaded, and its kind
- `object.spawn("prop_am_utilitypole_02a", x, y, z, heading)`: puts a prop there. It works only while a prop of that
  model is already loaded nearby; otherwise it gives back `false`
- `object.near(x, y, z, 10)`: what stands within 10 m, one line each: `object`, `building` or `vehicle`, the model's number,
  where it is, and whether it is drawn

**Camera**

- `camera.look(x, y, z, tx, ty, tz)`: shows the game from a camera at `x, y, z` looking at `tx, ty, tz`. A seventh
  number is the field of view in degrees (50 without it). Calling it again moves the same camera
- `camera.off()`: back to the game's own camera

`native(hash, ...)` calls any function of the game's own scripts and gives back four whole numbers; `to_float(n)` turns one into a decimal number. Nothing checks the values: a wrong one can crash the game.

## What to know

- The functions of the game work with version 1.0.2.1 of the Xbox build. With another, scripts run without them, and the log says so.
- `camera.look`, `camera.off`, `vehicle.speed`, `vehicle.shop`, `vehicle.item`, `fx.fire`, `ped.spawn` and `player.animation` have been checked in the game.
- Scripts can't read or write files of the PC, or start programs.
- Story mode only.
