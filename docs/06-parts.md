# Part Editor

Moves, turns, resizes, hides and replaces the parts of a vehicle. Its **Wheels** tab is the
[Wheel Editor](09-wheel-editor.md): rims, tyres, rim colours, sizes and stance of the vehicle open here. They are saved
in a mod of their own, with the Mod name at the bottom right of that tab. Its other tabs are [Upgrades](#upgrades),
[Lights and places](#lights), [License plates](#license-plates) and [Animations](#animations).

## Choosing and moving

- Click a part to select it, Ctrl + click to select more.
- Choose **Move**, **Rotate** or **Scale**, then drag the handles. Hold Ctrl to go in steps.
- The boxes on the right take exact numbers.
- Drag the background to look around, Shift + drag to move sideways.

- **Copy to other side**, **Flip left and right**, **Duplicate** and **Remove** are on the right too. **Reset** puts a part back.

## Single pieces

A converted car has one part for each material in a place: everything of dark metal on the body is one part. To take off a single
thing, choose **Pieces** at the top (or press P).

- Click a thing on the car. It turns yellow. Click the same spot again to get what is behind it.
- Ctrl + click picks more, also of other parts and materials.
- **Open hood**, **Trunk** and **Doors** let you reach the engine bay, the trunk and the cabin.
- **Pick what is inside it too** adds the small things within it, such as its bolts and brackets.
- **Smaller pieces** splits things that hang together, at their sharp edges.
- **Single faces** lets you pick one triangle at a time, for a strip within a lens.
- **Remove** (or Delete) takes off only what is yellow.
- **Make it a part of its own** keeps it as a new part, so you can move it, scale it, replace it or give it another finish.

Undo brings pieces back. This works on cars you converted before too: open them with **Open saved**. The game's own parts are one piece.

## New parts

- **Replace** puts another part in the place of the selected one; **Add part** puts a new one on the vehicle.
- A part can come from any other vehicle of the game, or from a 3D model of yours (`.glb`, `.gltf`, `.obj`, `.zip`).
- **Finish** is what it is made of: metal, body paint, glass, rubber and so on. **Working gauges** is for the dials of a converted car: the game draws its own dials and needles on them.

## Upgrades

The **Upgrades** tab has the parts the game's tuning shops can fit to this car: bumpers, hoods, spoilers, skirts, exhausts and more, by kind.

1. Pick one on the left. It goes on the car in the view, and the parts it stands in for aren't drawn. **On the car** takes it off again. Upgrades of different kinds can be on together. What you fit stays on the car in the other tabs, and shows in the Livery Editor, Car Tuning Shop and Vehicle Browser too. This is only for looking: in the game you fit them in a tuning shop.
2. **Replace** puts your own model in its place: a file, a part of another vehicle, or another upgrade of this car. A model made for this car stays where it is; any other goes where the old part was. Then move, turn and size it like a part.
3. **Save mod** and **Install in game**. The shop's other upgrades stay as they are.

- **Use the game's** brings the game's own part back.
- **Remove** empties the upgrade: the shop still lists it, but nothing is fitted.
- **Hides** lists the parts of the car that aren't drawn while it is fitted. **Automatic** picks them; tick others to change that.
- Upgrades can only take the place of those the car has. None can be added, so a car without spoilers gets none.
- The game's names and prices stay.

A car [converted from Forza](07-cars.md#its-upgrades) brings its own upgrades. They are in this list, with two more things to do:

- **Make it the car's own** puts an upgrade on the car for good. The part it replaces becomes the upgrade. Every one of this car in
  the game then has it: the game's own versions no longer come with a shop part in its place.
- **More of this car's upgrades**, at the end of the list, has those that found no free place. **Put into a tuning option** gives one a place. The extras of a car from GTA V are here as well. Body kits are here too: an upgrade of the game is one part, so put a kit on the car itself with **Make it the car's own**.

If a converted car has no hood or bumper of its own because a mod turned it into an upgrade, the app says so when you convert, open or save it, and one click puts that upgrade on the car. It tells you in the same way when tail lights, brake lights or indicators are switched off.

Fitting them in a tuning shop of the game has not been tested yet.

## Lights

The **Lights and places** tab has every lamp of the vehicle: headlights, high beams, tail and brake lights, indicators, side markers, neon, the cabin and the rest. Each is a bulb at the place its light shines from. **All beams** shows where they all point.

- Pick a lamp in the list or in the view, and move or turn it like a part. **Both sides** changes the one across from it too.
- **Colour**, **Brightness**, **Reach** and **Beam width** change how it shines. The arrow beside each puts the game's value back.
- The switch turns a lamp off, for a lamp your car hasn't got.
- Many lamps share one light in the game. The panel says which others change with the one you picked.
- The glass in front of a light is a part on the **Parts** tab. Its **Finish** has lamp glass in clear, amber and red: choose it for a lamp that looks like plain plastic.
- **Exhausts** are where the fumes, the flames and the exhaust's sound come from, and **Engine sound** is where the engine is heard. When you put an engine at the other end of the car, move both.
- Only lamps the game car has can be used; none can be added. A game car without side markers gives none to the car built on it.

When you convert a car, the game car's lamps go to where the new car has them, with its own colours and beams if the model has lights (Forza's cars do). Lamps the new car hasn't got are turned off.

The same tab has the car's other places. Move them like a lamp:

- **Exhaust**: where the fumes and the backfire come out.
- **License plate**, at the back and at the front: where each one sits, and how it is turned.

A car converted from Forza gets its own places for both. Tail lights, brake lights, indicators, headlights and these places were seen working in the game on converted cars. Other lamps, such as neon and fog lights, haven't been looked at.

- Click the glass of a lamp to pick the lamp behind it.

### Make a part light up

Any part you added, or a car converted with the Car Converter, can light up with one of the car's lamps: a light bar, a strip, a badge or a whole panel.

1. On the **Parts** tab, pick the part. For only some of it, choose **Pieces**, pick what should shine and press **Make it a part of its own**.
2. Under **Lights up with**, choose the lamp it goes on and off with.
3. Choose its light's colour and brightness. **See it at night** shows it with that lamp on.

For lamp glass the panel has two other things:

- **Lights up with** sends the glass to another lamp than the one it is on. Orange glass on a headlight or tail light goes to the indicator beside it by itself, and clear glass on a tail light to the reversing light, if the car has those lamps on both sides and the tail light has other glass too.
- **The whole lens shines** lights all of a tail light, brake light, indicator or reversing light, not only where its bulbs are.

Good to know:

- A light belongs to its lamp and moves with what the lamp is on. For a strip on the trunk lid, choose a lamp that is on the lid.
- A lamp that is switched off keeps its parts dark.
- Two lamps that share one lens share its room. If one of them fills the lens, the other gets smaller.
- **Undo all changes**, in the **…** menu of the Lights and places tab, takes these lights off too.
- This is new and hasn't been looked at in the game yet.

### Generate lights

**Generate lights** above the view shows the car at night with its lamps on. Each lamp shines the game's own beam pattern on the road, in its colour, brightness, reach and width. Change or move a lamp and the light follows. **Back to editing** ends it.

The buttons below switch on what the driver would: **High beams**, **Fog lights**, **Brakes**, **Indicators** and **Reversing**. Only those the car has are shown. **Only the selected** leaves every other lamp off, to tell which lamp lights what.

How near it is to the game: the headlights' beams of two cars were compared with the game. Their shape and colour match well. The brightness can be off by nearly two times, as it also depends on how the car stands, the street lamps nearby and how the game's camera adjusts to the dark. The other lamps are drawn by the same rules but haven't been compared. The game also lights up walls, people and other cars, which the view doesn't have, and it makes the indicators blink.

## License plates

The **License plates** tab chooses what is on the car's plates.

1. Pick one of the game's plates on the left. The first row keeps what the game gives the car.
2. **Text** takes up to 8 letters, numbers and spaces. Leave it empty for a text of the game's.
3. **Own picture…** puts a picture of yours on the plate. One twice as wide as it is high fits best. **Stretch it over the whole plate** is for pictures of another shape.
4. **Long, as in Europe (52 × 11 cm)** makes the plate long and flat. The game's frame goes, and a picture of your own fits best at 52 to 11. This hasn't been tested in the game yet.
5. **Plate at the front** adds or leaves out the one at the front.
6. **No letters on it**, with a picture of your own, leaves out the game's text. **No frame around it** takes the holder off.

- **Move it…** opens the Lights and places tab, where you move the plates.
- The plate shows on the car in the other vehicle tools too.
- The pictures of the plates in the app are drawn after the game's. In the game they look a little different.
- Every car of this model in the game gets the plate, those in traffic too. A car [added as a new one](18-add-on-vehicles.md) has it for itself.

## Animations

The **Animations** tab opens the car's doors, hood and trunk in the view, to see the parts that move with them.

- Each door, the hood and the trunk the car has gets a switch. A switch swings it open or shut.
- **Open all** and **Shut all** do them all at once.
- What you put on a door or the hood moves with it, so you can see if it fits when open.
- Leaving the tab shuts them again. Nothing of this goes into the mod: the game opens them by itself.

## Saving

Give the mod a name, press **Save mod**, then **Install in game**. **Open saved** at the top brings a saved mod or a converted car back later, the newest first. All levels of detail are changed, so the part is also there from far away.

When one part can't be built, the app says which and asks whether to **Save without it**. The rest of the car is saved, and the part stays in the project.

**Paint colour** paints every one of this car in the game in the colour you choose, in place of the game's own mix of colours. The colour
is seen from any distance, so it is a good base under a [livery](09-livery.md).

**Shine**, beside it, is what the paint flashes where the light catches it. It takes the game's own shine that is nearest to the colour you
pick. A near-black paint with a violet shine (`1A0A34` with `8639BD`) gives a midnight purple. The view doesn't show the shine, the game does.

**Finish**, beside that, is what kind of paint it is, from matte to chrome. The view doesn't show it either.

**Clean paint** keeps the game car's rust, dirt and mud off the parts you put on, and stops the game painting one door or
the hood in another colour. It is on for a converted car.

Saving builds the car new. Changes made to it since in the [UV Editor](09-uv-editor.md) are taken out, so change UVs last.

To reshape a part, or the whole car, see [Cars in Blender](07-editing-cars.md).

## What to know

- The textures of an imported model aren't carried over. It takes the material you choose.
- What you bump into keeps its old shape. Keep big changes near the car's outline.
- A vehicle has room for a certain amount of detail. A heavy model is made lighter to fit.
- Some cars get their wheels and bumpers from a tuning kit when the game spawns them. A bare test spawn shows them without.
