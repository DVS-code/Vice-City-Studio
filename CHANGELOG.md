## 0.7.6 - not released yet

Neon, an AI helper that works in the app with you, your own turbo sounds, any part of a car can light up, and an **Install in game** that leaves nothing out.

**Neon, an AI helper (new)**

- A chat beside the tabs that does the work in the app while you watch: it opens tabs, presses buttons, fills in values, looks at the 3D view and reads the [guides](https://vicecitymodz.com/guides). See [Neon](docs/19-neon.md)
- It needs a Claude API key of your own, which is stored only on your PC and sent only to Anthropic. The chat shows about what it has cost
- It finds out what is wrong: it checks your folders, the mod loader, what is saved and installed, mods that clash, and the game's last run and crash, and knows the problems we have run into. They are in a new guide, [Fixing problems](docs/20-fixing-problems.md)
- Claude **Max, Ultra and Team** plans include monthly API credits that your key can use. See [Neon](docs/19-neon.md#if-you-have-a-claude-plan)
- It knows the way to make each kind of mod, and writes the code for one where no tab does it: scripts in the **Scripts** tab and data in the **File Editor**, where you see it. See [Mods with code](docs/19-neon.md#mods-with-code)
- It asks before it installs, deletes, overwrites or downloads anything, or leaves your mod folders. It never runs programs or writes into the game's folder
- **Shift + Enter** starts a new line
- Add pictures to a message with the paper clip, **Ctrl + V** or by dropping them: to show a problem, or to put them on a car
- Add sounds and sound banks (`.bank`, `.fsb`, `.awc`) too: Neon makes a `.wav` of every sound in a bank and puts the one you want on your car. See [Sounds](docs/19-neon.md#sounds)
- It handles files and .zips, keeps each chat by itself, and **Undo** puts the mods it changed back
- **Open a report about this** packs the logs and the chat, with its pictures, into a .zip for the Discord support channel, without your key, Windows user name and folders

**Liveries, sounds and scripts**

- **Move window stickers**: new sliders put a sticker anywhere on the glass, such as at the bottom of the windscreen, and make it larger or smaller. This works for the game's own stickers too. See [Window stickers](docs/09-livery.md#window-stickers)
- Fixed: with **Render car** on, a window sticker was repeated all over the glass
- **Your own turbo sounds**: on the **Turbo** card of the **Car Tuning Shop**, **Use own flutter…** takes a sound file that is heard when you lift off, and **Use own whistle…** one for the turbo spinning up. The turbo plays your flutter as its own blow-off valve, each time you lift off after boost but not when the car changes gear, and the rest of the car goes on sounding. See [Turbo](docs/09-tuning.md#turbo)
- **The dyno sounds like the game**: it now plays the game's own turbos too, the flutter by the game's rules, and idle, turbo and flutter as loud beside the engine as they were recorded in the game. See [Turbo](docs/09-tuning.md#turbo)
- **More kinds of sound files**: `.opus`, `.wma`, `.webm`, sound banks and others. See [Sound files](docs/07-sounds.md#sound-files)
- **Sound Editor**: a file of an engine that stays at one speed, such as an idle, could play a quarter too fast. It now keeps the speed you typed
- **Save** in the **Scripts** tab tells you about mistakes: code that can't be read, and functions that don't exist

**Cars and mods**

- **Install in game** saves everything you have open first, in every editor. Before, a car you converted but didn't save in the Part Editor was left out, so only its wheels or sounds reached the game, on the game's own car
- A car goes into the mod that holds its wheels, if there is no other car in it. Otherwise it gets a mod of its own, and both are installed
- Fixed: saving a car into the open mod could replace what the other editors had put there, such as sounds and flames
- Fixed: a converted car lost its own rims, without a word, if you opened another mod before saving it
- Fixed: a car could be saved over another one made from the same game vehicle. Now you are asked first
- Fixed: a car whose only change was its paint could not be saved
- Fixed: the **Sound Editor** could undo sounds, turbo or flames that another page had just changed
- Fixed: after saving a texture, undo could bring back the wrong picture
- Fixed: updating a mod from the library while it was open could put the old version back at the next save
- If a file of a mod is damaged, a copy is kept and you are told, instead of the next save writing over it
- A new **Mod projects folder** is used once you finish typing it, and what you have open is saved into the old one first
- A model named `scene` or the like in a .zip gets the .zip's name

**Map and clothes**

- The **Map Editor** shows what is solid of a model of your own as it is in the game: nothing, a box or several
- Fixed: in the **Outfit Editor**, a copy of an outfit could take the place of another outfit's copy

**Installing**

- Fixed: mods could be installed or removed while the game was running, which could crash it. Now you are told to close the game
- If the game's own files were repaired or changed since, the next install builds the mods on the new ones
- Fixed in the mod loader: parts of a small install could be read as empty if the game handed a file from one handle to another. The app updates the loader
- The setup program only replaces or removes a folder that holds Vice City Studio, and waits until its tools are closed

**Car Converter**

To get these for a car you converted before, **open it in the Part Editor, save it and install it again**.

- Fixed: with CNF, the game could quit at once, with exit code 3, when mods were installed small: the mod loader blocked a fast way of reading files that CNF needs. **Press Install mod loader in Game Setup** to get the new one. Not tried in CNF itself yet
- Fixed: tail lights, brake lights and indicators could float beside the car after a bump, where the new car is shorter or narrower than the game's. The light itself may now come from a little further in
- Fixed: a car could sit a few centimetres to one side, with the wheels deeper in the arches on one side than on the other. Many of Forza's cars have wheels that are a little out of place, such as the 2003 Fairlady Z and the RS7. **Convert the car again** for this one
- Fixed: lamps on the sides of a car got their reflector in the wrong place, and a reversing or tail light could be taken for the rear window. **Convert the car again** for this one
- Models that name files outside their own folder are refused
- Fixed: on 28 of the game's vehicles, such as the '72 Tulip, Stallion and Hustler, a converted car could be without its windscreen and rear window up close

**Lights**

- **Make any part light up**: pick a part of a converted car, or one you added, and choose the lamp it goes on and off with, its colour and its brightness. Good for light bars, strips and badges. See [Make a part light up](docs/06-parts.md#make-a-part-light-up). Not looked at in the game yet
- **The whole lens shines**: a new box for the glass of tail lights, brake lights, indicators and reversing lights
- Orange glass on a headlight or tail light goes on with the indicator, and clear glass on a tail light with the reversing light, if the car has those lamps on both sides. You can also choose the lamp yourself
- Fixed: on a car with only one reversing light, such as the '90 Elegy, a clear left tail light stayed dark when driving
- Fixed: on some cars, such as the Tulip, the tail lights, brake lights and indicators of a converted car were dark from a few metres away
- How bright a converted car's lamps are now goes by their own size, not by that of the game car's lamps. Not looked at in the game yet
- **Single faces** in **Pieces** picks one triangle at a time
- **Only the selected** in the night view shows one lamp by itself, and a click on a lamp's glass picks the lamp
- The Car Converter takes fewer things for lamps that are none, such as the dashboard's warning lights, and keeps the chrome of small bulbs from covering their light
- Based on Lights-VCS, a lighting package made for 0.6.4

## 0.7.5 - 2026-12-30

A map view and a car view that look rendered, converted cars that keep their textures, and **Clear** that leaves the building standing.

**Map Editor**

- **The map looks much better**: bumps, shine, metal, glass and glow on every object, sharp ground instead of a blur, softer shadows, darker corners, reflections in floors, rooms lit by their own lamps, and street lights that light the street. It gets finer still when you stop moving. See [How the view is drawn](docs/09-map.md#how-the-view-is-drawn)
- **Ray traced** draws the ground sharp too: real asphalt, grass and sand instead of a blur
- Fixed: after flying somewhere with **Ray traced** on, the picture could stay blurry, since it was begun before everything near had been read
- The small pictures in **Add object** are drawn the same way. They are made once more the first time you see them
- Fixed: in places with very many objects, some were dropped and read again over and over
- Fixed: **Clear** took walls, floors, ceilings, windows and room lights out of most buildings, as if they were furniture. If you cleared a building with 0.7.4, press **Put everything back** there and clear it again
- Fixed: in one of seven buildings, **Clear** left many things standing in the game, such as tables and bottles, though the editor showed them gone. Press **Clear** again there and save
- **Clear** also takes out floor lamps, wall shelves, plants and the clothes in shops
- Fixed: taking a lot of collision out of one building could crash the game. **Save the mod again** to get this for collision you took out before. If too much goes at once, that part stays as it was and the editor tells you

**Cars**

- **Render car**: a new button in the 3D Viewer, the Part Editor, the Livery Editor and the Car Converter shows the car in a workshop at night, with glossy paint, a mirroring floor and soft shadows. Press it again for the plain view. See [Render car](docs/03-viewer.md#render-car)
- The **Car Tuning Shop**'s dyno stands in the same workshop, with the ceiling's lights mirrored in the paint

**Car Converter**

- **Keep its textures**: the pictures a model is drawn with now come along, such as rust, seats, dashboards and stickers. Before, a converted car had plain finishes only. **Convert the car again** to get them. See [Its textures](docs/07-cars.md#its-textures)
- Fixed: cars made for FiveM lost pictures that were in a `_hi.ytd` file
- A model can have more than one livery picture

**Mod loader**

- With **Darner**, the loader's log could be wiped by the extra copies of `darner.exe` that Darner starts to prepare shaders. The loader now stays out of those, so the log shows the run of the game. If a mod doesn't load in Darner, please send this log
- The `winmm.dll` beside `darner.exe` is now updated together with the loader when the app starts

## 0.7.4 - 2026-12-29

Edit any object of the map, redo the inside of buildings, and see the map in ray traced light.

**Map Editor**

- **Edit asset**: change the colours, pictures, bumps, shine, glow and glass of any object on the map, edit its shape in Blender, and put it in the place of one copy or of all. See [Changing an asset](docs/09-map.md#changing-an-asset)
- **Redo the inside of a building**: clear a room or a whole interior in one click, add things and models of your own, and take out the collision that removed furniture leaves behind. Tested in the game in one building so far. See [Redoing the inside of a building](docs/09-map.md#redoing-the-inside-of-a-building)
- **Ray traced** draws the view with real light, reflections and soft shadows, and saves it as a picture. See [Ray traced pictures](docs/09-map.md#ray-traced-pictures)
- **Your own models** keep their bumps, shine, glow and glass, and their pictures should no longer blur up close. **Save the mod again** to get this for models you added before
- Fixed: an object you changed, moved or deleted could still be seen as it was from far away. For objects changed before, **put them back and change them again**
- What the story puts into rooms for a while, such as wrecks, is hidden unless you tick **Story changes**
- Undo goes back in the order things were done, also between objects, traffic nodes and collision
- Saving a change to collision alone no longer reads where people walk first, which took minutes the first time

**Livery Editor**

- **See the game's own liveries on a car**: pick one under **Show on the car**, in the layout and in 3D. See [Livery Editor](docs/09-livery.md#seeing-the-games-liveries)
- A shop livery you are about to replace is shown as the game has it until you add a picture
- Fixed: after you looked at a car you converted, a livery for the game's own car was saved into the converted car's mod

**Car Converter**

- Fixed: some cars could not be saved on some game cars, with **a vertex without a place** in the message
- Fixed: struts of the game car stayed in converted cars: a brace that stuck through the hood on the Dominator GT and one more, and the wing's struts on the Thrax and three others. **Convert the car again** to lose them
- Fixed: some modded Forza cars came without their engine, with an empty space under the hood. **Convert the car again** to get it
- Fixed: a lamp on the front bumper could be fixed to a door and swing out with it, as on the Corvette ZR1 in place of the Thrax. **Convert the car again** here too
- Fixed: cars converted onto the Thrax could lose their doors, hood and fenders when seen from a distance. **Convert the car again**, or save it again in the Part Editor

**Mod loader**

- Fixed a fault with small installs that could keep a game version waiting forever for a mod's files at the start. **larp AMD** still doesn't start with small installs: tick **Install mods as full copies** there
- Its log says more when a game doesn't start

**Game Setup**

- The mods folder's card says how much room installed mods really take. Windows shows their full size, over 100 GB, which they don't use

**Outfit Editor**

- Fixed: your own clothes came out slightly different each time they were built, in how a few points follow the body. The same clothes now always give the same files

## 0.7.3 - 2026-12-27

Get plugins from vicecitymodz.com inside the app.

**Plugins**

- **Get plugins** on the Plugins page shows what others share on vicecitymodz.com, and installs and updates it. See [Plugins](docs/16-plugins.md#getting-a-plugin)
- Share your own on the website, in its new **Plugins** tab. See [Making plugins](docs/17-making-plugins.md#passing-it-on)

## 0.7.2 - 2026-12-27

Converted cars without white dots in their lamps, with tail lights and turn signals that show at night, a driver who sits in the cabin and hoods that open the right way, and new in the Car Tuning Shop: cams for V8s and longer flames. **Convert a car again** to get everything here for it. For the white dots, the tail lights and the exhaust's sound it is enough to open it in the Part Editor, save it and install it again.

**Car Converter**

- **Hoods of cars with the engine behind** open the right way: on game cars such as the Comet S2, Zorrusso or Thrax the front hood hung on the hinge of the engine lid
- **Pop-up headlights come up**, so that they light the road. Untick **Pop-up headlights up** to keep them shut. See [Forza Horizon 6 cars](docs/07-cars.md#cars-from-forza-horizon-6)
- **Low cars no longer stand too high over their wheels**, as the Aventador SVJ did
- **Doors, mirrors and wings of very detailed cars no longer vanish from the side**: the car is made a little lighter instead
- A fuel flap that was taken for an aerial is back on the car
- An engine lid and a front trunk are called so
- The build's notes no longer list what is missing far off
- **The driver sits where the model has its cabin**, with the steering wheel in their hands. In cars such as the RX-7 they sat in the dashboard
- **Tail lamps that stayed dark at night** on cars built on the Zorrusso and others that name their lamp glass another way light up
- **Tail lights are no longer hidden by the brake light** on cars such as the 911 GT3 RS, and a rear turn signal is no longer a black ball in the lamp at night
- **The engine is heard where the model has it**: a car with its engine in front, built on one with it behind, sounded from the back
- **The exhaust is heard where the exhausts are**, also when you move them. The game has it in the middle of a car, or behind it, whatever the car looks like
- **The white dots in headlights are gone**, by day and with the lights off. New headlights now have the bulb of the game's cars behind their glass, and light up as those do

**Part Editor**

- **Engine sound** on the **Lights and places** tab moves where the engine is heard. On a car you converted before, move it to its engine and save: the exhaust's sound goes to its exhausts then too. See [Lights](docs/06-parts.md#lights)

**Car Tuning Shop**

- **Cams** gives a V8 with an engine sound from Forza the choppy idle of big cams, 0 to 100%. See [Forza Horizon 6 engines](docs/09-tuning.md#forza-horizon-6-engines)
- **Flame lasts** sets how long the backfire's flames burn, up to ten times as long
- Changing the cams or the blow-off valve no longer fails when other mods use every spare engine: the car keeps the one it has

**Mods**

- A mod no longer fails to install with "is listed in the manifest but missing" after an editor took a sound out of it

## 0.7.1 - 2026-12-26

The dark and yellow shade around converted cars and imported rims is gone, FiveM cars bring more of their own, objects you add to the map are really solid, and own glasses, masks and jewellery for characters. **After updating, press Redeploy in the Mod Manager**: that alone takes the shade away, also from mods you made before. For the other car fixes, open the car in the Part Editor, save it and install it again; where it says so, convert it again.

**Cars**

- **Black or yellow shade around converted cars and imported rims is fixed.** A model finer than the game's own made the light around it wrong. Checked in the game with a mod made before
- **Dark patches on the paint** of converted cars are fixed: some panels were filed with the cabin and got the light of an interior
- **From far away a converted car is one closed shell**, without gaps to look through
- Farther models of a car no longer poke through the body, and triangles that were folded over face the right way again
- **When one part can't be built**, saving asks whether to go on without it, where the whole save failed before
- **License plates**: **Long, as in Europe (52 × 11 cm)** makes a plate long and flat. Not tested in the game yet. See [License plates](docs/06-parts.md#license-plates)
- **Car Tuning Shop**: see the car up close, from a few metres or from far off, with the model the game has for each

**Car Converter**

- **Bring its own tyres**, below **Bring its own rims**. **Convert the car again** to get them. See [Its rims, seats and steering wheel](docs/07-cars.md#its-rims-seats-and-steering-wheel)
- **The suggested game cars** also go by the number of doors and by lamps on the trunk lid, and the list says how many doors each has
- After converting, it says where one can see through the car
- **Cars made for FiveM (GTA V)**, **convert them again** to get these:
  - The cabin's leather and the rims have the colours of the pack
  - Roof racks, bars and other extras are kept beside the car, to put into a tuning option
  - The parts of a tuning kit become upgrades of the car
  - A design drawn on the body comes along as its livery
  - Flat pictures of light on the ground are left out
  - Police lights can flash on a car built on an ambulance, the one road vehicle found with lamps for it. Not seen in the game yet

**Livery Editor**

- **A livery on a car you converted is now in its paint**: it goes on all the car's models, for every distance, and every version of the car wears it. Save the car again in the Part Editor, then build the livery again to get it. Seen in the game up close; far off hasn't been checked there yet. It needs a game car the shops have liveries for. See [Cars you converted](docs/09-livery.md#cars-you-converted)
- With that, the shops' own liveries for the game car lie on the converted car too

**Map Editor**

- **Your own models are now solid in the game**: people can stand on them and cars stop at them. Open a map mod in the Map Editor, save it and install it again to get it
- **Solid** chooses what one bumps into: a box around the model, its shape made of boxes, or nothing. A house can be walked into. See [Your own models](docs/09-map.md#your-own-models)
- **A .glb with several objects** can be added as separate objects, each in its place, or as one model
- Models with very many materials or triangles are joined and split so that they fit
- **.blend, .fbx, .dae, .stl and .ply** files are taken too, if Blender is on this PC. Not tried with a real Blender yet
- It tells you when an object is only there for a part of the story or an event
- A damaged list of map changes is shown as a red bar, and nothing is written over it

**Clothes and animations**

- **Own glasses, masks, necklaces, bracelets and watches**, under **Model file** in the Outfit Editor. See [Your own clothes](docs/11-outfits.md#your-own-clothes)
- **Clothes packs** can be `.rar`, `.7z` and `.oiv` as well as `.zip` and folders
- **Folds and shine** of a garment's own pictures are on it in the game, and clothes keep up to four times the detail of the game's
- The lists show a picture of each garment and colour
- **Sleeves of Forza's clothes follow the arms**: 221 of its 1,318 garments had parts on the wrong bones. **Convert them again**
- An open jacket shows the chest under it, and no skin comes through the back or the sleeves. **Convert them again**
- Lenses of glasses are whole, clear or dark
- **Animation Editor**: **Someone else…** plays a clip on any character

**Mods and setup**

- **Game Setup**: choose whether people and clothes, the map or both are read ahead
- **Share…** warns you when a file names your Windows user or your folders, before it goes online
- A mod with scripts and a space in its name is refused at once, and it says so when a mod was installed without its scripts
- **Sound Editor** (beta): a sound that comes out as another one is refused when you save

## 0.7.0 - 2026-12-25

Converted cars bring their own rims and fit their driver, FiveM cars keep their badges and second colour, and many fixes for cars, clothes and maps. To get the fixes for a car you converted before, open it in the Part Editor, save it and install it again; where it says so, convert it again.

**Part Editor**

- **Shine**: choose what a paint flashes in the light, beside **Paint colour**. A near-black with a violet shine makes a midnight purple
- **Paint finish**: matte, satin, metallic, chrome and the game's other paints, beside **Shine**
- **License plates**: a plate with your own picture can leave out the game's letters, and any plate can go without its frame
- **License plates, lamps and seats that you moved no longer jump back** in the game after a kerb or a crash
- **Lamp glass looks as bright as the game's own**: red, amber and clear lamps came out too dark or too dirty
- A converted car no longer keeps the game car's front plate floating before its bumper
- After converting and saving, it says when a hood, trunk or door has nothing of your model to open with
- Saving an opened car under another name keeps its wheels
- **Paint colour** often shone in the wrong colour: the game's nearest paint, whose shine it takes, was looked up wrong. Open the project, save it and install it again
- **Make it the car's own** now holds for every one of the car in the game. Most versions come with a shop's spoiler or hood, which was there instead of yours. Put the part on again and save to get it
- **Copper**, a new finish for exhausts
- An add-on wing or lip no longer hides the trunk and the bumper it stands on. Forza cars converted before are put right when you open them
- Two body kits no longer show through each other while you try them on
- A model made where it belongs on the car stays there, where it was put on the roof and made bigger or smaller
- Black trim, metals and cloth are shown in their own colours, not in the car's
- **Pieces**: pick single things off a converted car and remove only those, where removing a part used to take everything of that material with it. Open the hood, trunk or doors to reach what is inside, click again for the piece behind, or make a piece a part of its own to move it or change its finish. Works on cars you converted before too. See [Part Editor](docs/06-parts.md#single-pieces)

**Car Converter**

- **Bring its own rims**: a converted car now wears its own rims. Turn it off under **How it fits** to keep the game car's. **Convert the car again**
- **The steering wheel is in the driver's hands and turns with them**, and the front seats go where the driver sits. **Convert the car again**
- **Cars made for FiveM (GTA V)** keep their badges and lettering, their second paint colour and their police lights, and the cabin of right-hand-drive cars is mirrored as with Forza's. **Convert the car again**
- License plates no longer sink into the car's own plate holder. **Convert the car again**
- Windows no longer show the game car's inner glass through yours
- **The engine bay stays in the car when the hood opens**: on cars whose hood isn't a part of its own, hoses, covers and trim under the hood went up with it. **Convert the car again** to get the fix, or move the pieces by hand with **Pieces**
- A car whose hoods are all upgrades no longer gets the rim of its engine bay as a hood
- Rear wings that stayed in the air when the trunk opened now go up with it (33 of Forza's cars, such as the M4 GTS, GT-R Nismo and Mustang GTD). **Convert the car again**
- **Paint that could come out blotchy** on some cars, such as a Mustang GT on the Dominator GT: new paint took over shading marks from one spot of the game car. Open the project in the Part Editor and save it again
- Models in one piece whose hood is far larger than the game car's, with the tops of the fenders on it, now get an opening hood. **Convert the car again**
- On the '85 Sentinel, tail lights on the trunk lid now go up with the trunk instead of staying in the air. **Convert the car again**
- **Engines, grilles and metal trim no longer flake to white**: they had surfaces that the game wears down on some cars. For cars you converted before, open the project in the Part Editor and save it again

**Wheel Editor**

- **The Wheels tab could put another mod's rim on your car** when you had that mod open in the Wheel Editor before
- A new imported rim takes a place that none of your other mods use, so two cars don't get each other's rims in the game. **If two of your cars have the same rim**, remove the rim from one of them, import it again and save

**Livery Editor**

- Pictures on doors whose model is inside out are no longer printed on from the wrong side
- It says when a car has too many triangles for the livery to cover all of it
- The edges of pictures no longer have a dark rim
- The 3D view and the template show black trim, metals and cloth in their own colours, so you see what the livery doesn't cover

**Map Editor**

- **Go to** also finds objects by name, nearest first
- **Add object** shows a picture of each model
- Large models of your own are split instead of refused. It says when materials don't fit, and suggests a scale when a model looks made in centimetres
- Textures that repeat many times on your own models are no longer squashed, and texture offset, scale and rotation from Blender are kept
- Objects the game has several times on one spot now move and delete together
- A damaged map list in a mod is no longer taken for empty and overwritten

**Clothes and animations**

- Converted clothes no longer have gaps where their pieces meet, keep more of their detail, and follow the right bones when seen from further away. **Convert them again**
- Converted clothes no longer show stray stitches across the cloth
- Clear parts of a model's pictures are left out, so a logo keeps a rough outline instead of a solid square
- Prints that cover a whole garment are entered at their full size
- Animations made on GTA V's skeleton now move the right finger joints and the neck

**Fixes**

- Edited vehicle models keep their shape when the game bends them, instead of pulling moved parts back to their old place
- A car added as a new one gets skeleton numbers of its own, so the game can't mix it up with the car it was made from
- A new car whose name would clash with something inside the game is refused with a clear message before anything is built
- Uninstalling a mod that adds a car warns you to move the car out of your saves first
- Installing while the game runs stops at once and says so, where it failed after minutes of building
- Saving a car could, rarely, never finish
- Forza cars made by modders came out far too small or in the wrong place when parts were left lying metres away from the car. **Convert the car again**

## 0.6.9 - 2026-12-24

Installed mods take megabytes instead of up to 109 GB, and the liveries of the tuning shops can be replaced with your own.

**Installed mods**

- **Installed mods take about a thousandth of the room**: five car mods that filled 109 GB now take about 126 MB, and each installs in under a minute. Only what is new is kept in the mods folder; the rest comes from the game's own files while you play. Press **Build again** in the Mod Manager to free the room of the mods you have. See [Room on the drive](docs/13-mods.md#room-on-the-drive)
- Tested with larp-more-better. If another program that runs the game has trouble with it, **Install mods as full copies of the game's archives** in Game Setup goes back to how it was.

**Livery Editor**

- **Replace a shop livery**: choose one of the car's liveries from the tuning shops under **Livery for** and put your own pictures in its place. Only cars you give that livery wear it, and the paint can still be any colour. The list has 352 liveries on 147 cars. See [Livery Editor](docs/09-livery.md#replacing-a-shop-livery)

**Part Editor**

- **Paint colour**: fixed black and near-black cars coming out glittering orange in the game. If you made one, open it, save it and install it again
- Fixed "A converted source file is missing" when you saved a converted car, removed or added parts, and saved again. The first save gave the car's files new numbers, but the open editor kept the old ones. You can now go on saving, and undo brings back removed parts after a save too

## 0.6.8 - 2026-12-24

Paint a car in any colour and its whole livery as one picture, put a banner on the windscreen, and use imported rims in three colours.

**Livery Editor**

- **Save template**: paint one picture for the whole car in Photoshop or GIMP and add it, and every side is in its place. See [Livery Editor](docs/09-livery.md#painting-the-whole-car-at-once)
- **On the windows too** puts pictures on the glass as well, for a banner on the windscreen.
- Large pictures no longer come out jagged.

**Part Editor**

- **Paint colour**: choose the colour the game paints a car in, in place of its own mix.
- An imported rim uses all three colours: its largest material takes the first, the next the second, the rest the third. Before, all of it had one colour. Import the rim again.
- The cube in the corner of every 3D view had its front and back swapped.

**Car Converter**

- A mod's body kit with a hood of its own no longer lies over Forza's hood: its hood opens, and Forza's is off while the kit is on. Convert the car again.
- When a mod has bumpers or a hood only as upgrades, it now says to put one on in the Part Editor's **Upgrades** tab.

## 0.6.7 - 2026-12-23

Converted characters fit the game's body and can be worn from head to foot, and many fixes in Model Swap, the Character Editor and the Outfit Editor.

**Character Converter**

- **The model is put on the character's body**: in its pose, its size and its place, hands and fingers too. Before, only its bones were renamed: it kept its own pose and stood about a metre too high, so its parts didn't fit in Model Swap. Convert your models again.
- **Put on an outfit** takes the converted character straight into the Outfit Editor, worn from head to foot. See [Character Converter](docs/12-character-converter.md#getting-it-into-the-game)
- Many more skeletons are recognised: Blender's Rigify, Source (Valve), 3ds Max's Biped, VRoid, Character Creator, VRChat models, GTA V and the game's own.
- Models made of several rigged pieces are no longer torn apart, and models that lie down or face the other way are turned.
- The character to replace is loaded when you press **Convert model**, and animals are refused.
- The bone map it writes is the one it reads, so you can correct it and choose it.

**Model Swap**

- **Clothes and heads with a new mesh no longer fill the world with huge planes.** The game has room for only so many points in each; the mesh is now shared over all of the garment's pieces, and made lighter if it has to be. Make such a mod again.
- Clothes also get the new shape at every distance their file covers.
- **Near and far files too** swaps all three files of clothes and heads at once.
- It says when a new mesh lies far from the old one, such as a longer sleeve, and may bend wrongly.

**Character Editor**

- Saving without a name no longer writes over the look saved before.
- **Put on an outfit…** also takes off what the look doesn't have, such as a jacket, and keeps the colours of what was worn already.
- A shirt under another top is no longer left out, here and in the Character Browser.
- Undoing every change leaves nothing to save, a new name alone can be saved, and opening another mod shows the character without the last mod's changes.
- The chosen character stays chosen when you search or reload.

**Outfit Editor**

- **A whole character as a full outfit**: its head, fingers and feet move with the character's, and the character's own head, hands, feet and hair come off with the clothes. **Reset** brings one back.
- Your own clothes seen from far away: hands and forearms no longer follow the collarbone. Save such a mod again.
- A model with a missing picture can be used; that part gets a plain colour.
- An outfit of nothing but your own piece is shown; it gave an error.
- **Install in game** right after **Save** no longer checks the mod a second time, which took up to half a minute with pictures in it.
- Trying one kind of clothes after another in the list no longer leaves shoes, a top or trousers off. **Reset** brings back what a dress had taken off.
- One **Undo** takes back a picture on your own clothes; it took two.
- Moving a slider and quickly choosing another piece no longer gives that piece the wrong size.
- **Worn in the game as** marks the colours that are worn.

## 0.6.6 - 2026-12-23

Cars that came out stretched, backfires you can hear again, work that no longer gets lost, and shorter waits in most editors.

**Fixed**

- **"The game couldn't be read ahead"**: a dolphin the game has no parts for stopped the reading, at every start. It is skipped now, and the reading is done once.
- **Stretched cars**: a model whose brakes were named as wheels came out too tall or too long, with its wheels beside the arches. The converter now checks that what is named a wheel looks like one, and finds the wheels by their shape or by the arches otherwise. Convert such a car again.
- **Backfire pops are heard again**: the pops were the same as in 0.6.4, but the engine sounds of 0.6.5 are louder and covered them. **Pops volume** is new, and the pops start 8 dB louder with Forza's pops or on a car with an engine sound from Forza. For a mod you have already, save the car again and install it.
- **Work that got lost**: many editors could drop changes you made while they were saving, or when you opened something else. Closing the app with unsaved changes asks first.
- **Menu Editor**: undoing a text, picture or colour after saving now takes it out of the mod too.
- **UV Editor**: it opens converted cars now. In 0.6.5 it failed for every one of them.
- **Save Editor**: values you typed stay when you look at another tab.
- **Outfit Editor**: clothes you bring in go onto the outfit you made them for, also when you click another one meanwhile.
- **Car Converter**: a file you choose while it is busy is opened afterwards.
- An install that is interrupted no longer leaves half a file behind, and a full drive is said before it starts.

**Sound**

- The Car Tuning Shop has a tab **Sound and backfire**, with a card each for the engine, the turbo and the backfire. Each says whether it is about this car or every car.
- **You hear what the game plays**: the dyno plays the mod you have open for the game's own cars too, and turbo whistles at the pitch and loudness measured in the game.
- **Change its recordings…** opens the car in the Sound Editor.

**Faster**

- Saving a converted car: 18 seconds instead of 41 for one with an engine sound from Forza, on our test PC. Building the parts of a car now takes about 5 seconds instead of 30.
- **Map Editor**: a place you open for the first time takes 57 seconds instead of 78, and the map stays open for 3 minutes when you go to another page.
- **Outfit Editor**: Jason's clothes change in about 2 seconds instead of 9, and the outfits show before the list of clothes is read.
- **Installs** leave room in the game's archives, so the next one seldom has to write a whole archive again. Your next install also brings a newer mod loader.
- The app starts and opens its pages a little sooner.
- The first car on the dyno, the wheel editor, texture lists, uninstalling a mod and the check before an install take a fraction of the time they did.

## 0.6.5 - 2026-12-23

Badges on converted cars, doors for one-piece models, clothes and engine sounds from GTA V, characters that look like they do in the game, and an Animation Editor you can pose in. **Save a car you converted again** in the Part Editor and install it to get them.

**Part Editor and Car Converter**

- **One paint on every panel**: a door could be another shade than the car, and its window trim white. When the body's own meshes were full, what came last went onto whatever material was left. It now gets the body's material.
- **No more vanishing doors and mirrors**: a mirror or a door in a mesh of the game car's cabin wasn't drawn from the side, as the game leaves the cabin out when it can't be seen. Outside parts stay out of those meshes now.
- **The exhaust is heard**: a Forza engine with exhaust upgrades could be too large for the room the game has for a car's sounds, and then its exhaust was silent. The sounds are made to fit now.
- **The backfire comes out of your exhaust with upgrades on too**: the game's exhaust upgrades brought their own place for it, where the game car's pipe was.
- **Wipers are black**: they could have the colour and the chips of the car's engine paint. For cars converted from now on.
- **Badges**: Forza cars keep the marks on their hood, trunk, fenders and bumpers. See [Cars from Forza Horizon 6](docs/07-cars.md#cars-from-forza-horizon-6)
- **Doors on one-piece models**: doors, hood and trunk are cut out of a car whose body is one mesh, so they open.
- **Heads under the roof**: the seats go down, by 10 cm at most, when a car is too low for the people in it.
- Dark layers just behind the paint no longer show through it, badges stay sharp when a model is made lighter, and small loose parts of the game car, such as an air filter, no longer stay on a converted one.
- **GTA V engine sounds**: the card **Engine sound** takes `.awc` files of GTA V and FiveM cars too. So far only tried with recordings made for the test.

**New cars**

- **Several new cars at once**: two cars made of a game car with many add-on parts, such as the Dominator GT, could keep the game from starting. Save one of them again in the Part Editor and install it.
- **A new car could crash the game when it appeared**, by bad luck with the size of its model. The Mod Manager offers **Build again** for the mods you have, which fixes it.
- **Name in the game**: give an add-on car its own maker and name, shown when you get in. See [Add-on vehicles](docs/18-add-on-vehicles.md#its-name-in-the-game)
- New cars are in the game's list of all cars, which garages and the phone's car app go by. Whether they show up there hasn't been checked.

**Liveries, plates, stickers, prints and own models**

- **Your pictures are new textures now**: until now each took the place of one of the game's, two mods could pick the same one, and there were only so many. Liveries are twice as sharp, 2048 by 2048 pixels.
- Your own window stickers are checked in the game.

**Outfit Editor**

- **Clothes from GTA V and FiveM**: **GTA V or FiveM clothes…** reads `.ydd` and `.ytd` files from a folder or a `.zip`. So far only tried with clothes made for the test. See [Your own clothes](docs/11-outfits.md#your-own-clothes)
- **Keep its own picture**: clothes you bring in keep their pattern, logos and seams.

**Asset Library**

- A new page to browse, download, rate and upload mods of vicecitymodz.com, and **Share…** in the Mod Manager. See [Asset Library](docs/13-library.md)

**Car Tuning Shop**

- **Turbo**: a new card sets how loud the car's turbo is in the game, up to a safe limit, and **Bring it forward** makes it loud enough to hear over the engine. Its **Whistle** can be one of Forza Horizon 6's. See [Turbo](docs/09-tuning.md#turbo)
- **Blow-off valve**: a car with a Forza engine sound can have one of Forza Horizon 6's, heard when you lift off at high revs, on the dyno just as in Forza. A car that gets a turbo engine from Forza gets one with it.
- **Forza Horizon 6 engines on the dyno**: play any engine of your own Forza on the rollers, and put it on a converted car. If Forza has a `mediapc\audio` folder, you choose between its modded sounds and the vanilla ones; the Car Converter, blow-off valves and backfires offer both too. See [Forza Horizon 6 engines](docs/09-tuning.md#forza-horizon-6-engines)
- Fixed: the app could close by itself when the mouse moved over a page with a 3D view, most often on the dyno.
- More made-up engines to try: V6 and straight six with a turbo, three and five cylinders, V8, V12 and W16 with a turbo.
- **A Forza engine sounds more like it does in Forza**: with its air intake, at the right speed, each part as loud as Forza has it, and never with the exhaust of an engine without a turbo on one that has it.

**Characters, in every character tool**

- **The right hair**: a hairstyle was matched to its strands by guesswork, and more than half of them got another's. Lucia wore the fur of a mask. The game's own link is used now, for 836 styles.
- **Faces in proportion**: the view was as wide as for cars, which stretches a face seen from near by.
- **Fabrics and prints**: clothes show the game's cloth, such as the camouflage of Jason's shorts, where they had one flat colour.
- **Skin, hair and eyes** are as light as in the game, measured beside it. Jason's eyes are blue again.
- **Everyone else too**: 17 other characters were put beside themselves in the game.
  - Hair has the game's own colours, from root to tip: Billy's is crimson and Andrea's goes red at its ends. Most people had the same grey-brown.
  - Prints on clothes and tattoos are shown, and make-up is.
  - Patterned clothes have their pattern, such as striped tops and camouflage.
  - Chains are gold or silver as they should be, and glasses have dark or clear lenses.
- No white socks in shoes that are worn without, no underwear showing through a top, and no shirt through the sleeves of a jacket.

**Animation Editor**

- **Changed animations play in the game**: checked for the first time, with Jason's way of standing and walking and with clips that a script plays.
- **Pose by hand**: click a joint and drag it. A hand or a foot takes its arm or leg along, and keys on the time line move the pose from one to the next. See [Posing by hand](docs/11-animations.md#posing-by-hand)
- **New clip from this…** adds a clip of your own beside the game's, and **Copy for a script** gives the line that plays it.
- **Often used** opens what Jason and Lucia do when they stand, walk, run, sprint and dance. The game keeps those under names nobody would search for.
- **Mirror**, **Backwards**, and **Do the same to all clips here**.
- The search finds clips by their own names too, and leaves out some 8,500 groups that have no clips.
- Fixed: where a group has several clips of one name, such as the four speeds of Jason's walk, only the first could be opened and changed.
- Fixed: 728 groups, such as the poses in a car's seats, opened without their clips.
- **Move over the ground** keeps the character in view.

**Script Editor**

- `ped.outfit` dresses a Jason or Lucia that you put there.
- `player.animation` and `ped.animation` play a clip. See [Scripts](docs/09-scripts.md#functions)

## 0.6.4 - 2026-12-22

Backfires that work again, louder pops, a more detailed dyno with the game's own flame, Forza's exhaust upgrades on the game's, lights as they look at night, and better hair.

**All vehicle tools**

- **Cars in one colour**: some cars were shown in two colours, such as a grey hood and bumpers with red doors on a car converted onto the Dominator GT, or a green body with a red roof on the Comet. A stripe pattern in the game's files was taken for the paint. They now have the paint they have in the game.

**Part Editor**

- **Generate lights**: a button on the Lights and places tab shows the car at night with its lamps on, as the game lights them: each lamp shines the game's own beam pattern on the road in its colour, brightness, reach and width. Switch on the high beams, fog lights, brakes, indicators and reversing lights, and move or tune a lamp to see the light follow. See [Lights and places](docs/06-parts.md#generate-lights)

**Car Tuning Shop**

- **A new car has a sound of its own**: a Forza engine on a car added as a new car also changed the game car it was made from. Now only your car gets it, for up to three new cars at a time. Save a car you made earlier again in the Part Editor to give it one.
- **A new car has a tune of its own**: tuning a car added as a new car also tuned the game car it was made from, and it drove with that car's engine. It has its own handling now, which starts as a copy. Save a car you made earlier again in the Part Editor to give it one. See [Adding cars](docs/18-add-on-vehicles.md)
- **The backfire is here now**: the Backfire Editor is a card of the Car Tuning Shop. The car on the rollers backfires when the throttle shuts at high revs: the flame at each of its exhausts, drawn from the game's own effect (its pictures, sizes, timing and colours, checked beside the game's flame in slow motion) at the colour and size you set, and the pops it has in the game (bangs or crackles), as loud as the mod makes them beside the engine. **Backfire now** gives one at once, **See the exhaust** turns the view to it. See [Backfire](docs/09-tuning.md#backfire)
- **The car on the dyno looks as it should**: its plastic, seats, engine and metal no longer have the body's paint, wheels with camber turn without wobbling, and the backfire comes out at the exhausts you placed in the Part Editor, the way they point, also out of a hood. See [On the dyno](docs/09-tuning.md#on-the-dyno)
- **A better dyno cell**: a VCS flag on the front wall that the fan's wind stirs, a VCS banner, tyres, a tool chest, oil drums, cones and a fire extinguisher.

**Backfire**

- **The backfire works again**: with Forza's pops in, no car backfired, with neither flame nor bang. The game keeps the file the pops are in loaded all the time and knows its size and layout, and Forza's pops made it larger. They now go into the same file at the game's size, each where the game's own was. **Save your backfire mod again** (pick another sound and back) to get this.
- **Louder pops, at their full length**: Forza's pops were cut short to fit and sounded quiet next to the game's own deep ones. They keep their length now and are made louder, with their loudest moments rounded off.

**Livery Editor**

- **Side window stickers in the shop**: the game has 21 stickers for the side windows but never showed them in a shop, not even on the 22 cars that list them, as they had no menu. **Add to the shop** now gives them one, and is there for the side windows of every car. In the game, the zion2 listed all 21 and showed them on its side window. See [Window stickers](docs/09-livery.md)

**Car Converter**

- **Clearer engine sounds**: a converted car's engine and exhaust are stored at a higher quality, with less hiss in the high notes (about 8 dB less noise on Forza's Integra), and as loud as the game's own engines, without clipping. A car's sound files are about half again as large.
- **Forza's exhaust upgrades**: a converted car's exhaust sounds like Forza's at each upgrade. Its stock exhaust has Forza's Stock sound, and the game's three exhaust upgrades have Forza's Street, Sport and Race. When you choose another exhaust from the list, it is the same at every upgrade. See [The engine's sound](docs/07-cars.md#the-engines-sound)
- **No car loses its engine sound**: a converted car's engine now goes on one of six spare engines in the game that no car uses, so no other car has to give up its sound for it. A car with Forza's exhaust upgrades still takes the place of another car's engine that has upgrades too, while there is one free. See [The engine's sound](docs/07-cars.md#the-engines-sound)
- **The exhaust at its most upgraded**: where only one exhaust sound is used, it is Forza's Race exhaust, not its stock one.

**Installing**

- **Saving says what it is doing**: saving a car shows each model as it is built, where before it said only "Building…" for up to half a minute.
- **Slow first installs are announced**: the first mod that changes one of the game's archives has the archive copied out of the game, which takes a few minutes. The install now says so while it works, where before it looked stuck.

**Character Editor**

- **Hair that looks like hair**: hair was a flat, nearly black mass, and loose strands broke up into dots. Strands are now as wide from every side, take the light as a head of hair does with a soft sheen, and have smooth edges. The Outfit Editor shows it too.
- **Far fewer bald people**: about one person in five was bald, because which strands their hairstyle is made of isn't known. They now wear the closest style that is known, in their own hair colour. See [Character Editor](docs/11-characters.md)
- **Hair stays under hats**: it no longer pokes out through them.
- **Eyelashes that fit the eyes**: where a character's own lashes can't be used, the stand-in ones were made for wider eyes and reached past the corners of Lucia's, a brown smudge towards her temples. They are now fitted to the width of each eye.

## 0.6.3 - 2026-12-21

A Backfire Editor for the flame and the pops, an Animations tab that opens a car's doors in the Part Editor, clean paint for converted cars, and Lucia's eyelashes.

**Backfire Editor** (new, under Vehicle Tools)

- **The flame**: any colour, and bigger or smaller. A blue flame 2.5 times the game's size was seen in the game, both from a burnout with performance parts and at speed. The game has one backfire for every car, so it changes for all of them, trucks too. See [Backfire](docs/09-tuning.md#backfire)
- **The pops**: Forza Horizon 6's backfire sounds (V8, I4, Rotary and eight more) from your copy of Forza take the place of the game's pops. **Play one** plays them in the app. Choose all pops, or only the bangs or the crackles (each car has one kind, or none).

**Part Editor**

- **Animations** tab: a switch for each door, the hood and the trunk swings it open in the view, with what you put on it. **Open all** and **Shut all** too. See [Animations](docs/06-parts.md#animations)
- **Clean paint**, beside the mod's name: the parts you put on get none of the game car's rust, dirt or mud, and the game can't paint one door or the hood another colour. It is on for converted cars: a Silvia on the '97 Penumbra FF had rust patches and a white door in the game, and is clean now. For a car you converted before, open it, tick **Clean paint** and save it again.

**Character Editor**

- Lucia's upper eyelashes stand out from the edge of her lids, as in the game. They lay flat along the lid before. Jason's are as they were.

**Scripts**

- New: `vehicle.shop(car)` lists what the car's mod shop offers (engine, exhaust, turbo too), and `vehicle.item(car, item, true)` fits one. `fx.fire("veh_exhaust_backfire", car, ...)` plays one of the game's effects, `ped.spawn(...)` puts a person in the world. See [Scripts](docs/09-scripts.md)

## 0.6.2 - 2026-12-21

Your own models with all their pictures in the game, shadows and the time of day in the Map Editor, converted cars whose hood opens and whose lamps have their points of light, eyebrows, eyelashes and stubble in the Character Editor, and a fix for larp-more-better.

**Converted cars**

- **No more dents or holes**: the big pieces of a converted car were thinned for the models the game draws from further off (the middle one is drawn from a few metres away) until nothing more could be merged, so curved panels such as a carbon roof could be flattened until the inside showed through, and the paint looked crumpled. They are now thinned no further from their shape than they need to be, and their shading follows what is left. **Open the car in Car Parts and save it again**, then install it again.
- **The hood opens**: when the mod a Forza car came from had changed its hood or front bumper, the converted car had none of its own and Forza's went into a tuning option, so the car drove without a hood and nothing opened. Forza's own is on the car now and opens with it. **Convert the car again** to get it.
- The game car's gas struts for the hood and trunk are hidden with the rest of it: they popped up when the hood opened.
- **No stray white dot**: a converted car could show a bright dot that never went out, such as one at the foot of the rear window of a car made on the Willard. It was a lamp of the game car's that is always on (its boot light) borrowing one of the converted car's points of light. **Install the car again** to get the fix; no need to save it again.
- A lamp on the body takes a lamp of the game car's that is on the body too, where the game car has that kind of lamp on its body and on its trunk lid. Some cars have their only brake lamps on the trunk lid (the Zion Cabrio): there the converted car's brake lamps still rise with it, or they would not light up when you brake.
- **Their own points of light**: the bright dots the game draws on the bulbs and LEDs of a lamp that is on are now on the converted car's own LEDs, rings and bulbs, one each. Before, a converted car had none. **Open a converted car in the Car Workshop and save it again** to get them. See [Cars from Forza Horizon 6](docs/07-cars.md#cars-from-forza-horizon-6)

**Character Editor**

- **Stubble**: Jason has his stubble. It is drawn fine and see-through over his face, as the game paints most of it into the face and grows short hairs over it.
- **No seam at the neck**: where a body has no skin picture in the game's files (the game paints it while it runs, as for Lucia), it now has the colour of the face right up to the neck, and the legs' picture is toned to match. Before, Lucia's neck showed where her face ended.
- **Skin has its bumps**: faces an outfit puts on had no bump map, and Lucia's body had one made for another part of the body. Clothes whose outfit gives them their own bump map now use it too. Skin shines a little less.
- Characters have their eyebrows and eyelashes, as the game gives every character whatever the outfit. Lucia and Jason had none before. The edge of short hair fades out instead of ending in a hard line. Full beards are still missing; Lucia's eyelashes look like a brown fuzz over her lids for now.

**Map Editor**

- **Shadows**: objects cast shadows in the sun, as in the game, about 300 metres around where you look. **Shadows** below **Time of day** turns them off. See [Time of day](docs/09-map.md#time-of-day)
- **The model search keeps up with your typing**: the search under **Add object** looked through the map's some 318,000 models at every key while the window waited. It now looks in the background and shows the answer to the last key.
- **The search boxes take typing**: clicking into the model search under **Add object**, or the place box under **Go to**, didn't put the cursor in it, so nothing could be typed there.
- **Every material its own picture in the game**: your own models wore one picture in the game, that of their first material. Now each material wears its own, as in the Map Editor, and see-through parts of a picture (leaves, fences, trusses drawn on flat cards) are cut out. Their colours are the picture's own: the game's concrete no longer greys them. Checked in the game with a Forza stage made of 13 materials. **Save the map mod again** and install it again to get it. See [Your own models](docs/09-map.md#your-own-models)
- **Your own model from an .obj**: **Your own model (.glb or .obj)…** takes an .obj too, with its .mtl and its pictures (PNG, JPEG, TGA, BMP or DDS). It is made into a .glb with the pictures in it.
- **Your own models show their pictures** in the Map Editor: a .glb with its pictures inside it, as Blender exports them, was drawn in plain colours.
- **Time of day**: the sun, the sky, the haze and the light follow the time you pick, and at night the street lights glow. The view has a sky now, and its colours are toned as a camera would take them, so sunlit walls no longer turn flat white. See [Time of day](docs/09-map.md#time-of-day)

**Mods**

- Fixed: with larp-more-better, the game stopped at startup (exit code 0x80000003) when mods were installed. The mod loader now starts before the game does, as that runner loads mods only just before the game runs. The app puts the new mod loader in your mods folder when it starts, while the game is closed.

**Livery Editor**

- **Add to the shop** in the Livery Editor's window stickers: a car whose shop has no stickers for a window (most have none for the side windows, and some none for the windscreen or sunstrip) can be offered the game's, so a converted car isn't limited to what the car it was made of had. See [Window stickers](docs/09-livery.md#window-stickers) If you made one with the 0.6.2 that was out for a few hours on 2026-12-20, open its window stickers once (the side ones were put in the wrong list) and install the mod again.

## 0.6.1 - 2026-12-20

Converted cars were looked at in the game: paint, cabin, gauges, lamps, license plates, and getting in. The rest has not been tested there yet, such as fitting upgrades in a tuning shop, window stickers, ride height and tunes.

**Cars you converted before: convert them once more** to get the fixes below. Saving one again brings only some of them.

**License plates**

- **License plates tab** in the Part Editor: choose one of the game's plates, put your own text or picture on it, and add or leave out the one at the front. The other vehicle tools show it too. See [License plates](docs/06-parts.md#license-plates)

**Converted cars**

- **Working gauges**: the speedometer, rev counter, fuel and temperature gauges of cars from Forza move. See [Cars from Forza Horizon 6](docs/07-cars.md#cars-from-forza-horizon-6)
- **Steering wheel on the right**: the cabin of such a car is mirrored, so the driver gets in on the left and sits at the wheel. You can turn that off when you convert it.
- **Exhaust and license plates can be moved**: the Lights tab is now called **Lights and places**. It also shows where fumes and backfire come out, and where the plates sit. Cars from Forza bring their own places.
- The app tells you when a car has no hood or bumper of its own because a mod turned it into an upgrade, and puts it on the car with one click. It also tells you when tail lights, brake lights or indicators are switched off.
- Fixed: the paint of converted cars had dark smears and blotches.
- Fixed: the donor's interior colours showed up in the cabin of converted cars.
- Fixed: tail lights, brake lights and indicators of converted cars stayed dark.
- Fixed: small points of light from the donor's own lamps showed on converted cars at night. Saving the car again in the Part Editor is enough for this one.
- Fixed: a trunk lid or spoiler could be invisible in the game.
- Fixed: the game was given wrong sizes for the parts of a car saved in the Part Editor.
- Fixed: a mod that only changed the colour of a lamp could not be saved.
- `vehicle.spawn` in scripts brings a car as one of the game's own versions, so its lamps work. Add-on cars too.

- **Engine sounds from Forza Horizon 6**: a converted car brings its engine and exhaust, or any other engine of Forza you pick. See [The engine's sound](docs/07-cars.md#the-engines-sound)
- The **Livery Editor**, **Car Tuning Shop** and **Vehicle Browser** show the car you converted. **Model** below the list switches between it and the game's own. Liveries can be put on converted cars.
- Saving a converted car again in the Part Editor keeps the livery, tune and sounds that are in its mod.
- **Upgrades**: a car from Forza Horizon 6 brings its bumpers, hoods, skirts, spoilers and roll cage as upgrades for the game's tuning shops, those of a mod too. If a mod changed the car's own parts, you choose which are on it. See [Its upgrades](docs/07-cars.md#its-upgrades)
- **Upgrades tab** in the Part Editor: see each part the tuning shops can fit to a car, and put your own model in its place. See [Upgrades](docs/06-parts.md#upgrades)
- Upgrades you fit on the **Upgrades tab** stay on the car in the Parts, Lights and Wheels tabs, and show in the Livery Editor, Car Tuning Shop and Vehicle Browser.
- Fixed: installing a car with lights of its own, which every converted car has, could make the game crash while it loads. The same could happen with mods that add to the map or to outfits, and with longer animation clips. Install your mods again, or press **Build again** in the Mod Manager.
- Fixed: **Install in game** in the Part Editor left out wheels changed on the Wheels tab after the car was saved.
- **Lights and places tab** in the Part Editor: move and turn the headlights, tail lights, indicators and other lamps of a car, and change their colour, brightness, reach and beam, or turn them off. See [Lights](docs/06-parts.md#lights)
- A converted car shines with the lights of its own model instead of the game car's.
- The game's window stickers fit the windows of a converted car. Save the car again to get this.
- Fixed: modified cars from Forza could get red trim, side windows or mirrors, and fenders that looked dark in the Car Tuning Shop.
- Fixed: the paint of some converted cars, on the Cypher, Elegy or Jubilee for one, was patchy.
- The **Car Tuning Shop** opens a converted car's own mod, so its tune goes where the car is.
- Cars from Forza come with their whole engine bay and interior, with leather, fabric, carpet, plastics and metals told apart. Convert a car again to get them.
- Fixed: a Forza mod whose `.zip` has the car's own `.zip` inside was taken for something else. It converts now, and modified cars kept outside Forza's folder find their engine sound.
- Fixed: the lamps of cars from Forza were plain plastic. They now get the game's lamp glass in clear, amber or red. Convert a car again to get them.
- Fixed: a converted car with very many triangles could miss parts, such as doors or body panels. It is now made lighter until all of it fits.
- Wheels you change on a car now show in every vehicle tool, and a converted car keeps them in its own mod.
- **Window stickers** in the Livery Editor: change the colours or the picture of the stickers the game's shops offer, or add your own. See [Window stickers](docs/09-livery.md#window-stickers)
- Fixed: livery mods made by two people took the same place in the game, so one car showed the other's livery. New liveries take a place at random. One you made earlier keeps its place: take it off with **Remove from mod** and make it again to move it.
- Fixed: the same for your own models in the **Map Editor**: those of two people's mods could show each other's picture. New models take a place at random, one with a sharp picture where there is one.
- **Ride height** in the Wheels tab: raise or lower a car, front and rear apart. See [Ride height](docs/09-wheel-editor.md#ride-height)
- The Part Editor shows the car standing on the grid instead of halfway in it.
- The app says hood and trunk everywhere, no longer bonnet and boot in some places. Searching for either still finds them.

**Faster**

- Installing a mod that changes cars or the map writes only what changed. In our test the first install went from 118 to 13 seconds, and the next one took 7.
- Checking a mod before it is saved went from 110 to 5 seconds, and saving a large converted car from 181 to 15.
- Own pictures go into a mod faster: one of 2048 x 2048 pixels took 30 seconds in our test, and takes 4 now.

**Sounds**

- Several mods that give a car another car's sound can be installed together.
- The **Mod Manager** can uninstall a mod and delete its folder in one step. See [Mod Manager](docs/13-mods.md)
- The **Car Tuning Shop** plays a car's own recordings on the dyno, also those of a converted car, instead of a made-up engine. See [The sound](docs/09-tuning.md#the-sound)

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
