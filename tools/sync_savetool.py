"""Copy the GTA VI Save Tool's source into Vice City Studio (savetool/), where the app's Save Editor page runs it.

The save tool stays its own project (GTA6 console save editor/gta6-save-tool); this copies it as it is, so the
Save Editor in Vice City Studio runs the same code. Nothing in the copied files is changed. Kept with it, as the save tool
keeps them: its GPL-3.0 LICENSE, the Save Garage engine (gta6save/sg/), the Progress page that runs it
(gta6save/progress.py), the script that vendors it (tools/vendor_sg.py), and Save Garage's credits and notice
(gta6save/data/SAVE-GARAGE-CREDITS.md, SAVE-GARAGE-NOTICE.txt; also copied to savetool/ itself).
Left out: build output, caches, tests, the PyInstaller files and the licence launcher (tools/launcher.py).

  python tools/sync_savetool.py [<gta6-save-tool folder>]
"""
import os
import shutil
import sys
from datetime import datetime

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT = os.path.join(os.path.dirname(ROOT), "GTA6 console save editor", "gta6-save-tool")
OUT = os.path.join(ROOT, "savetool")
OURS = {"techstudio_host.py", "SOURCE.txt"}  # Vice City Studio's own files in savetool/, never overwritten
REQUIRED = ["gta6save/sg", "gta6save/progress.py", "tools/vendor_sg.py",
            "gta6save/data/SAVE-GARAGE-CREDITS.md", "gta6save/data/SAVE-GARAGE-NOTICE.txt", "LICENSE"]


def main():
    src = sys.argv[1] if len(sys.argv) > 1 else DEFAULT
    missing = [r for r in REQUIRED if not os.path.exists(os.path.join(src, r))]
    if missing:
        sys.exit(f"{src} lacks {', '.join(missing)}: not copied")
    ignore = shutil.ignore_patterns("__pycache__", "*.pyc")
    os.makedirs(OUT, exist_ok=True)
    # copied over what is there; files the save tool no longer has stay until removed by hand
    shutil.copytree(os.path.join(src, "gta6save"), os.path.join(OUT, "gta6save"), ignore=ignore, dirs_exist_ok=True)
    os.makedirs(os.path.join(OUT, "tools"), exist_ok=True)
    shutil.copy2(os.path.join(src, "tools", "vendor_sg.py"), os.path.join(OUT, "tools", "vendor_sg.py"))
    for f in ("LICENSE", "README.md", "README-FIRST.txt"):
        if os.path.exists(os.path.join(src, f)):
            shutil.copy2(os.path.join(src, f), os.path.join(OUT, f))
    for f in ("SAVE-GARAGE-CREDITS.md", "SAVE-GARAGE-NOTICE.txt", "VEHICLE-BUILDS-NOTICE.txt"):
        p = os.path.join(src, "gta6save", "data", f)
        if os.path.exists(p):
            shutil.copy2(p, os.path.join(OUT, f))
    with open(os.path.join(OUT, "SOURCE.txt"), "w", encoding="utf-8") as f:
        f.write(f"The GTA VI Save Tool's own source, copied on {datetime.now():%Y-%m-%d %H:%M} by tools/sync_savetool.py.\n"
                "Edit the save tool in its own project and copy it again; don't edit this copy.\n\n"
                "README.md and README-FIRST.txt describe the save tool's own app. Its licence key, launcher and build steps don't\n"
                "apply here: in Vice City Studio the Save Editor needs no key.\n")
    bad = [r for r in REQUIRED if not os.path.exists(os.path.join(OUT, r))]
    if bad:
        sys.exit(f"copy lacks {', '.join(bad)}")
    n = sum(len(fs) for _, _, fs in os.walk(OUT))
    print(f"{n} files in {OUT}")


if __name__ == "__main__":
    main()
