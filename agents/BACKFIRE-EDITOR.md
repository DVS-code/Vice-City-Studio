# Backfire editor: research and plan (2026-12-21, overnight)

The owner asked (2026-12-21, during the overnight run): a backfire editor for how a car's backfire looks, its colour, making it
bigger, and the sound it makes (maybe in the Sound Editor), with the backfire sounds in Forza Horizon 6's files as options to import.
The owner: converted cars with converted sounds work in the game (tested, not beta).

**Status: researched, not built.** Nothing below was seen in the game. Everything is **[offline]**.

## What the game has

- `packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/_common/exhaust_vfxs.zmt` (PSO; `vicerpf convert` writes it as XML,
  21,882 bytes). It is a mod kit like the other `_common` lists: 14 kit entries (type `_0x0CAEF606`, slot `0x2A1B3FE0` =
  joaat("exhaust_vfx"), checked), 2 of `_0x51AAB7C1`, 2 of `_0x63368D27`, and **13 exhaust effects** (type `_0xB97F4CB1`):
  - `name`: the option's hash (none found in `data/names.txt` nor by guessing colour words).
  - `_0xF9A20C98`: the effect, `0x0CEAAB99` on 11 of them, `0x9F3E87A0` and `0x59C82DBA` on one each (names unknown).
  - `_0x1DA5CFF0`: 22 hashes, the same list on all 13: `exhaust` and `exhaust_1` to `exhaust_10` (joaat checked), 11 more unnamed:
    likely where on the car the flame comes out (that the Part Editor's **Exhaust** places are these bones is UNVERIFIED).
  - `_0x921E0B22`: a colour, ARGB as a u32: `0xffee82ee` (violet), `0xffff008e`, `0xff00d9ff`, `0xff00ff9c`, `0xffd491ff`,
    `0xffff0000` (red), `0xffffff00` (yellow), `0xff2fff45` (green), `0xffffffff` (white), `0xffff00ff` (magenta), `0xff0000ff`
    (blue); `0` on the two with the other effects. `_0x2788F2F9` and `_0xE440E986` are true on the 11 coloured ones, false on the
    other two: likely "use the colour".
  - So the game likely sells coloured exhaust flames in its tuning shops (a kit slot `exhaust_vfx`), 11 colours over one effect
    (not seen in a shop).
- No backfire sound name is in `data/names.txt` (`backfire`: 0 lines). Where the game's backfire pops are and how a car picks them is
  unknown. `docs/07-cars.md` says a converted car keeps the game car's backfires.
- Size: not in this table. It would be in the effect (`0x0CEAAB99`, a particle effect asset): not looked for.

## What Forza Horizon 6 has

`ForzaHorizon6/mediapc/audio/FMODBanks/Backfire_{F6,I3,I4,I6,Rally,Rotary,Scallop,V12,V6,V8,W16}.bank` (506 bytes each, the event
data) with `.assets.bank` (76 to 405 KB): RIFF `FEV ` files holding an FSB5 sound bank; `Backfire_V8.assets.bank` has 12 sounds,
mode 15 (Vorbis). The owner calls them modded sound clips.

## Plan

1. **Colour** (smallest, most likely to work): a Backfire tab (Part Editor, or the Car Tuning Shop beside the exhaust) that lists the
   13 effects with their colours, lets one be recoloured (edit `_0x921E0B22`, keep `_0x2788F2F9`/`_0xE440E986` true), and puts the
   chosen one on the car: either as the car's own kit option in slot `exhaust_vfx`, or by recolouring the shared entry (changes every
   car with that option: say so). Check in the game: a car with the option fitted, a backfire on demand (rev against the limiter,
   then lift; pads `rev.txt`/`accel.txt`), frames at night.
2. **Size**: find the effect `0x0CEAAB99` (the particle assets, `vicerpf refs` on the hash), its emitter sizes; a scale on a copy.
3. **Sound**: find how the game plays backfires (audio metadata, `core.metadata.rpf`, the way `forza_sound.rs` found the engines),
   then decode the FSB5 Vorbis sounds of the chosen Forza bank (as the engine import does) and put them in the car's own sounds,
   so other cars keep theirs. This belongs with the engine sound import (not beta per the owner), not the Sound Editor (beta).
