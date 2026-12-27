# Making plugins

A plugin is a folder with a `plugin.json`, which describes it, and a program, which does the work. The app draws the form, starts the program, shows its progress and puts what it made into a mod.

The program can be written in anything:

- **Python**: the app brings Python 3.11, so users need nothing else.
- **.NET**: a program built as a `.dll`, with your libraries beside it. The app brings .NET 8.
- **Anything else** (C++, Rust, Go): an `.exe`.

## Starting

Press **New plugin** on the **Plugins** page. This makes a working example in Python under the name you choose, in `Documents\Vice City Studio\Plugins`. Change it and press **Refresh** after changing `plugin.json`. The program itself is read anew at each run.

## plugin.json

```
{
  "api": 1,
  "id": "my-plugin",
  "name": "My plugin",
  "version": "1.0.0",
  "author": "You",
  "description": "What it does, in a sentence.",
  "run": ["python", "main.py"],
  "actions": [
    {
      "id": "convert",
      "name": "Convert a model",
      "description": "Makes a .glb of a model of the game.",
      "button": "Convert",
      "output": "files",
      "inputs": [
        { "id": "model", "label": "Model", "type": "entry",
          "extensions": ["zft", "zdr"], "required": true },
        { "id": "size", "label": "Size", "type": "number",
          "default": 1, "min": 0.1, "max": 10 }
      ]
    }
  ]
}
```

- `api` is always 1 for now.
- `id` has small letters, digits and dashes. Installing a plugin with the same id updates it.
- `run` is what to start: `["python", "main.py"]`, `["dotnet", "MyPlugin.dll"]` or `["MyPlugin.exe"]`. What follows is handed to the program as arguments. The file has to be in the plugin's folder.
- `actions` are the things it can do. With more than one, the page lets the user choose.

`output` says what becomes of the files an action makes:

- `mod`: they are changes to the game and go into the open mod.
- `files`: they stay in a folder, which the user can open.
- `none`: it makes none.

## Inputs

Each input has an `id`, a `label` and a `type`. It can have `required`, `default` and `placeholder`.

- `text`
- `number`, with `min` and `max`
- `check`: on or off
- `choice`, with `options`, a list of texts
- `file` and `folder` on the PC. `extensions` limits the files.
- `entry`: a file of the game, as a path such as `levels.rpf/levels/americas/vehicles/vehicles_cars_sport.rpf/elegy_hi.zft`. With `extensions`, the action also shows up in the Archive Browser for files of these types.
- `vehicle`: a vehicle of the game, by its name, such as `elegy`

## What the program gets

One JSON document on standard input:

```
{
  "api": 1,
  "app": "0.2.0",
  "action": "convert",
  "inputs": { "model": "levels.rpf/.../elegy_hi.zft", "size": 1 },
  "paths": {
    "game": "C:\\Games\\GTA6",
    "gameExe": "C:\\Games\\GTA6\\game_scarlett_master.exe",
    "plugin": "...",
    "out": "...",
    "work": "...",
    "data": "...",
    "vicerpf": "...\\vicerpf.exe"
  }
}
```

- An input left empty is `null`. `game` and `gameExe` are `null` while no game is set up.
- `out` is where to write what you make. It is empty at the start of each run.
- `work` is for temporary files, `data` for what you want to keep, such as settings.
- `vicerpf` is the tool the app reads archives with. Run it with `--help` to see what it can do, and give it `--exe` with the path in `gameExe`.
- The program starts in its own folder.

## What the program says

Lines on standard output. A line with a JSON object that has one of these types is a message:

```
{"type": "progress", "value": 0.5, "text": "Half way"}
{"type": "log", "text": "A line for the log"}
{"type": "error", "text": "That isn't a car"}
{"type": "done", "text": "Made 3 files", "model": "C:\\...\\car.glb"}
```

- `value` goes from 0 to 1. Use `null` when you can't know it.
- `error` says the action failed. So does an exit code other than 0; then the last line on standard error is shown.
- `done` says what was done. `model` is a `.glb` to view or to use in the Car Converter. It can be left out.
- Any other line goes to the log, so `print` just works.

Write lines as UTF-8 and flush them, or they all arrive at the end.

## Making a mod

With `output` set to `mod`, write each file to `out` at its path in the game:

```
out\data.rpf\data\ui\loose\main_colortable.zmt.xml
```

The app checks the files with vicerpf and adds them to the open mod. Files can have the form vicerpf converts to and back: `.xml` for data, `.json` for texts, `.png` for textures. Anything else has to be as the game has it.

Don't write into the game's folder. Users rely on their game staying as it is.

## Python

`import vcs` gives you a helper that does the reading and writing:

```
import vcs

model = vcs.inputs["model"]
vcs.progress(None, "Reading the model")
glb = vcs.convert(model)             # .glb, .json, .xml or a folder of .png
raw = vcs.extract(model)             # the file as it is
target = vcs.out("notes.txt")        # a place in out, folders made
with open(target, "w", encoding="utf-8") as f:
    f.write(glb)
if not vcs.inputs["size"]:
    vcs.fail("Choose a size")        # ends it with a message
vcs.done("Done", model=glb)
```

Other packages have to come with the plugin: put them in a folder `lib` inside it, with `pip install --target lib name` from Python 3.11 on 64-bit Windows.

## Using a library you already have

**A .NET library**: make a small console program that uses it and build it as usual. Copy everything from the output folder into the plugin and set `run` to `["dotnet", "MyPlugin.dll"]`. The libraries are found beside it, those from NuGet too. It has to be a project with `<OutputType>Exe</OutputType>` for .NET 8 or older; .NET Framework programs run as an `.exe`.

```
using System.Text.Json;
using System.Text.Json.Nodes;

var task = JsonNode.Parse(Console.In.ReadToEnd())!;
var entry = (string)task["inputs"]!["model"]!;
var outFolder = (string)task["paths"]!["out"]!;

void Say(object message) => Console.WriteLine(JsonSerializer.Serialize(message));

Say(new { type = "progress", value = 0.5, text = "Reading" });
File.WriteAllText(Path.Combine(outFolder, "result.txt"), entry);
Say(new { type = "done", text = "Done" });
```

**A C++ or Rust library**: either build a small `.exe` around it, or ship the `.dll` and call it from Python with `ctypes`.

**Your own program**: a tool that works on the command line only needs a few lines of Python that read the form and start it.

## Passing it on

Zip the folder, with `plugin.json` at the top or in one folder, and share the `.zip`. To have it in the app's library, upload it on [vicecitymodz.com](https://vicecitymodz.com/upload) with the category **Plugins**. The site takes plugins in Python only, and each version shows up once the site's admin has approved it. An `id` belongs to whoever shared it first. Raise `version` when you change something. A newer one takes the place of the old one when it is installed; what is in `data` stays.

The rules here are `api` 1. They may get additions, but what works with them will go on working.
