GTA VI Save Tool  (PlayStation 5 + Xbox beta, story mode)
=========================================================

Edit your GTA VI story save from a Windows PC. No jailbreak needed.
Pick PlayStation 5 or Xbox at the top left of the app.

What you need
  - Windows 10 or 11
  - An internet connection: each start sends your licence key and a
    scrambled (hashed) ID of this PC to xuvo.dev to check it
  - Your PS5 and this PC on the same home network
  - A free GarlicSaves account (https://garlicsaves.com/register). GarlicSaves unlocks
    and re-locks the save on a volunteer PS5, so your save file and PSN account ID are
    sent to their service for that step.

How to use
  1. Unlock the tool with the Xuvo launcher and your licence key. After that you can also
     open GTA6SaveTool.exe directly on the same PC and Windows account.
     A key works on one PC. If you replace your PC or reinstall Windows, contact Xuvo support.
     Windows may show "Windows protected your PC" because the app isn't signed:
     click "More info" > "Run anyway". If Windows asks to allow network access,
     allow it on private networks (it's needed to talk to the PS5).
  2. Follow the four steps in the app: Connect > Get your save > Edit > Send back to PS5.
     Each step explains what to do on the PS5; hover the "?" marks for help.

Your files
  Saves, backups and edits:  Documents\GTA6 Save Tool
  Sign-in and PS5 pairing:   %APPDATA%\GTA6SaveTool
  Licence key (encrypted):   %LOCALAPPDATA%\Xuvo\GTA6SaveEditor
  Every save is backed up before it is changed.

Xbox (beta)
  - Sign in with the Microsoft account that owns the gamertag. Saves are downloaded from
    Xbox cloud storage; no console connection is needed.
  - Uploading is experimental: Xbox decides whether an app may write to a game's cloud
    saves, and may refuse (HTTP 403). If it does, your cloud save is not changed. The
    reason is in Documents\GTA6 Save Tool\Logs\xbox.log (no passwords or tokens).
  - Every upload backs up the cloud copy first, checks what it wrote, and puts the
    original back if anything fails. Try it on a save you can afford to lose first.
  - Quit GTA VI everywhere before downloading or uploading.

PC port (Xbox version, started through darner)
  - Pick "PC port" at the top left. The app finds the PC port's saves on this PC; open one,
    edit it, then save it back in step 4. Saving adds a new version of the save, and the save
    folder is backed up first. To undo, close the game and delete the new version folder.
  - Edit > Convert works both ways: a PS5 save becomes a PC port autosave, and a PC port
    save's progress goes into one of your own PS5 saves (so it stays locked to your account).
  - Close the game and darner before saving. A save from a newer game version than the PC
    port's may not load there.
  - Any save can be opened by path (step 2 > Open a save file): PS5, Xbox or PC port is
    worked out from the files.

Unlocks (Edit > Unlocks)
  - All 62 cheats (the way the game unlocks them; tested on PS5 by EizoVoid). The 62nd, Super
    Jump, is Save Garage's find and hasn't been tested on a PS5 yet.
  - All 80 Progression challenges, with their counters.
  - Clothing for Lucia, Jason or both: "Confirmed clothing" (the safest set) or the "Full
    catalogue" (experimental: 1,402 items for Lucia and 1,488 for Jason; the game may drop a few).
  - Tattoos: the confirmed set, or all 53 (experimental).
  - Making locked items buyable in the shops.
  - Saved outfits: copy ready-made outfits into Jason's or Lucia's Saved Outfits (up to the
    10 the game lists), including Jason's black and blue fursuits, or remove one. Pick it
    from the wardrobe in game; the fursuit mask can only be put on outdoors.
  - Experimental parts are labelled. Your save is checked after every change.

Progress (Edit > Progress)
  - 100% completion: tick the checklist lines to complete (stunts, robberies, fencing,
    collectibles, activities, challenges, the compendium...). Lines only the game can do
    (the story, optional tasks, gang operations and a few more) are shown as "play it".
  - Reveal the whole map.
  - Story fixes: Raul won't call Lucia (Chapter 4) and Monty's intel, offered only when a
    save is stuck there.
  - Consumables: fill each character's pockets to the most the game allows.
  - Load-in position (experimental): pick where the player appears when the save loads.
  - These use Save Garage's own engine. Save Garage tested them on a PS5 (a save completed
    this way read 100%); we haven't re-tested them. Experimental lines are labelled.

More in Edit
  - Summary: completion %, story, challenges, money and the BuckMe / Family Savings statement.
  - Vehicles > Change a garage vehicle (experimental): turn a car parked in one of your garages
    into another vehicle, including ones the game normally won't store, such as the Rhino Tank.
    It keeps the garage spot, keys and registration; its upgrades, paint and plate go. The 21
    Spawn Vehicle cheat vehicles are listed first, under their cheat-menu names. Plates don't
    stick (the game gives the vehicle a plate of its own), so load it in game once before
    relying on it. Aircraft (such as the P-996 LAZER) can't get out of a garage spot;
    swapping your personal vehicle is the way to try one.
  - Replace save (experimental): put the whole progress of another GTA VI save into your
    own save, so it stays locked to your account. Pick one of the other saves on this PC or
    any file, then Check shows both side by side before anything changes.
  - Edit every slot at once (step 2, PS5 and Xbox): the same edits for the autosave and every
    manual save in a download. Nothing is replaced unless every slot passes.

Good to know
  - If BuckMe is frozen after the story, an older version's "unlock every locked shop entry" did
    it. Open the save and press Edit > Money > Fix BuckMe, for the autosave and each manual save.
  - Keep PS Plus auto-upload off for GTA VI while you test edits.
  - Before sending a save back, delete GTA VI's saved data on the PS5; the PS5 won't
    overwrite existing saves.
  - Editing saves is at your own risk. Keep your backups.

Licence: GPL-3.0. The source code is in source.zip. Includes GarlicTransfer's PS5
transfer code (GPL-3.0, earthonion) and an Xbox cloud-storage client based on XBsync
(GPL-3.0, D3FEKT), and EizoVoid's cheat unlock mapping (GPL-3.0). Not affiliated with Rockstar Games or Sony.

Wardrobe catalogue, saved outfits, vehicle records, weapon recipes and the Progress page: Based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage)
This tool contains a modified version of parts of Save Garage's data and code (see
SAVE-GARAGE-NOTICE.txt in the app's data folder). It is not the official Save Garage, and
NotHGM doesn't make, check or support it. Support the original: https://savegarage.dev/support

Vehicle builds: most vehicle records are built from part lists of the SaveRift native
vehicle catalog (Copyright 2026 SaveRift contributors, Apache-2.0) and Neon Tide by
NeonTideVI (GPL-3.0-or-later), as collected by Save Garage. See VEHICLE-BUILDS-NOTICE.txt
in the app's data folder for the details and the Apache licence text.

Saved outfits: the ready-made outfits are Save Garage's (see above). The blue fursuit is from
gta6-fursuit-save by v.victory (GPL-3.0-or-later).

Progress page: Save Garage's own save engine (version 1.56.2), copied with only its imports
changed, from the source of After Hours Save Lab (an unofficial modified version of Save
Garage). SAVE-GARAGE-CREDITS.md in the app's data folder lists the people Save Garage
credits for it, among them EizoVoid (cheats) and the players who shared the Raul story fix.
