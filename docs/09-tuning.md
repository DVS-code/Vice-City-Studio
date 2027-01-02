# Car Tuning Shop

A dyno for the game's cars, and the backfire of all of them. Put a car on the rollers, run it up through its gears, and read its power and torque. Then
change the torque and the gearing and run it again. **Save** puts the new numbers into the mod; for a car you converted, that is the car's own mod.

1. Pick a car on the left. It goes onto the rollers.
2. **Start run**. The car works up through the gears, then pulls at full throttle to the end of its range in the gear
   picked beside the button. The sheet below draws its power (blue) and torque (orange) as it goes.
3. The top left shows the most power and torque, and the engine speeds they came at. Point at the sheet to read it
   anywhere along the curve.
4. Change the sliders under **Tune**: the torque, the final drive and each gear. Then **Run again**.
5. **Save**, then **Install in game**.

The box **Model** below the list puts the car you [converted](07-cars.md) onto it on the rollers, or **The game's own**. A
converted car drives with the numbers of the game car it is on, so they are tuned together, and so are two converted cars
on the same game car. A car [added as a new car](18-add-on-vehicles.md) has numbers of its own: with its mod open, you tune that car only.

The menu at the bottom left of the view shows the car **Up close**, from **A few metres off** or **Far off**: the game has a model of
the car for each distance.

The dyno stands in the same workshop as [Render car](03-viewer.md#render-car) of the other pages.

**Stop** ends a run early. Drag in the view to look around the car, and double-click to go back.

## Comparing runs

**Keep run** puts the run in the list on the right. Click a kept run to draw it dashed behind the next ones, and to see
the difference in power and torque. The arrow beside it puts its settings back into the sliders.

## The sound

You hear the car as it sounds with the mod you have open: the game's own recordings, or those the mod puts in their place. Cars without
recordings that can be played here, such as electric ones, get a sound made up from their torque curve.

The tab **Sound and backfire** on the right has everything about sound, on three cards. **Engine sound** and **Turbo** are of the car you picked.
**Backfire** is of every car in the game.

- **Forza Horizon 6 engine…** plays any of Forza's engines here, and puts one on a converted car.
- **Change its recordings…** opens this car in the [Sound Editor](07-sounds.md).
- **Play another engine, only here** has made-up engines to try: threes, fours, V6s, V8s and more. It changes nothing in the mod.
- The speaker button in the view is the volume of the app. It changes nothing in the mod either.

### Forza Horizon 6 engines

With Forza Horizon 6 on this PC, **Forza Horizon 6 engine…** on the **Engine sound** card plays any of its engines on the rollers: pick the
kind (I6 turbo, V6 twin turbo, rotary and so on), the engine and its exhaust. The app finds the game by itself.

- **Modded or vanilla**: if the game has a `mediapc\audio` folder, where sound mods go, you are asked which sounds you want. Without that
  folder you get the game's own, and nothing is asked. What a sound mod doesn't replace is Forza's own.
- **This car's own in Forza** is there for a car you converted from Forza: its engine, air intake, exhaust at each upgrade and blow-off valve.
- **Put it on this car too** changes the sound in the converted car's mod, so you hear it in the game after installing the mod. If the mod has
  Forza's backfire pops, **This car's own** changes them to the car's as well.
- **Cams** gives the engine the choppy idle of a V8 with big cams: 0% is as Forza has it, 100% is the choppiest. It fades out as the revs
  rise, about 1,400 rpm over the idle. You hear it here and in the game once the mod is saved. It is for a car with an engine sound from
  Forza, and only V8s sound right with it.
- The sounds stay in your copy of Forza and don't come with the app: they belong to their makers.

## Turbo

The **Turbo** card sets how the car's turbo sounds in the game. It is saved into the mod. A car the game has no turbo for only has the blow-off valve and the flutter there.

- **Turbo volume**: louder or quieter, in decibels. It goes to +3 and no further, and there is a limit on the turbo as a whole, to spare your ears.
  The car has the sound of its best turbo upgrade.
- **Loud enough to hear over the engine**: the game has its turbos so quiet that the engine drowns them out. This makes the turbo loud enough to hear. A car that
  gets a Forza engine sound has it on from the start. It was called **Bring it forward** in 0.6.5, and **Clear** before that, when it was far too loud: save such
  a mod again.
- **Whistle**: the turbo spinning up. **The game's**, or one of Forza Horizon 6's, read from your own copy of it. It follows the engine's speed and is
  hardly heard when it idles. Two cars can have one of Forza's at the same time.
- **Use own whistle…**: a sound file of yours for the turbo at full speed. It goes round and round, so a steady part without a start or an end is best. Of a file in which the turbo spins up, the part at full speed is used. You hear it in the next pull on the dyno, before you save too.
  The game plays it at one pitch and takes the highest tones off. Two cars can have a whistle of their own or Forza's at the same time.
- **Blow-off valve**: the whoosh when you lift off at high revs, for a car with an engine sound from Forza. With a sound mod in Forza you can pick its
  valves or the vanilla ones. On the dyno it plays as in Forza, small to large by the boost. In the game it is part of
  the engine's own sound and less clean.
- **Use own flutter…**: a sound file of yours ([which kinds](07-sounds.md#sound-files)), heard when you lift off after boost. It works on the game's cars and on converted ones.
  - The turbo plays it as its blow-off valve, once each time you lift off. The first second counts, without the silence before it: the game plays no second one while the first still sounds.
  - You need some boost, and it plays at most every 0.75 seconds: very quick taps don't give one each.
  - It stays quiet in gear changes while you keep your foot on the gas, and stops when you step on the gas again. Lift off within a second of a gear change and you hear less of it.
  - **Flutter volume** makes it louder or quieter. At **normal** every file, deep or bright, is a little quieter than the engine at full throttle.
  - You hear it in the next pull on the dyno, before you save too. **None** under **Blow-off valve** takes it off.
  - It takes one of the game's spare turbos (see below). When none is left, or the game has no turbo for the car, it goes into the engine's own sound: quieter, and cars that share that sound have it too. The card says how many.
  - Did you put a flutter on with an early 0.7.6? It could come late or not at all, play at each gear change, and cut off the turbo's own rush of air. Move **Flutter volume** a step, save, and install the mod again.
  - The turbo's own air also falls away when you lift off. With **Loud enough to hear over the engine** on, it is the loudest part of the car: untick that, or lower **Turbo volume**, to hear mostly your flutter.
  - Pops and bangs when you lift off are the [backfire's](#backfire), not the flutter. Turn **Pops volume** down if they drown it out.
- **Reset** gives the car the game's own turbo back.

The dyno plays the turbo as the game does: the game's own air, Forza's whistles or your own, and the flutter by the game's rules, each as loud beside the engine as in the game. The volume follows the sliders at once. A loud turbo makes the rest of the dyno quieter, to leave room for it. A turbo sounds the same at every upgrade that has one. The game has only a few turbos that no
car uses, and each car you change takes one, so four cars can have their own at a time. The other cars keep theirs.

## What the numbers are

- The curve is the game's own. The engine's torque is given at about ten engine speeds, as a share of its peak torque.
  The peak torque is read as N·m because it fits the cars (Futo 147, Bogan 240, Mule 877). Power is worked out from it.
- Each gear shows its ratio and the road speed at the end of the engine's range. It uses the tyre size of the car's
  model and assumes no wheelspin.
- The rollers weigh on every tune of a car the same, so more torque gives a quicker pull. The seconds compare tunes of
  one car; they are not its acceleration on the road.
- Drag, grip and weight transfer are not simulated.

## Backfire

The **Backfire** card changes the flame cars blow out of their exhaust and the pops they make. The game has one backfire
for every car, so this changes it for all of them, trucks too.

1. **Flame colour**: click a colour, or the last button for any other. The first is the game's own orange.
2. **Flame size**: how big the flame is against the game's. 2 is twice as big.
3. **Flame lasts**: how long each flame burns against the game's tenth of a second. 10 is a second.
4. **Pops**: one of Forza Horizon 6's backfire sounds (V8, I4, Rotary and others), from your copy of the game, or
   **The game's own**.
5. **On the cars with**: each car of the game has either bangs or crackles, or no pops. Change both, or only one kind.
6. **Pops volume**: how much louder or quieter the pops are than the game's, up to 12 dB. It starts at +8 dB when you pick pops of Forza
   or the car has an engine sound of Forza, so that they are heard over the engine. For a mod saved with 0.6.5 or older, save the car again.
7. **Save**, then **Install in game**. **Reset** puts the game's own backfire back.

### On the dyno

The car on the rollers backfires as it would in the game: when the throttle shuts at high revs, at the end of the pull,
and a few times more while the engine runs down. **Backfire now** gives one at once. **See the exhaust** turns the view to
the end of the car its exhaust is at; double-click the view for the front again.

- The flame comes out where the car's exhausts are on the Part Editor's **Lights and places** tab, the way their arrows
  point. Move or turn one there and save, and the dyno follows. One that is off gives no flame.

- The flame is drawn from the game's own effect, with the pictures and the numbers read from your copy of the game: an
  orange and a violet tongue, a puff of fire, wisps that drift up behind, sparks, and a light. No two are quite the same.
- It is as short as the game's: each pop gives one flash of about a tenth of a second.
- It was checked beside the game's, filmed at a tenth of its speed: at the game's size it is about 0.4 m long and 0.2 m
  high in both, with nearly the same colours. The game's has finer wisps at its edges, more violet, and a stronger glow at
  night.
- With a colour of your own the flame is nearly white, and its glow has the colour, as in the game.
- You hear the pops the car has: its bangs or its crackles, or none. They are made as the mod makes them, as loud as
  they will be in the game beside the engine's recordings, which you hear with them. The speaker button's volume is for
  both.
- Under the card, a line says which pops the car has and which you hear.
- The car's paint, plastic, leather, rubber and metal are told apart as the game does it. Their colours are close to the game's,
  not exact: a car's own trim colour, such as tan leather, is shown as dark.
- Wheels with camber turn about their own leaning axle.

### When cars backfire in the game

A car backfires when you lift off the throttle at high revs, when it changes up, and when it runs into its rev limiter. Lifting off gives
one at most until you press the throttle again. With an upgraded exhaust it happens at lower revs too, so that is what makes a car
backfire more often: in our test runs a car with one had many more flames than without.

The flame comes out where the exhausts are in the [Part Editor](06-parts.md), also with one of the game's exhaust upgrades fitted. For a car
saved with version 0.6.4 or older, save it again to get that.

### What it changes

- The flame is the game's particle effect `veh_exhaust_backfire` in the vehicle effects
  (`data.rpf/data/effects/ptfx/fxlists.rpf/veh_core.zpt`). The mod carries that file with the colour and size you chose.
  A colour of your own also makes the flame white before it is coloured, as the game's tinted flames are.
- The pops are recordings in `core.resident/vehicles.extras.awc` that the cars share. Forza's sounds take their place,
  each pop matched to a Forza sound of about its length. The game keeps that file loaded all the time, so it keeps its
  size: each pop goes where the game's own was, and one longer than the game's own is shortened to its length. They are
  made louder than the game's own, which are deeper. They are in the mod's list of sounds, so the
  [Sound Editor](07-sounds.md) shows them too.
- Forza's sounds are read from Forza Horizon 6's folder: a sound mod's from `mediapc/audio/FMODBanks`, the vanilla ones from
  `media/Audio/FMODBanks`. The app finds the game where Steam
  or the Xbox app put it, or where you pointed it in **Game Setup**. Without it, only the game's own pops are offered.

### What to know

- The sparks that fly with the flame stay orange.
- Two mods that change the backfire can't both be installed: the last one in the load order wins.
- The flame and its size were seen in the game, and so were Forza's pops with their flame (a Nissan GT-R, V6 pops).
- A backfire mod saved with version 0.6.3 has pops that stop every car from backfiring. Save it again.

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
