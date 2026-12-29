# Mod Manager

Lists the installed mods. When two change the same thing, the one installed last wins.

Two mods can change the same file, for example each a car's handling, or each a part of the map. Both changes are kept, as long as they aren't to the same value or object. The list says which files a mod shares with others; point at the line to see what comes of each. A few files can't take additions from two mods, and neither can wheel mods saved before version 0.6.1. The second install then stops and changes nothing: make both changes in one mod, or save the wheel mod again. The shared-file merge has not been checked in the game yet.

- **Install mod folder** adds a mod; **Uninstall** takes one out and keeps its folder, so you can install it again.
- **Delete…** uninstalls a mod and deletes its folder from your **Mod projects folder**. This is permanent: the folder does not go to the Recycle Bin. The button only shows for mods whose folder is there. A mod you installed from somewhere else keeps its files.
- **Share…** uploads a mod to [vicecitymodz.com](https://vicecitymodz.com), where everyone can download and rate it. The first time, your browser opens and you log in with Discord. Only what gets installed is uploaded, not the pictures and models you made the mod from. Before it goes online, the app looks for your Windows user name and your folders in its files and tells you if others could read them there. Share it again under the same name to update it: its downloads and ratings stay. **Share mod folder…** does the same for a mod that isn't installed. To get mods of others, see [Asset Library](13-library.md).
- **Redeploy** builds all mods again. Do this after a game update, or when the page says that mods were installed with an older version.
- **Last run** shows which changes the game took in its last run.

A mod can also bring [scripts](09-scripts.md) and buttons that open a website or start a program. The app says so before it installs one from a folder. Only install what you trust. A mod with scripts can't have a space in its name; the app says so before it builds anything.

## Room on the drive

Installed mods take about as much room as their own files, and installing takes less than a minute. The mods folder holds only what is new; the rest comes from the game's own archives while you play.

- **Mods you installed before version 0.6.9** are full copies of the game's archives, up to 109 GB. Press **Build again** when the page offers it, or **Redeploy**, and that room is free again.
- **Windows shows the full size** for these files, as if they were still copies. **Size on disk** in their properties is what they really take, and [Game Setup](02-setup.md#compatibility-layer-and-mods-folder) says it too.
  On a drive with exFAT or FAT32 they are full copies.
- **Don't copy, zip or move the files in `mods\rpf`** to another drive: they can become full size there, and lose what belongs in them. Install the mods again instead.
- **After a game update**, press **Redeploy**. Until then the loader leaves the changed archives out, and the game starts without those mods.
- If the game has trouble with your mods, you can go back to full copies in [Game Setup](02-setup.md#compatibility-layer-and-mods-folder).

Close the game before installing. If Darner keeps running after the game's window is closed, end `darner.exe` in the Task Manager first.

## The game doesn't start, or a change doesn't show

1. Is the mod loader installed? See [Game Setup](02-setup.md).
2. Uninstall the last mod and try again.
3. Look at **Last run**. If the file isn't listed, the game didn't need it yet.
