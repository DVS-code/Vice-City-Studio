"""Helper for Vice City Studio plugins written in Python.

    import vcs

    name = vcs.inputs["name"]          # what was filled in
    vcs.progress(0.5, "Half way")      # the bar; print() goes to the log
    vcs.fail("That isn't a car")       # ends the plugin with a message
    vcs.done("Made 3 files")           # what it did

How plugins work: docs/17-making-plugins.md. Nothing in here is needed, it only saves work:
a plugin reads one JSON document from standard input and writes lines to standard output.
"""
import json
import os
import subprocess
import sys

#: The whole task: "api", "app", "action", "inputs", "paths".
task = json.loads(sys.stdin.read() or "{}")
#: The id of the action that was started.
action = task.get("action", "")
#: What was filled in, by the ids of the inputs. An empty field is None.
inputs = task.get("inputs", {})
#: Folders and files: game, gameExe, plugin, out, work, data, vicerpf.
paths = task.get("paths", {})


def _say(**message):
    print(json.dumps(message), flush=True)


def progress(value=None, text=""):
    """Moves the bar: value from 0 to 1, or None while it can't be known."""
    _say(type="progress", value=value, text=text)


def fail(text):
    """Ends the plugin and shows why."""
    _say(type="error", text=str(text))
    sys.exit(1)


def done(text="", model=None):
    """Says what was done. model: a 3D model it made, to view or to use in the Car Converter."""
    _say(type="done", text=text, model=model)


def out(path):
    """The place for a file it makes, with the folders made. For a mod: the file's path in the game."""
    full = os.path.join(paths["out"], *path.replace("\\", "/").split("/"))
    os.makedirs(os.path.dirname(full), exist_ok=True)
    return full


def vicerpf(*args):
    """Runs vicerpf, the app's tool for the game's archives, and returns what it printed."""
    if not paths.get("game"):
        fail("Set up the game first (Game Setup).")
    run = subprocess.run([paths["vicerpf"], "--exe", paths["gameExe"], *args], cwd=paths["game"], stdin=subprocess.DEVNULL,
                         capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if run.returncode:
        fail((run.stderr or run.stdout).strip() or "vicerpf failed")
    return run.stdout


def _place(folder, entry):
    return os.path.join(paths["work"], folder, *entry.split("/"))


def convert(entry):
    """A file of the game in a form that can be read: .json (texts), .xml (data), .glb (models), or a folder of .png (textures).
    Returns its path. A mod can hold the changed .json, .xml and .png in the same place: out(entry + ".json")."""
    said = vicerpf("convert", entry, "-o", os.path.join(paths["work"], "converted"))
    base = _place("converted", entry)
    for end in ("", ".json", ".xml", ".glb"):
        if os.path.isdir(base) if end == "" else os.path.exists(base + end):
            return base + end
    fail(said.strip() or f"{entry} can't be read")


def extract(entry):
    """A file of the game as it is. Returns its path."""
    archive, _, name = entry.rpartition("/")
    said = vicerpf("extract", archive, "-p", name, "-o", os.path.join(paths["work"], "extracted"))
    base = _place("extracted", entry)
    if not os.path.isfile(base):
        fail(said.strip() or f"{entry} can't be read")
    return base
