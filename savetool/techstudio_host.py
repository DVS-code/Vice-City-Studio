"""Runs the GTA VI Save Tool's app server for Vice City Studio's Save Editor page.

  python techstudio_host.py --port 8765 [--parent-pid N]

The save tool's own code (gta6save/, copied here by tools/sync_savetool.py) does the work; this only starts its
server without opening a browser, since the app calls it over its JSON API. Saves, backups and settings go to the same
folders the save tool's own app uses (Documents\\GTA6 Save Tool, %APPDATA%\\GTA6SaveTool), so both see the same saves.
The server stops when the app (--parent-pid) is gone.
"""
import argparse
import os
import sys
import threading

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

from gta6save import paths  # noqa: E402

# The folders of the save tool's installed app, not those of a source checkout (paths.FROZEN decides that there).
paths.DATA = os.path.join(paths.HOME, "Documents", "GTA6 Save Tool")
paths.LIBRARY = os.path.join(paths.DATA, "PS5 Library")
paths.BACKUPS = os.path.join(paths.DATA, "Backups")
paths.DECRYPTED = os.path.join(paths.DATA, "Decrypted")
paths.EDITED = os.path.join(paths.DATA, "Edited")
paths.ENCRYPTED = os.path.join(paths.DATA, "Encrypted")


def watch_parent(pid):
    import ctypes
    k32 = ctypes.windll.kernel32
    h = k32.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
    if not h:
        os._exit(0)
    k32.WaitForSingleObject(h, 0xFFFFFFFF)
    os._exit(0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8765)
    ap.add_argument("--parent-pid", type=int)
    a = ap.parse_args()
    if a.parent_pid:
        threading.Thread(target=watch_parent, args=(a.parent_pid,), daemon=True).start()
    from gta6save.gui import run
    run(None, a.port, False)


if __name__ == "__main__":
    main()
