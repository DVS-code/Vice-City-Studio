# Mod Manager

Lists the installed mods. When two change the same thing, the one installed last wins.

Two mods can change the same file, for example each a car's handling, or each a part of the map. Both changes are kept, as long as they aren't to the same value or object. The list says which files a mod shares with others; point at the line to see what comes of each. A few files can't take additions from two mods, and neither can wheel mods saved before version 0.6.1. The second install then stops and changes nothing: make both changes in one mod, or save the wheel mod again. The shared-file merge has not been checked in the game yet.

- **Install mod folder** adds a mod; **Uninstall** takes one out and keeps its folder, so you can install it again.
- **Delete…** uninstalls a mod and deletes its folder from your Vice City Studio mods folder. This is permanent: the folder does not go to the Recycle Bin. The button only shows for mods whose folder is there. A mod you installed from somewhere else keeps its files.
- **Share…** uploads a mod to [vicecitymodz.com](https://vicecitymodz.com), where everyone can download and rate it. The first time, your browser opens and you log in with Discord. Only what gets installed is uploaded, not the pictures and models you made the mod from. Share it again under the same name to update it: its downloads and ratings stay. **Share mod folder…** does the same for a mod that isn't installed. To get mods of others, see [Asset Library](13-library.md).
- **Redeploy** builds all mods again. Do this after a game update, or when the page says that mods were installed with an older version.
- **Last run** shows which changes the game took in its last run.

A mod can also bring [scripts](09-scripts.md) and buttons that open a website or start a program. The app says so before it installs one from a folder. Only install what you trust.

Changes to the map or to cars go into the game's largest archive, 76 GB. The first mod that changes it writes a copy of it, which needs that much free space and takes about three minutes. After that, installing or uninstalling a mod that changes it writes only what changed into that copy, which takes seconds. The copy grows a little each time. When the unused part grows past a fifth of it, the next install writes it whole again.

Close the game before installing. If Darner keeps running after the game's window is closed, end `darner.exe` in the Task Manager first.

## The game doesn't start, or a change doesn't show

1. Is the mod loader installed? See [Game Setup](02-setup.md).
2. Uninstall the last mod and try again.
3. Look at **Last run**. If the file isn't listed, the game didn't need it yet.
