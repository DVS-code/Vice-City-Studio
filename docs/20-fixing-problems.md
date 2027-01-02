# Fixing problems

What goes wrong most often, why, and what to do. You can also tell [Neon](19-neon.md) what you see: it checks your setup and goes through this list for you.

## How a mod gets into the game

Each step has to be right, in this order. Most problems are at one of them.

1. **Saved**: what you change in an editor is in the mod's folder only once it is saved.
2. **Installed**: **Install in game** puts the saved mod into the mods folder. A change you save later needs another install.
3. **In the right mods folder**: the one of the program you start the game with. Each program has its own.
4. **The mod loader is in that folder**: **Install mod loader** in Game Setup.
5. **The game was started again**, after the install.

## Mods don't show at all

- **Another program starts the game.** You install for Larp but play with VODKA Continued, or the other way round. Look at **Compatibility layer** in Game Setup, and install the mods again after you change it.
- **VODKA Continued** has no `vodka.exe`, so the **VODKA** choice doesn't take it. Choose **Custom folder** and pick the `mods` folder inside VODKA Continued's folder.
- **The custom folder is the program's own folder.** Pick the `mods` folder in it, press **Install mod loader** and install again.
- **The game was updated or repaired.** The loader leaves out archives made for the old files. Press **Redeploy** in the Mod Manager.
- **The files in `mods\rpf` were copied or moved.** They lose what belongs in them. Install the mods again instead.
- **The loader's log says it registered and nothing more.** The game was started in a way the loader doesn't know. Send a report.

## Only a part of my change shows

- **New wheels, sounds or flames, but the car is still the game's.** The converted car itself was never saved, so only the rest went into the mod. This happened in versions before 0.7.6. Open or convert the car again, press **Save mod** in the Part Editor, then **Install in game**.
- **The old version shows.** The mod was saved after it was installed. Install it again.
- **Another mod wins.** Two mods made from the same game car can't both show: the one installed last does. Uninstall one, or make one with **Add it as a new car**.
- **The mod is right, but not where you look.** A mod for a game car changes that car: find or spawn that one.
- **A livery** has to be built with **Build into mod** in the Livery Editor before you install. On a converted car, save the car first and build the livery after.
- **A window banner sits too high or too low**: move it with **Down and up** under [Window stickers](09-livery.md#window-stickers), save and install again.
- **An object of the map still looks as before from far away**, changed with a version before 0.7.4: put it back and change it again.

## The game doesn't start, or crashes

1. Look at whether it starts without mods: uninstall the last one you installed. If it starts then, that mod is the cause.
2. If mods were made or installed with an older version of the app, press **Redeploy**. Versions before 0.6.1 could build archives that crash the game while it loads.
3. **The game quits at once since you installed a mod, with CNF and exit code 3**: the mod loader of 0.7.5 and older blocks a fast way of reading files that CNF needs. Update the app, close the game and press **Install mod loader** in Game Setup. Until then, tick **Install mods as full copies** and press **Redeploy**.
4. **It crashes when you switch Frame Generation on or off while playing**: this was seen with VITrainer and ReShade beside CNF, and the cause isn't known. Switch it before you load a save.
5. **larp AMD doesn't start with small installs**: tick **Install mods as full copies** in Game Setup, then press **Redeploy**. The loader's fix for CNF may help here too; nobody has tried it yet.
6. **Two new cars made from the same game car with many add-on parts**, such as the Dominator GT, saved before 0.6.5: save one of them again in the Part Editor and install it.
7. **A save won't load after you removed a new car**: the car may be parked in it. Install the mod again, move the car out, then uninstall.
8. **Collision taken out of a building** with a version before 0.7.5: open the mod in the Map Editor, save it and install it again.
9. Other mods crash games too. Take out the other `.dll` and `.asi` mods and try again. The crash log of your program names the file the crash was in, which isn't always the one at fault.

## Converted cars

Fixes of the app reach a car only when it is made again. **Redeploy** builds the installed mods again, **save** means: open the car in the Part Editor, press **Save mod**, then **Install in game**, and **convert** means doing the conversion anew.

| What you see | Cause | What to do |
| --- | --- | --- |
| Black or yellow shade on the ground and cars around it | Rims finer than the game's, in cars made before 0.7.1 | Redeploy |
| White dots in the lamps | Made before 0.7.2 | Save |
| Tail lights or indicators dark, also only from a few metres away | Made before 0.7.6 | Save |
| Lights that float beside the car after a bump | Made before 0.7.6 | Save |
| No windscreen or rear window up close | Made before 0.7.6, on some game cars such as the '72 Tulip | Save |
| The car sits to one side, or its wheels are deeper on one side | Made before 0.7.6 | Convert |
| A hood that opens the wrong way, or a driver in the dashboard | Made before 0.7.2 | Convert |
| Plain colours where the model has pictures | Made before 0.7.5, or **Keep its textures** is off | Convert |
| Not its own rims | Made before 0.7.0, or **Bring its own rims** is off | Convert |
| Black paint that glitters orange | Made before 0.6.9 | Save |
| Rust, dirt, or one door in another colour | The game's wear on its own car | Tick **Clean paint**, save |
| Parts are missing from a distance | Too many triangles, or built on the Thrax before 0.7.4 | Save; if they are still missing, convert with a lighter model |
| The wheels are too far in or out | The cars differ in width | Move each wheel on the **Wheels** tab |
| Small rear indicators | The model has small lamps there | Choose bigger lamps or [make a part light up](06-parts.md#make-a-part-light-up) |

What isn't possible or not solved yet:

- On the '85 Futo, the door skins and trunk lid of a converted car aren't drawn in the game.
- A car whose model has no lamp of a kind, such as rear indicators, doesn't get one by itself.
- A red dot can stay at the third brake light of some cars.

## Sounds

The Sound Editor is a beta: expect bugs. A new sound needs the mod saved and installed again. If pops can't be heard, turn up **Pops volume**. If your flutter is late, missing now and then, plays at each gear change, or cuts off other sounds, see [Turbo](09-tuning.md#turbo).

## The app itself

- **The game or its folder isn't found**: pick the folder with `game_scarlett_master.exe` in Game Setup.
- **"The game is running, or another program has … open"**: close the game. If its window is gone, end its program in the Task Manager.
- **An editor takes minutes to open the first time**: it reads the game once. Later it takes seconds.
- **The whole window is washed over in one colour**: this was an NVIDIA filter for a user. Turn off filters and overlays and look again.
- **The game looks grainy**: if it does so without mods too, it is the program that runs the game, or its settings. A newer version of larp-more-better fixed it for one user.
- **Little room on the drive**: see [Room on the drive](13-mods.md#room-on-the-drive).

## Still stuck?

Say "Open a report about this" to [Neon](19-neon.md#report-a-problem), or post what you did, what you saw, and the logs in the [support channel](https://discord.com/channels/1582252925399343116/1582268260613623828). Say which program starts your game, which version of the app you have, and whether it happens with that one mod alone.
