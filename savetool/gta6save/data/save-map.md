# Save map

What the tool shows in Edit > All data: one card per part of the save. Written for players.
The research behind it (how things were found, how sure we are) is in docs/13-save-atlas.md, not here.

Format, per part: `### <save name> | <title>`, then one paragraph, then optional lines starting with
`Edit in:`, `Careful:` or `Linked: <save name>, <save name> | <what they share>`.
After editing, run `python tools/build_atlas.py`.

## About this save

### MasterVersion | Game version
The version of GTA VI that wrote this save. It changes when the game updates.
Careful: Don't change it. The game uses it to read the rest of the save.

### SimpleVariables | Clock, weather and save ID
The in-game date and time, the weather, and this playthrough's ID. Every save from the same new game shares that ID.
Careful: Leave "moneyCheated" and "PlayerFlags" at 0. They record cheating.

### ScriptInitialSpawn | Where you load in
Where you'll be standing, as which character, and the time of day when you load this save. Also the real-world date the save was made.

## Lucia and Jason

### PlayerPed | Current character
Who you're playing as, where you are and your current health.

### PlayerCharacter | Skills and relationship
Strength, cardio, focus and the other skill levels for each character, and how Jason and Lucia get on.
Edit in: Player

### ScriptCharacterPhysique | Fitness history
Each character's fitness state, and a dated history the game keeps for it.
Edit in: Player

### ScriptTemperament | Relationship counters
Counters the game keeps for Jason and Lucia's relationship.

### PlayerAppearance | Outfits and looks
Saved outfits, what each character is wearing, armour, tattoos and how dirty or wet they are.

### ScriptAppearanceDirector | Outfit in use
Which saved outfit each character has on.

### ScriptOutfits | Outfit history
Outfits used recently, so story scenes don't repeat them too soon.

### PersChars | Tattoos, scars and story deaths
Where tattoos, scars and dirt sit on each character, and which story characters have died.
Careful: The list of deaths contains story spoilers.

## Inventory and money

### 0xd3f59a5e | Inventory
Everything Lucia and Jason own: money, clothes, weapons, ammo, vehicles and items. Lucia's inventory also holds the shared BuckMe account. The 16 small inventories are vehicle trunk stashes.
Edit in: Money, Items & ammo, Unlocks
Careful: Items here are linked to each other. Editing by hand is the easiest way to break a save.
Linked: Vehicles, ScriptFence | each car's save ID
Linked: ScriptVehicleTracking | each car's serial number
Linked: ScriptBankLedger, ScriptOutfits | which character owns what

### ScriptBankLedger | BuckMe history
Your checking and Family Savings history as BuckMe shows it, plus money waiting to be paid in.
Edit in: Money
Careful: Money waiting to be paid in clears by itself when checking has room. Leave it alone.

### ScriptFence | Fences
What you've sold to fences, cars waiting at a fence, and every car you've sold.
Linked: Vehicles | the cars you've parked at a fence

### ScriptPartnerFencing | Partner's fencing job
A fencing job your partner is running.

## Unlocks and progress

### 0x6df5d2cf | Unlocks (part 1)
What you've unlocked and what shops sell you: clothes, weapons, cheats, upgrades. Also a few story switches, including the one that freezes BuckMe.
Edit in: Unlocks
Careful: Don't switch on entries you don't recognise. Some are story switches, not items.
Linked: 0xd3f59a5e, 0xdbf71c51 | weapons you own and have seen

### 0x7f587594 | Unlocks (part 2)
The second half of the unlock list.
Edit in: Unlocks
Careful: Don't switch on entries you don't recognise. Some are story switches, not items.

### 0x038b7dfc | Unlocks (part 3)
Space for more unlocks. Empty in a normal save.

### 0x84ca8078 | Unlocks (part 4)
Space for more unlocks. Empty in a normal save.

### 0x148e710f | New unlocks
Items the menus still mark as new.

### Challenges | Challenges
The challenge lists and which ones you've completed.
Edit in: Unlocks

### ScriptMissionChallenges | Mission challenges
Challenges inside the mission you're on.

### ScriptGameCompletion | 100% checklist
Everything that counts towards 100% completion, and how far you've got with each.

### ScriptFlow | Story progress
Where you are in the story: missions done, what's unlocked next, and story events waiting to happen.
Careful: Don't edit by hand. A wrong value here can stop the story from moving on.
Linked: ScriptCachedTimer | timers for story events

### ScriptCachedTimer | Story timers
Countdowns for things the story will do later.
Linked: ScriptFlow | the story event each timer belongs to

### 0xbb410330 | Objectives done
Objectives the story has marked as complete.

### ScriptTutorials | Tips seen
The help tips you've unlocked and seen.

### ScriptContentPersistent | Story switches
Switches and counters the missions keep between sessions.
Careful: Don't edit by hand.

### Factions | Factions
Faction data. Empty in most saves.

### ContentPools | World content
Which sets of world content are active.

### ContentTags | World content switches
Switches that turn parts of the world on or off as the story goes on.

### 0xc99f0815 | Content swap
A slot the game uses to swap one piece of content for another. Usually empty.

## The world

### FogOfWar | Map revealed
The parts of the map you've uncovered.

### Discovery | Places found
Shops, businesses and locations you've found, in the order you found them.
Linked: ScriptGameCompletion, Enterprises | the same places

### 0xdbf71c51 | Things you've seen
Weapons and other things your characters have come across.

### 0xe4fcc5fa | Collectibles
Collectibles you've found, and when.

### Enterprises | Criminal compounds and gangs
Each compound's state (when it was last attacked, robbed or restocked) and which gangs you know.
Linked: Discovery | the same places

### Robbery | Robberies
Every robbery: who took part, the safes and cameras, the places hit, and the codes you've learned.

### 0x749dffa7 | Random-event cooldowns
How recently each kind of random event happened, so the same ones don't repeat too soon.

### 0xf3401149 | Background-event cooldowns
Cooldowns for events in the background of the world.

### Persistence | Changes to the world
Things you've changed in the world (broken, moved or looted), and when they reset.

### 0xbc20f32c | Moving locations
Locations the story moves around. Usually empty.

### ScriptPersistentProps | Placed objects
Objects the story has placed in the world. Usually empty.

### StuntJumps | Stunt jumps
Whether stunt jumps are on.

### Camera | Camera
Your camera view settings.

### Audio | Ambient sound
Background sound settings for areas of the map.

### MiniMap | Minimap
Minimap settings.

### Garages | Garages
Garage data.

### PersistentDataStore | Extra data
A small store of extra game data.

## Vehicles

### Vehicles | Your cars
Each of your vehicles, stored in the game's own compact form.
Careful: Don't edit by hand. Each car carries a check value, and a car that fails the check may not load.
Linked: 0xd3f59a5e, ScriptFence | each car's save ID

### ScriptVehicleTracking | Where your cars are
Where each of your cars was left, whether it's impounded, and the car each character drove last.
Linked: 0xd3f59a5e | each car's serial number

### ScriptVehicleSummoner | Vehicle delivery
The paid vehicle delivery service: when you bought it and how often you've used it today.

## Phone, media and social

### ScriptCellphoneSim | Phone and contacts
Your SIM cards, ringtones, themes and contacts.
Linked: ScriptTextMessage | your message threads

### ScriptTextMessage | Text messages
Your messages and threads, and which ones you've read.

### ScriptSocialMedia | Social media
The accounts and posts on in-game social media, and what you've seen.

### ScriptNewsApp | News
News articles you've read.

### ScriptCellphoneGallery | Photo albums
Your phone's photo albums.

### Photos | Photos
The photos you've taken.
Linked: ScriptUGCPhotos | the same photos

### ScriptUGCPhotos | Your photos
The photos you've taken, as the phone stores them.
Linked: Photos | the same photos

### RadioStations | Radio
What each station is playing and has played.
Linked: 0xd3f59a5e | the station each car was last tuned to

### ScriptRadioFlow | Radio unlocks
Songs and track lists you've unlocked.

### ScriptPodcastEpisode | Podcasts
Podcast episodes and how far you've listened.

### InGameMedia | Videos seen
Videos the game has already shown you.

### ScriptMediaDisplay | TVs
The TVs in your properties: on or off, channel and volume.

### ScriptChitChat | Conversations heard
Chats you've already heard, so they don't repeat.

### AIDialogue | Mission dialogue
Dialogue counters for side missions.

## Activities and shops

### ScriptShops | Shops
Shop changes, closed shops and shop tips you've seen.

### ScriptSportsActivities | Activities
Activities you've unlocked, such as the gym and fishing.

### ScriptArcadeGames | Arcade games
Your progress and high scores on arcade cabinets.

### ScriptHeist | Heists
Heists you've unlocked and the one in progress.

### ScriptLaw | Police
Police and heat state from scripts. Usually empty.

### ScriptAmbientObjective | Side activities
Side activities and how far you've got with each.

### ScriptAmbientInteraction | Random encounters
Random encounters you've had or unlocked.

### ScriptEntityInteraction | Interactions
Things you've interacted with, and ones that are blocked.

### ScriptPartnerSwitcher | Switching characters
Data for switching between Jason and Lucia.

### ScriptPlayerCharacterSchedule | Daily routines
What each character does when you're not playing them.

### 0xe576e2f2 | People you know
The characters you've met, and which of Jason and Lucia knows them.
Linked: ScriptCellphoneSim, ScriptBankLedger, Robbery | the same people

### ScriptTimeOfDayCheckpoint | Time checkpoint
A time-of-day checkpoint for missions.

### ScriptItemEffect | Item effects
Effects from items you've used.

### 0xa9bfefa7 | Script data
A small piece of mission data.

### 0xc2789fda | Script data
A small piece of mission data.

## Stats

### 0x0635cbd9 | Stats
Every stat the game keeps: kills, distances, money earned and spent, and thousands more.
Edit in: Stats

## Field notes

| Field or ID | Note |
|---|---|
| `0x35fbea7b` | Freezes BuckMe when it isn't 0. The story uses it from Starting From Zero until Operation Savage Glory. Use Money > Fix BuckMe to clear it after the story |
| `0x72151ac3` | BuckMe money waiting to be paid into checking. Clears by itself |
| `0x92a8e532` | Payments waiting to clear into checking. Leave alone |
| `0xc0000002` | Lucia's inventory. Also holds the shared BuckMe account |
| `0xc0000003` | Jason's inventory |
| `0xc0000004` | Spare character inventory (empty) |
| `0xc0000006` | Spare character inventory (empty) |
| `0xc0000007` | Spare character inventory (empty) |
| `SpGameIdHigh` | This playthrough's ID (first half). Shared by every save from the same new game |
| `SpGameIdLow` | This playthrough's ID (second half) |
| `RealWorldTimeStamp` | When the save was made, in real-world time |
| `LastTimeOfDay` | In-game date and time. The game's calendar is set in 2019 |
| `labeledBuildVersion` | Game version that wrote the save |
| `moneyCheated` | Records money cheats. Leave at 0 |
| `PlayerFlags` | Records cheat use. Leave at 0 |
| `crc` | Check value for this car's data. Don't change the car without updating it |
| `Seed` | A random number the game uses for robberies in this playthrough |
| `fHealth` | Current health |
| `SaveKeys` | Each car's save ID, also used in Vehicles |
| `SerialNumbers` | Each car's serial number, also used in Where your cars are |
| `OwnedWeaponsHistory` | Every kind of weapon this character has owned |
| `UnlockItemPackedDataArray` | Unlock state: 0 locked, 15 available |
| `DeathInfos` | Story characters who have died (spoilers) |
