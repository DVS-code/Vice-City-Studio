# Game Setup

## Vice City Studio

- **Accent colour**: the colour of buttons, marks and the picture on the Home page. **Windows colour** goes back to the one Windows uses.
- **Check for updates** looks for a newer version on GitHub. If there is one, the app can download and install it, and opens again afterwards. It only looks when you press the button.
- **Join Discord** opens the invitation in your browser.

## Game installation

The folder with `game_scarlett_master.exe` and the `.rpf` archives. Vice City Studio reads your own copy of the game and never writes to its archives.

## Compatibility layer and mods folder

The program you start the game with. **Darner** keeps its mods in `%LOCALAPPDATA%\darner\mods`, **VIctory** in `%LOCALAPPDATA%\victory\mods`, **VODKA** in `%LOCALAPPDATA%\VODKA\mods`. For **Larp** or another program, choose **Custom folder** and pick its `mods` folder: the one the program loads its own DLL mods from.

**Install mod loader** copies the loader there. The game refuses archives that were changed; the loader hands it the rebuilt ones and switches that check off in memory while the game runs. For Darner it also puts a small `winmm.dll` beside `darner.exe`, which starts the loader. If another mod already has a `winmm.dll` there, it is left alone and you are told. Starting Darner with `GTS_NO_MODLOADER=1` leaves the loader off.

The loader also runs the [scripts](09-scripts.md) and buttons of mods. An older loader in the folder is replaced when you install a mod.

**Open loader log** shows what the loader did in the last run. If it says that it registered and nothing more, the game was started in a way it doesn't know; send that file with your report.

## File names

The archives hold numbers instead of names. A list with most of the names comes with the program. After a game update, **Update name list** reads your copy of the game for new ones. It takes 15 to 20 minutes and needs a lot of memory.

## Folders

- **Work folder**: scans, previews and converted files. It can be deleted at any time; it fills again.
- **Mod projects folder**: your mods. Keep this one.
