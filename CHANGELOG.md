## 0.6.0 - 2026-12-19

**New**

- **Animation Editor**: play and change the game's clips, or import movement from a .glb, .gltf or binary .fbx. Playing a changed clip in the game has not been tested yet. See [Animation Editor](docs/11-animations.md)
- **Car Tuning Shop**: run a car on the rollers and watch its power and torque as it pulls through the gears. Change torque and gearing, try performance upgrades, and save tunes. Whether a tuned car drives as the dyno shows has not been tested in the game yet. See [Car Tuning Shop](docs/09-tuning.md)
- **Car Converter**: convert cars from FiveM packs or Need for Speed Unbound model packs. Neither has been tested in the game yet. See [Car Converter](docs/07-cars.md)
- **Character Editor**: put pictures or tattoos on a character's face, or replace the face picture. Their appearance in the game has not been tested yet. See [Skin and face tattoos](docs/11-characters.md#skin-and-face-tattoos)
- **Map Editor**: edit pedestrian navigation and take out collision surfaces. These edits have not been tested in the game yet. The navigation editor changes existing ground; it does not make new walking ground on added platforms. See [Map Editor](docs/09-map.md)
- **Outfit Editor**: print your own pictures on the front or back of clothes. Their appearance when worn in the game has not been tested yet. See [Pictures on clothes](docs/11-outfits.md#pictures-on-clothes)
- **Reading the game ahead**: the app reads character, outfit and map data in the background, so those editors open sooner. A map area you have not viewed may still take seconds to about two minutes the first time. See [Reading the game ahead](docs/02-setup.md#reading-the-game-ahead)
- **Livery Editor**: put your own pictures on a car and see them in the editor. Far-away models stay plain, and some cars cannot take a livery. See [Livery Editor](docs/09-livery.md)
- **Add-on cars**: install a converted car under its own model name; the game car it is built on stays as it is. They can be spawned by name, but driving and traffic behavior have not been checked. See [Adding cars without replacing a stock model](docs/18-add-on-vehicles.md)
- **Car Converter**: a Forza car's own livery, including numbers and window banners, comes along on the paint and glass. See [Car Converter](docs/07-cars.md)
- **Wheel Editor**: import your own rims and tyres or choose from 527 Forza Horizon 6 rims. See [Your own rims and tyres](docs/09-wheel-editor.md#your-own-rims-and-tyres)
- **Scripts**: camera.look and camera.off control the camera; vehicle.speed reads a car's speed. vehicle.speed has not been tested in the game yet. See [Scripts](docs/09-scripts.md)
- **Join Vice City Modz** from the app's Home page and Game Setup.
- **Sound Editor (beta)**: change a vehicle's sounds with another vehicle's recordings or your own. Expect bugs; replacing a sound has not yet been confirmed in the game. See [Sound Editor](docs/07-sounds.md)

**Fixed**

- Fixed: the Mod Manager shows shared files and keeps edits from mods that change the same data file. The shared-file merge has not been checked in the game yet. See [Mod Manager](docs/13-mods.md)
- Fixed: the Part Editor's **Wheels** tab now shows the converted car you are editing.
- Fixed: the Livery Editor shows the whole car in its layout and shows the livery on the 3D car.
- Character and Outfit Editors show skin, eyes, hair and clothing colours with improved lighting.
- Fixed: the Outfit Editor prints pictures as recognizable images, rather than coarse colour patches. The in-game result has not been tested yet.
- Fixed: clothes converted from a 3D model no longer surround the player with huge planes; they are drawn on the body with less detail.
- Shortened on-page help and moved explanations into the user guides.

## 0.5.1 - 2026-12-15

This is a hotfix for 0.5.0.

**Fixed**

- Fixed: opening the Menu Editor's **When pressed** list could show **Catastrophic failure** and stop the app.
- Fixed: new projects now use `Documents\Vice City Studio`. If an older version made `Documents\GTA6 Tech Studio`, this version moves its files into the new folder automatically without overwriting existing files.

## 0.5.0 - 2026-12-14

**New editors**

- **Map Editor**: the whole map in 3D, with every level of detail and layers for roads, lights, sea, collision and navigation. Move, turn, resize, copy, remove and add objects. Add your own models from Blender (.glb) to build places of your own. See [Map Editor](docs/09-map.md)
- **Outfit Editor**: other clothes and colours for the outfits of any character, and your own clothes from Forza Horizon 6, Blender or a downloaded model. See [Outfit Editor](docs/11-outfits.md)
- **Scripts**: Lua scripts that run in the game. See [Scripts](docs/09-scripts.md)

**Menu Editor**

- Choose what a button does when it is pressed: open a screen, a page or a website, run a Lua script, or start a program

**Mods**

- Fixed: the mod loader didn't work with ports of the game that name their files in another way
- The app checks for enough free space before it installs a mod
- Mods work with the **VODKA** port: choose **VODKA** in Game Setup

## 0.4.1 - 2026-12-14

- Fixed: mods were installed but did nothing in the game when it was started with Larp. The app puts the fixed mod loader in place by itself
- Fixed: small parts of converted cars went missing at a distance, with the message "no room left for ..."
- The install no longer shows a warning about `vcs-parts.json`, the app's own file

## 0.4.0 - 2026-12-13

**New editors**

- **Lighting Editor**: change the light of every weather and part of the day, and the colour, brightness and reach of car lights. See [Lighting Editor](docs/09-lighting.md)
- **Wheel Editor**: other rims, tyres, rim colours and finishes, sizes, camber and stance for any vehicle. See [Wheel Editor](docs/09-wheel-editor.md)
- **UV Editor**: move, turn and resize the parts of a model on its texture, with the model beside it. See [UV Editor](docs/09-uv-editor.md)

**Characters**

- Fixed: many characters came out grey in the 3D Viewer and in exports. They now have the colours of their clothes, skin and hair

**Mods**

- Large data files with added lines are packed in seconds instead of minutes

## 0.3.0 - 2026-12-13

**Cars from Forza Horizon 6 (Car Converter)**

- Pick any car of your own copy of Forza Horizon 6 from a list and put it onto a car of the game, interior included. See [Car Converter](docs/07-cars.md)
- Forza's car files also open in the 3D Viewer and the Part Editor
- Fixed: spoilers, skirts and other add-ons of the donor stuck out of converted cars
- Fixed: the windows of many converted cars were grey instead of see-through
- Fixed: converting a second car kept the first one's donor instead of looking for the best match

**Car Converter and Part Editor**

- Fixed: when a door, the bonnet or the boot of a changed car opened, the wrong parts moved with it
- Fixed: new painted parts could come out in the colour of the car's stripes instead of its paint
- Fixed: from far away, and for a moment while loading, the body of some changed cars was missing and the old bonnet or boot showed
- Fixed: some vehicles with a very large mesh, such as the Mamba GT, could not be read or changed

**Menu Editor**

- Fixed: pictures and other elements looked right in the editor but came out cut off, shrunk or moved in the game. The editor now measures them the way the game does
- Pictures keep their proportions when resized, unless Shift is held

If you made a menu with 0.2.0 that came out wrong in the game, open it again: the editor now shows it as the game does. Resize or move the element, then save and install.

**App**

- New: choose the accent colour in **Game Setup**. The picture on the Home page takes it too
- New: **Check for updates** downloads and installs the newest version
- New: **Join Discord**

## 0.2.0 - 2026-12-13

**Plugins**

- New page **Plugins**: install, turn on and off, and remove tools made by others
- Plugins can be written in Python, .NET or anything that makes an `.exe`, and use libraries you already have. See [Making plugins](docs/17-making-plugins.md)
- What plugins can do with a file also shows up in the Archive Browser

**Editing models in Blender (Model Swap)**

- The app sees by itself whether the mesh was rebuilt. The tick box is gone
- Fixed: detailed cars saved by Blender lost parts, or were refused, when points had been added or removed
- Fixed: the wheels ended up inside the body of a rebuilt car
- Fixed: moving whole objects in Blender had no effect on some parts
- New pieces take the game material they are given in Blender, and deleted pieces are gone
- Several files can go into one mod

**Other**

- Fixed: the bodies of some cars were see-through in the 3D Viewer
- New guide [Cars in Blender](docs/07-editing-cars.md); better guides for the Car Converter and Model Swap

## 0.1.0 - 2026-12-12

The first public version.

- Vehicle Browser, Part Editor and Car Converter
- Character Browser and Character Converter
- Menu Editor for the game's menus and HUD
- File Editor for data, texts and textures
- Archive Browser, 3D Viewer, Model Swap and Mod Manager
- Save Editor for the PC port, PS5 and Xbox (beta)
- An installer with everything included
