# Game Setup

## Vice City Studio

- **Accent colour**: the colour of buttons, marks and the picture on the Home page. **Windows colour** goes back to the one Windows uses.
- **Check for updates** looks for a newer version on GitHub. If there is one, the app can download and install it, and opens again afterwards. It only looks when you press the button.
- **Join Discord** opens the invitation in your browser.

## Game installation

The folder with `game_scarlett_master.exe` and the `.rpf` archives. Vice City Studio reads your own copy of the game and never writes to its archives.

### Reading the game ahead

The first time Vice City Studio starts with a game folder, and again after an update of the game, it reads the game's archives in the background. That is what the Character, Outfit and Map editors would otherwise read the first time they open. A bar at the top shows how far it is. You can go on working meanwhile.

If you open one of those editors before it is done, the editor waits and shows how far the reading is, and what it needs is read first. On our test PC this took about 4 minutes for the characters and outfits, and about 10 more for the map. After that, those editors open in seconds.

**People and clothes** and **Map** in Game Setup choose what is read ahead. What you leave out is read when its editor first opens.

**Stop** ends it. The editors then read what they need when they open, as before. **Read the game ahead** in Game Setup starts it again. It keeps what it read in the work folder. If you delete that folder, it reads the game again the next time the app starts.

## Compatibility layer and mods folder

The program you start the game with. **Darner** keeps its mods in `%LOCALAPPDATA%\darner\mods`, **VIctory** in `%LOCALAPPDATA%\victory\mods`, and **VODKA** loads them from a `mods` folder beside `vodka.exe`. In Game Setup, choose the VODKA folder containing `vodka.exe`; `VODKA_HOME` can provide that folder for unattended setup. For **Larp** or another program, choose **Custom folder** and pick its `mods` folder: the one the program loads its own DLL mods from.

**Install mod loader** copies the loader there. The game refuses archives that were changed; the loader hands it the rebuilt ones and switches that check off in memory while the game runs. For Darner it also puts a small `winmm.dll` beside `darner.exe`, which starts the loader. If another mod already has a `winmm.dll` there, it is left alone and you are told. Starting Darner with `GTS_NO_MODLOADER=1` leaves the loader off. Darner also starts itself again to prepare shaders; the loader stays out of those copies, and `winmm_proxy.log` in the mods folder lists each start.

The loader also runs the [scripts](09-scripts.md) and buttons of mods. An older loader in the folder is replaced when you install a mod.

Installed mods take little room: only what is new in them is kept in the mods folder, and the loader takes the rest from the game's own files. **Install mods as full copies of the game's archives** goes back to complete copies, which can take over 100 GB. Use it only if the game has trouble with your mods without it, then press **Redeploy** in the [Mod Manager](13-mods.md#room-on-the-drive). Drives with exFAT or FAT32 always get full copies.

**Open loader log** shows what the loader did in the last run. If it says that it registered and nothing more, the game was started in a way it doesn't know; send that file with your report.

## Map Editor

**Use placed stock props for my own map models** is for programs that start the game without Vice City Studio's mod loader. Each model of your own then takes over a prop of the game that is placed only a few times, and that prop goes from its old places. Leave it off otherwise: your models are then added, and the game's world stays as it is. See [Map Editor](09-map.md#your-own-models).

## File names

The archives hold numbers instead of names. A list with most of the names comes with the program. After a game update, **Update name list** reads your copy of the game for new ones. It takes 15 to 20 minutes and needs a lot of memory.

## Folders

- **Work folder**: scans, previews and converted files. It can be deleted at any time; it fills again.
- **Mod projects folder**: your mods. Keep this one.
