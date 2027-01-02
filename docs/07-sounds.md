# Sound Editor (beta)

**Beta: expect bugs.** The Sound Editor is new and hasn't been tested in the game yet. Please report what works and what doesn't.

Changes what a vehicle sounds like: engine, exhaust, gears, horn, doors and more.

1. Pick a vehicle on the left.
2. Play its sounds in the middle.
3. Change one, or the whole vehicle.
4. **Save**, then **Install in game**.

## Changing sounds

- **Sound like another…** takes every sound of another vehicle.
- **Take from another…** does that for one sound, such as the engine alone.
- **Replace with a file…** puts in a recording of your own, of any of [these kinds](#sound-files).
- **Loudness** makes a recording louder or quieter than the game has it.
- **Reset** and **Its own again** bring the game's sounds back.

## Sound files

- **With one sound**: `.wav`, `.wave`, `.mp3`, `.mp2`, `.ogg`, `.opus`, `.flac`, `.m4a`, `.aac`, `.aiff` and `.aifc`. Windows helps with `.wma`, `.webm`, `.mka`, `.ac3`, `.amr`, `.3gp` and the sound of an `.mp4`; if it can't play one, save it as `.wav`.
- **Sound banks**, with many sounds: `.bank` and `.fsb` of FMOD, and `.awc` of GTA V (FiveM) and GTA VI. One with a single sound goes in as it is. For one with more, add it to a chat with [Neon](19-neon.md#sounds), which makes a `.wav` of each.
- Most FMOD banks can only be read with Forza Horizon 6 on your PC. A `.bank` without sounds has them in the file beside it that ends in `.assets.bank` or `.streams.bank`.
- Locked banks, and those of Wwise (`.bnk`, `.wem`), can't be read.

## Your own engine

The game doesn't play an engine recording from start to end. It cuts it into single turns of the engine and puts them together for the speed the engine has at the moment. So it needs to know the speed at every place of your file.

- Best is one recording in which the engine **speeds up** evenly from idle to its limit, 5 to 20 seconds long, without wind, music or gear changes. Type the speeds at its start and end in **From** and **To**.
- If you only have an engine that **stays at one speed**, type that speed. It is then played faster or slower for the others, which sounds less real.
- **Start** and **End** cut off what doesn't belong.

**Speeding up of your own**: under **Engine**, replace every **Engine, speeding up** and **Exhaust, speeding up** with the same file, and type its speeds in **From** and **To**. The **slowing down** ones are heard off the throttle and take a file that slows down.

**An idle of your own**: under **Engine**, replace **Engine, idling** and every **Exhaust, idling**. Say that the file stays at one speed, and at which, such as 900.

An engine is several recordings: pulling and coasting, at the engine and at the exhaust. Replace all of them, or the old engine is still heard through the new one.

## An engine from Forza Horizon 6

The [Car Converter](07-cars.md#the-engines-sound) can bring an engine along with a Forza car. Its recordings show up here
when that car's mod is open.

## Hearing a car while it drives

The [Car Tuning Shop](09-tuning.md#the-sound) plays a car on the rollers with the mod you have open, once the mod is saved. **Change its recordings…** there brings you back here.

## Turbo and blow-off valve

These aren't in the Sound Editor. They are in the [Car Tuning Shop](09-tuning.md#turbo), which has the game's turbo whistles and Forza Horizon 6's, and takes files of your own for the whistle and the flutter.

## What to know

- Saving compares each new sound with what went into the mod. If one came out as something else, it stops and names it, and the mod isn't changed.
- Some vehicles share their recordings. A new file is then heard on all of them; the page says which. **Take from another…** only changes the vehicle you picked.
