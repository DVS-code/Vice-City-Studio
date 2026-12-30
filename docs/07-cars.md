# Car Converter

Puts a car model of your own, or one from the internet, onto a car of the game.

It goes in four steps, shown at the top of the page. **Next** and **Back** move between them, or click a step.

1. **Import**: choose the model (`.glb`, `.gltf`, `.obj`, a `.zip` with one, or a pack of FiveM or Need for Speed cars). A `.glb` with the car broken down into parts works best: see **Preparing the model** below.
2. **Configure**: choose the game car it replaces, the donor. The best matches by wheels, body, number of doors and lamps on the trunk lid are listed first; **Other vehicle** takes any. Under **How it fits** choose how it is scaled, and tick **Swap ends** when its front comes out at the back.
3. **Materials**: every material of the model is listed with its colour, how many triangles use it, and the finish of the game car it gets: paint, glass, headlight, tail light, lamp glass (clear, amber or red), metal, rubber, plastic or livery. The converter's own choice is already set; change it where it guessed wrong. **None (left out)** leaves those parts out of the car, an interior you don't want for example. **Part classes** in the preview shows the finishes in colour.
4. **Build**: check the summary and press **Convert and open in the Part Editor**. In the [Part Editor](06-parts.md) you can still move or remove parts. Save and install it like any other mod.

## Going on with a saved car

A car you converted and saved is not converted again. Open it as it was saved:

- on the Car Converter, under **Saved conversions**: pick it and press **Open in the Part Editor**. **All saved mods…** lists every one;
- or in the Part Editor, with **Open saved** at the top.

Change it, then save and install it again. A livery, a tune or sounds you put into its mod since stay in it.

The other vehicle tools show it too. The Vehicle Browser, Livery Editor and Car Tuning Shop have a box **Model** below their list of cars: it shows the car you converted last, and has the game's own car and your other conversions as well.

Cars you converted before version 0.6.1 keep their old lamps, cabin and places. Convert them once more to get lamp glass, working gauges, a cabin without the donor's colours, and the exhaust and license plates in the right places.

## Cars from Forza Horizon 6

If you have Forza Horizon 6 on this PC, its cars can be put into GTA VI directly: press **Forza Horizon 6…** in the Import step, pick a car and go on with **Configure**. Nothing has to be unpacked or prepared. If the game isn't found by itself, choose its folder at the bottom of the list.

- You get the car as it is sold, with its whole engine bay and interior, each piece in a fitting finish: leather, fabric, carpet, plastic, metal and so on.
- Doors, hood and trunk open if they do in Forza.
- A car with a livery of its own in Forza (race and drift cars: numbers, sponsors, window banners) keeps it, on the paint and on the windows. It shows up close and from a few metres; far off the car is plain. It needs a donor whose models have the game's sticker material: on some cars only the closest model has it, and then the livery shows only with the camera right at the car (the build's notes say so).
- **Badges**: the marks on its hood, trunk, fenders and bumpers come along, with their own colours, outline and relief. They are printed like a livery, so what is said there goes for them too. Badges inside the car and stitching are left out.
- Its lamps are lamps: the glass of headlights, tail lights, brake lights, indicators and side markers gets the game car's lamp glass in its own colour, and the lights shine from where this car has them, in its own colours. The bright dots the game draws on a lit lamp's bulbs and LEDs are on this car's own. You can change them: see [Lights](06-parts.md#lights).
- Its upgrades come with it: see **Its upgrades** below. So can its engine: see **The engine's sound**.
- Forza keeps the size of the tyres elsewhere. It is worked out from the wheel arches; if a car stands too high or too low, choose **To the wheels, same proportions**.
- **Pop-up headlights** come up, as the game's cars can't raise them: shut, they would shine on nothing. To keep them down, untick **Pop-up headlights up** under **How it fits**.
- **Steering wheel on the right**: people in the game only get in and drive on the left. So the cabin of such a car is mirrored, with its steering wheel, seats and dashboard. Writing in the cabin is then mirrored too, but not the gauges. To keep it as it is, tick **Keep the steering wheel on the right** under **How it fits**; the driver then sits on the left, without a steering wheel.
- **Gauges**: the speedometer, rev counter, fuel and temperature gauges work. They are where the car has them, with the dials of the donor. The game only moves the needles in some views, the same as on its own cars.
- Forza's files are only read. The cars belong to its makers: use them for yourself and don't share the converted mods.

A car's `.zip` from `media\Cars` can also be opened in the [3D Viewer](03-viewer.md), or added as a part in the [Part Editor](06-parts.md).

### Its upgrades

The bumpers, hoods, skirts, spoilers and roll cages Forza offers for a car come along, and so do those a mod added. They take the places of the game car's own upgrades, so a tuning shop in the game can fit them. A car modified with other people's mods works too: choose its `.zip` in the Import step.

- **Configure** has a card **Upgrades** that says what comes with the car and what a mod changed.
- If a mod replaced parts of the car itself, **On the car** chooses which are on it: Forza's own, with the mod's as upgrades, or the mod's, with Forza's own as upgrades. The converter finds them by comparing every part with the car as Forza sells it.
- Each game car has only so many places for upgrades. Pick a donor with many if you want them all. Those without a place, and body kits, are kept beside the car: see [Upgrades](06-parts.md#upgrades) in the Part Editor, where you can also swap and replace them.
- The places left over, and those Forza has nothing for, are empty: the shop lists them, but nothing is fitted.
- Fitting them in a tuning shop of the game has not been tested yet.

### The engine's sound

With a Forza car, **Configure** has a card **Engine sound**. It picks the sound the car has in Forza, and lets you choose another engine or exhaust. **The game car's own** leaves the sound as it is.

- The sounds are read from your own copy of Forza Horizon 6, which is not changed. If it has a `mediapc\audio` folder, where sound mods go, choose **Modded** or **Vanilla** on the card. To use packs from somewhere else, choose **Folder of engine sounds…**.
- A few cars have no engine sound of their own in Forza. Give those another one from the list.
- The **Car Tuning Shop** plays the converted car's own sound on the dyno.
- You can also give the car any other engine in the list. Those most like its own come first.
- **Exhaust upgrades**: in Forza many cars sound different with each exhaust upgrade. With the car's own exhaust, the game's stock exhaust sounds like Forza's Stock, and the game's three exhaust upgrades like Forza's Street, Sport and Race. The card tells you which sound goes on which. An exhaust you choose from the list is the same at every upgrade.
- The engine pulling, coasting and idling come along. So does the sound of the air intake, mixed into the engine's, and a car with a turbo in Forza gets its blow-off valve. Engine and exhaust are as loud against each other as Forza has them, within limits. The horn, the turbo's whistle, gear changes and backfires stay the game car's. The [Car Tuning Shop](09-tuning.md#backfire) can give every car Forza's backfire pops, and [change the engine later](09-tuning.md#forza-horizon-6-engines).
- Most engines in the game are shared by several cars. So that those don't change, the sound goes on one of the game's spare engines, which no car uses. There are six of them, one per converted car.
- A car with Forza's exhaust upgrades first takes the place of an engine only one car has and that has upgrades too, since no spare engine has them. That car gets your game car's old sound instead, and saving tells you which car it is. When those are all in use, it goes on a spare engine with one exhaust sound.
- A car [added as a new car](18-add-on-vehicles.md) has a sound of its own, for up to three such cars at a time. After that, the game car it is built on sounds the same.
- Afterwards the recordings are in the mod like any others: open it in the [Sound Editor](07-sounds.md) to make them louder or replace one.
- Tested in the game on a few cars, including on a spare engine.

## Cars made for FiveM (GTA V)

Choose the pack as you downloaded it (`.zip`, `.rar` or `.7z`) in the Import step. If it is unpacked already, choose the car's `.yft` file and leave its `.ytd` beside it. A pack with several cars, or a car with liveries, asks you which to take. Then go on with **Configure**.

- You get the body with its interior, glass and lights. Doors, hood and trunk open.
- **Livery**: the car's own liveries can be printed on its paint. A design drawn on the body itself comes along the same way.
- **Textures**: put all the car's `.ytd` files beside the `.yft`. Rust and scratches on its paint come along too. See [Its textures](#its-textures).
- **Badges and lettering** come along where they are small enough, in chrome or black. Number plates are the game's.
- **Paint**: the pack's first colour is shown. What it paints in its second colour is a part of its own, **Paint second**, that you can give another finish. The leather of the cabin and the rims have the pack's colours too.
- **Extras**: roof racks, bars, spoilers and other parts the car can have in GTA V are kept beside it. Choose one on the Part Editor's [Upgrades](06-parts.md#upgrades) tab and press **Put into a tuning option**.
- **Tuning kits**: the parts of the car's own kit become upgrades of the game car, as with [Forza's](#its-upgrades). Kits of other cars aren't read.
- **Police lights**: of the game's road vehicles only the ambulances were found to have lamps that flash. A police car built on an ambulance takes them; on any other car its lights stay dark. The flashing hasn't been seen in the game yet.
- **Rims**: the car's own, see [Its rims, seats and steering wheel](#its-rims-seats-and-steering-wheel). Brakes, handling and sound are those of the game car you choose, not the pack's.
- **Steering wheel on the right**: the cabin is mirrored, as with a Forza car.
- The pack's scripts are never run, and its files are only read.
- **It can't be read?** Some makers lock their cars for FiveM (asset escrow), and those can't be converted. Packs for GTA V's story mode (a `dlc.rpf`) and for GTA V Enhanced aren't read either: look for the car's FiveM version for the older game.
- **The engine's sound**: keep a sound pack's `.awc` beside the car, or give the card **Engine sound** a folder with them. This has only been tried with recordings made for the test.
- The cars belong to their makers: ask before you share a converted one.
- Tested in the game with one car: its body, rims, tyres, cabin colours, an extra and a kit's bumper.

## Cars from Need for Speed Unbound

This takes the packs of exported models that people share, where every part of a car is an `.fbx` file of its own (`car_bmw_m3e46_2003_hood_seta_mesh.fbx`). Choose the pack's `.zip` in the Import step: it isn't unpacked, so a very large one is no problem. Search for a car, pick it, and go on with **Configure**. If the pack is unpacked already, choose any `.fbx` of the car.

- You get the car as it is sold, without the tuning shop's parts, with its interior. Hood, trunk and the front doors open; the rear doors only on some cars.
- It comes without pictures: paint, glass, lamps, chrome and plastic get the finishes of the game car you choose. Badges and number plates are left out.
- Parts that move in Need for Speed, such as pop-up headlights and some rear wings, are left out, because the files don't say where they belong. A car with pop-up headlights has holes there.
- The tyres aren't in the files. Their size is worked out from the wheel arches; if a car stands too high or too low, choose **To the wheels, same proportions**.
- The game's own files can't be read, only such exported models. Other `.fbx` models have to be saved as `.glb` first.
- The cars belong to the game's makers: use them for yourself and don't share the converted mods.
- This converter has not been tested in the game yet.

To change a car of the game instead, see [Cars in Blender](07-editing-cars.md).

## Its rims, seats and steering wheel

- **Bring its own rims** (under **How it fits**) puts the model's own rims on the car. They take the place of a rim in the game that no car wears, and you can change them on the Part Editor's **Wheels** tab.
- **Bring its own tyres**, below it, puts the model's own tyres on too. Every tyre of the game is on some vehicle, so the few cars with the one it replaces get yours as well.
- The driver sits where the model has its cabin: they move forwards or back with the steering wheel, which turns in their hands. The front seats go to where the driver sits.
- This works when the model says what these parts are, as Forza's and FiveM's cars do. In a model of your own, give them objects named `steeringwheel` and `seat`.

## Preparing the model

Export the car as a **`.glb`**, exterior and interior together, **broken down into parts**: the body, each door, the hood, the trunk, the glass, the lights and the wheels each an object of their own. Don't join it into one mesh, and don't use `.obj` for it.

A car joined into one mesh (what an `.obj` export usually is) still converts, but:

- **its doors, hood and trunk are cut out of it**, along the gaps between its panels, where the game car has its own. That works best on a car about the size of the donor. Look at them in the Part Editor: the report says which were cut;
- **its paint can come out patchy**, with dirt-like blotches, because body, glass and trim can't be told apart.

The same car exported as a `.glb` in parts comes out right. The Car Converter warns you when a model is an `.obj`, is one single part, or has no door, hood or trunk.

Collections in Blender make no difference, but names do:

- **Names say what a thing is.** The app looks for words in the names of materials and objects: `paint` or `body`, `glass` or `window`, `wheel`, `tyre` or `rim`, `headlight`, `taillight`, `interior`, `chrome`, `rubber` and so on. What a material's name says counts most.
- **What should open** has to be an object of its own: each door with `door` in its name, the hood with `hood` or `bonnet`, the trunk with `trunk`, `tailgate` or `bootlid`. What isn't, is cut out of the body as well as it can be.
- **Leave the wheels in.** They are used to find the car's size and place, and are then exchanged for the donor's. They are found by their names, by their shape when the names don't fit, and by the wheel arches when there are none.
- **Only one level of detail.** Delete the simpler copies that game models often bring along (`LOD1`, `LOD2`).
- **FBX** has to be saved as `.glb` first, with Blender for example. Only the parts of Need for Speed cars are read as they are.

## What it does

The model is turned to face forward, scaled and set on the donor's wheels. Paint, glass and the rest go to the donor's matching materials. It is made lighter for each level of detail, for close up and far away. From far off the car is one closed shell.

When it is done, the report says where one can see through the car. Look there in the Part Editor: a part may be missing or left out.

## A new car instead of a replacement

**Add it as a new car instead** makes the converted car a car of its own, which you spawn by its own name. It is built on the game car you choose, keeps its damage, and starts with a copy of its handling and its sounds. The game car stays as it is. See [Adding cars without replacing a stock model](18-add-on-vehicles.md).

## What stays the donor's

- the rims and tyres, when **Bring its own rims** and **Bring its own tyres** are off
- handling, sound (except an engine from Forza or GTA V) and the look of the gauges
- the license plate, until you choose another on the Part Editor's [License plates](06-parts.md#license-plates) tab
- what you bump into

The donor's own spoilers, skirts, splitters and other add-ons are emptied, because they would stick out of the new body. Fitting one in a tuning shop therefore shows nothing, unless a Forza car's [upgrade](#its-upgrades) took its place. You can put parts of your own into them on the Part Editor's [Upgrades](06-parts.md#upgrades) tab.

A converted car comes out with **Clean paint** on (beside the mod's name in the Part Editor): the game car's rust, dirt and mud stay off the new body, and the game can't paint one door or the hood in another colour, as it sometimes spawns the '97 Penumbra FF and the Tailgater S. Turn it off to keep the donor's wear and spawn looks.

**A low roof**: when the heads of the people inside would go through it, their seats are lowered, by 10 cm at most. The report says by how much.

Known problems:
- On the '85 Futo the converted car's door skins and trunk lid are not drawn in the game, though the Part Editor shows them. Choose another donor for now.

## Its textures

**Keep its textures**, in the **Materials** step, brings the model's pictures along: rust, seats, dashboards, stickers. It is there when the model has any (the base colour textures of a `.glb`, or the `.ytd` files beside a car for FiveM), and it is on until you turn it off.

- They are printed over the finishes you see in the list, all on one picture of 2048 x 2048. The more pictures a model has, the smaller each gets.
- **Paint** keeps its own colour where a picture only shades it. Where the picture has colours, it is printed. For plain paint in one colour, turn **Keep its textures** off.
- A material whose name has "livery" in it gets the finish **Livery**, and its picture goes on the same way.
- Glass, lamps and wheels stay the game car's kind, and a picture that repeats many times over a part is left out.
- From far away the car shows its plain finishes.
- A livery you make in the [Livery Editor](09-livery.md) takes the place of these pictures.
- Pictures that belong to GTA V itself aren't in a car's files. Those parts stay plain.

## Its UVs

A converted car opens in the [UV Editor](09-uv-editor.md) with **Open converted car**. Its plain parts have all their points in one spot on the texture, so a picture on them shows one colour: select the islands and press **Flatten** first.
