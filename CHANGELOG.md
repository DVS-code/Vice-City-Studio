# Changelog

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
