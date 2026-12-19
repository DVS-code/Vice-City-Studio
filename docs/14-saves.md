# Save Editor

Edits saves of the PC port (Darner), a PS5 and an Xbox: money, skills, items, ammo, unlocks, progress, vehicles and outfits.

Work through the steps at the top. Nothing is written until step 4. Every download is copied to the backup folder before anything changes (the Help tab shows where it is), and the PC port's save folder is backed up before a save is added.

## PC port

The saves are on this PC, so there is nothing to sign in to. Saving adds a new version of the save. The one you had stays until the game saves over it. To undo it, close the game and delete the folder of the new version, which is shown after saving.

**Edit › Convert** turns a PS5 save into a PC port autosave, or puts a PC port save's progress into one of your own PS5 saves, so it stays locked to your PSN account. A save from a newer game version than the PC port's may not load there.

## PlayStation 5

A PS5 locks each save to its console. GarlicSaves unlocks it and locks it again on a volunteer's PS5, so yours doesn't have to be jailbroken. Your save file and PSN account ID are sent to their service for this.

- PC and PS5 have to be on the same home network, with the PS5 on its home screen.
- Delete the game's saved data on the PS5 before sending the edited save: the PS5 doesn't overwrite saves. The originals are backed up on this PC.
- Turn off the automatic upload of saves while testing, so that the cloud copy doesn't come back.

A PS5 save has two locks. The outer one is tied to your console; GarlicSaves opens and closes it. The inner one is the game's own, and the app handles that itself, on your PC.

When something goes wrong:

- **No GTA VI save found**: the PS5 only has one once the game has written it. Play until the first autosave, or save in a safehouse, then quit to the home screen and connect again. The PS5 user signed in must be the one who plays.
- **Can't find the PS5**: both must be on the same network and the PS5 on its home screen. Type its IP if the search misses it. The first time, Windows may ask to allow network access: allow it on private networks.
- **Rejected with result 0x11**: the pairing belongs to another PSN user. Pair again while your user is signed in on the PS5.
- **Upload doesn't start**: the PS5 must list **GTA6 Save Tool** in Data Transfer. If it doesn't, check the Windows firewall and try again.
- **Rate limited**: GarlicSaves limits jobs per minute. Wait a moment and retry.

## Xbox

The saves are read from your Xbox cloud storage after you sign in with Microsoft. Uploading is experimental: Xbox may refuse it, and your cloud save then stays as it was.

- **Upload refused (HTTP 403)**: Xbox said no to the write. Signing in again doesn't help. The reason Xbox gave is in **Details** and in `Logs\xbox.log` in the save tool's folder.
- **Different from the one you downloaded**: you played after downloading. Download again and redo the edit, so newer progress isn't lost.

## Limits of the game

- Cash: $20,000 in hand (more is wiped). BuckMe: $2,000,000 normally; more needs **Allow BuckMe above the game's limit**. Family savings: $2,000,000.
- Ammo: each type's full load. **Set all ammo** writes up to 9,999, which the game may cut back.
- Strength 5, cardio 4, focus 4, bars 100, skills 99.

## Credits

Based on Save Garage by NotHGM, https://github.com/NotHGM/save-garage. This is a modified version, not the official Save Garage.
