# Third-party notices

Vice City Studio is under the [GPL-3.0](LICENSE). It is built on the work of others. Their licence texts are in [packaging/licenses](packaging/licenses), and in the `licenses` folder beside the installed program.

## In this repository

| Folder | What it is | Licence |
|---|---|---|
| `third_party/vicerpf`, and `modloader`, which started from its loader | [vicerpf](https://github.com/0x000NULL/vicerpf) by Ethan Aldrich, [with changes](third_party/vicerpf/VCS-CHANGES.md) | MIT; its own notices are in its folder |
| `third_party/openvi` | [OpenVI](https://github.com/TheoBIET/OpenVI) by Théo BIET, its formats adapter used by the backend, [with changes](third_party/openvi/VCS-CHANGES.md) | GPL-3.0-only; its own notices are in its folder and in `OpenVI.txt` |
| `third_party/sixng` | [SixNG](https://github.com/holdmysocks/SixNG) by holdmysocks, the format decoders OpenVI and the backend use, [with changes](third_party/sixng/VCS-CHANGES.md) | GPL-3.0-only, with ported MIT code (AMD addrlib); its own notices are in its folder and in `SixNG.txt` |
| `third_party/zrox`, which `gamelink` is built on | Z-ROX 0.2.7, the mod runtime of VITrainer: three of its crates, see [SOURCE.txt](third_party/zrox/SOURCE.txt) | GPL-3.0-or-later |
| `savetool` | The GTA VI Save Tool, with parts of Save Garage, GarlicTransfer, XBsync and others | GPL-3.0, with additional terms for Save Garage's parts; see below |
| `app/ViceCityStudio` | Design and some controls after ForzaTech Studio and the FH6 Character Converter | MIT |
| `backend/src/xma.rs`, `backend/src/xma_tables.rs` | The decoder and the tables of WMA Pro and XMA2, after FFmpeg's `wmaprodec.c` and `wmaprodata.h` (Copyright 2007 Baptiste Coudurier, Benjamin Larsson, Ulion; 2008 - 2011 Sascha Sommer, Benjamin Larsson) | LGPL 2.1 or later, used here under the GPL-3.0 |
| `backend/src/forza.rs` | How the car files of Forza are read, after ForzaTools and ForzaTechStudio (Copyright 2023 Nenkai) | MIT |

### Save Garage

Based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage)

This is a modified version of parts of Save Garage, not the official one. NotHGM doesn't make, check or support it. You can support the original at https://savegarage.dev/support. Its notice with the additional terms is [savetool/SAVE-GARAGE-NOTICE.txt](savetool/SAVE-GARAGE-NOTICE.txt), its credits are [savetool/SAVE-GARAGE-CREDITS.md](savetool/SAVE-GARAGE-CREDITS.md), and those of the vehicle builds [savetool/VEHICLE-BUILDS-NOTICE.txt](savetool/VEHICLE-BUILDS-NOTICE.txt).

## Fetched when it is built

| What | Licence |
|---|---|
| [MinHook](https://github.com/TsudaKageyu/minhook) | BSD-2-Clause |
| [Lua](https://www.lua.org) 5.4 (Copyright 1994-2024 Lua.org, PUC-Rio) | MIT |
| [unsafe-libopus](https://github.com/DCNick3/unsafe-libopus), which is libopus in Rust | BSD-3-Clause |
| [Symphonia](https://github.com/pdeljanov/Symphonia) by Philip Deljanov, unchanged | MPL-2.0 |
| [meshoptimizer](https://github.com/zeux/meshoptimizer) and the other Rust crates | see `rust-crates.txt` |
| [HelixToolkit](https://github.com/helix-toolkit/helix-toolkit), [SharpDX](https://github.com/sharpdx/SharpDX), Cyotek.Drawing.BitmapFont, .NET Community Toolkit | MIT |
| [WinUIEdit](https://github.com/BreeceW/WinUIEdit) by Breece Walker, with [Scintilla](https://www.scintilla.org) by Neil Hodgson | see `WinUIEdit.txt` and `Scintilla.txt` |
| Windows App SDK, with ONNX Runtime, DirectML and WebView2 | Microsoft's licences, see `WindowsAppSDK.txt`, `WindowsAppSDK-ML.txt` and `WebView2.txt` |
| [.NET](https://github.com/dotnet/runtime) 8 runtime | MIT, with its own notices in `DotNet.txt` |
| Python 3.11 with cryptography, cffi, pycparser, psutil, lz4 and certifi | each with its licence in `tools\python` of the installed program |

## The game

Grand Theft Auto VI is a trademark of Take-Two Interactive. This is a fan project, not affiliated with Rockstar Games, Take-Two, Sony or Microsoft. `data/names.txt` lists names of the game's files. No file or key of the game is included. The screenshots show the game's content, which belongs to its owners.
