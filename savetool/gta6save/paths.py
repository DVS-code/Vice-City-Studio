"""Where the tool keeps things. Frozen exe: user folders. Source checkout: the project's saves/ folder."""
from __future__ import annotations

import os
import sys

FROZEN = getattr(sys, "frozen", False)
PKG = os.path.dirname(os.path.abspath(__file__))
BUNDLE = getattr(sys, "_MEIPASS", os.path.dirname(PKG))          # read-only resources
HOME = os.path.expanduser("~")

if FROZEN:
    DATA = os.path.join(HOME, "Documents", "GTA6 Save Tool")
else:
    DATA = os.path.join(os.path.dirname(os.path.dirname(PKG)), "saves")

CONFIG_DIR = os.path.join(os.environ.get("APPDATA") or os.path.join(HOME, ".config"), "GTA6SaveTool")
LIBRARY = os.path.join(DATA, "PS5 Library")        # downloads from the console (GarlicTransfer layout)
BACKUPS = os.path.join(DATA, "Backups")            # untouched copies of every download
DECRYPTED = os.path.join(DATA, "Decrypted")
EDITED = os.path.join(DATA, "2 Edited") if not FROZEN else os.path.join(DATA, "Edited")
ENCRYPTED = os.path.join(DATA, "3 Encrypted") if not FROZEN else os.path.join(DATA, "Encrypted")
PAIRINGS = os.path.join(CONFIG_DIR, "pairings")
VENDOR = os.path.join(PKG, "vendor")
UI = os.path.join(PKG, "ui.html")
ICON_ICO = os.path.join(PKG, "data", "icon.ico")
ICON_PNG = os.path.join(PKG, "data", "icon.png")


def ensure():
    for d in (DATA, CONFIG_DIR, LIBRARY, BACKUPS, DECRYPTED, EDITED, ENCRYPTED, PAIRINGS):
        os.makedirs(d, exist_ok=True)
