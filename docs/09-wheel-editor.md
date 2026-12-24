# Wheel Editor

Gives any vehicle other rims and tyres, rim colours, sizes, camber and stance. It is the **Wheels** tab of the
[Part Editor](06-parts.md): with a vehicle open there, it shows that vehicle's wheels; with none, it lists the vehicles
to pick from.

1. Open a vehicle, or a car you converted, in the Part Editor and choose **Wheels** at the top, or pick a vehicle from the
   list. The picture shows the car as you have it in the Part Editor, with its new wheels on.
2. Pick a rim or a tyre below the picture. The list at the right of it narrows the rims down to a style.
3. Set the colours and sizes on the right. **Front** and **Rear** change one axle alone.
4. **Save**, then **Install in game**.

The other vehicle tools show the car with the wheels you gave it. A car you [converted](07-cars.md) keeps its wheels in its
own mod.

## Settings

- **Colour**: the paint of the rim, and its finish, such as gloss, matte or chrome. Rims made of several pieces use the second and third colour too. The model shows which piece takes which.
- **Wheel size**: makes the whole wheel taller or smaller.
- **Rim**: how much of the wheel is rim. More rim leaves a thinner tyre.
- **Width**: makes the wheels wider or narrower.
- **Further out**: moves the wheels out from the body, or in.
- **Camber**: tilts the wheels. Below 0 they lean in at the top.
- **Rim position**: moves the rim in or out inside the tyre.

The arrow beside a setting puts the game's own value back. **Reset** does that for the whole vehicle.

## Ride height

**Ride height** raises or lowers the car by up to 30 cm, in steps of 1 cm. **Front** and **Rear** change one end alone. The
picture shows the car at its new height.

- It uses the suspension steps of the game's own tuning shops. A car they offer none for has no such setting.
- Lower steps also make the springs stiffer, as in the game.
- A car that sits very low can have its wheels go into the arches. The picture shows how close they are when it stands still.
- How a raised or lowered car drives has not been tested in the game yet.

## Your own rims and tyres

**Import a rim** (on **Tyres**: **Import a tyre**) puts a wheel of your own on the vehicle.

- **From a file** takes a `.glb` file with one wheel, or a Forza rim's or car's `.zip`.
- **From Forza Horizon 6** lists Forza's aftermarket rims, then its cars: pick a rim, or a car for its own wheel.
  The Studio finds the game where Steam or the Xbox app put it; otherwise pick its folder in the list. Forza's rims
  keep their pieces (spokes, lip, centre cap, nuts). Forza's tyres can't be taken.
- **Colour**, **Second colour** and **Third colour** go by the rim's materials: the largest one takes the first, the next the second, the rest the third.
- In a file with rim and tyre together, the parts named tyre, tire, rubber or tread are the tyre; without such names, the
  outer ring is. Brakes, calipers and discs are left out.
- The model is turned so that its face points out and fitted to the game's wheel size.
- Your wheel takes the place of one of the game's rims or tyres, which goes into the mod. The Studio picks one that no
  vehicle has, or as few as it can. When other vehicles have it too, it asks first and names them: they get your wheel as well.
- Your wheels come first in the list, as **Yours**. Right-click one for **Turn it round** (when the face came out
  on the inside) or **Take it out of the mod**.

## What to know

- Most vehicles come in several versions in the game, with different paint and parts. Your wheels go on all of them.
- You can choose what the game has: its rims, its paints and finishes and its steps of size. A number goes to the nearest step.
- Bikes take the rims of bikes, quads those of quads.
- Very large wheels can stick through the body.
- A wheel of your own changes one of the game's models. Two mods that put something into the same model can't be used together.
- Every tyre of the game is on some vehicle, so an imported tyre always goes on others too.
- Two mods can each change the wheels of cars. When both change the same car, the one installed last wins. A wheel mod saved before version 0.6.1 can't share: open it here and save it again.
