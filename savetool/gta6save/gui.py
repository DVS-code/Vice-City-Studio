"""Local app server: python -m gta6save gui. Binds 127.0.0.1 only; the UI is ui.html."""
from __future__ import annotations

import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import traceback
import webbrowser
import zipfile
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

from . import paths
from . import batch as batchmod, jsav, pcport, progress, summary as summarymod, outfits, transfer, vehicles, weapons
from .features import Features, STRUCT_LABELS
from .garlic import Garlic, read_account_id
from .namedb import NameDB
from .ps5link import Job, PS5Link, discover
from .session import Session
from .unlocks import Unlocks
from .xboxlive import XboxLive, XboxError
from . import xbox as xbfmt

DEFAULT_SRC = os.path.join(paths.DECRYPTED, "decrypted.zip")
STATE = {"s": None, "f": None, "out": paths.EDITED, "src": None, "consoles": [], "console": None,
         "platform": "ps5", "xgame": None,
         "last_ping": time.time(), "pinged": False, "entry": None}
LOCK = threading.Lock()
IDLE_QUIT = 240
GARLIC = Garlic()
LINK = None


def link():
    global LINK
    if LINK is None:
        LINK = PS5Link(GARLIC)
    return LINK


_XBOX = None
XLIB = os.path.join(paths.DATA, "Xbox Library")


def xboxlive():
    global _XBOX
    if _XBOX is None:
        _XBOX = XboxLive()
    return _XBOX


def _open(path, src=None, slot=None, overlay=None):
    s = Session(path, slot, overlay)
    STATE["s"] = s
    STATE["f"] = Features(s, NameDB(list(s.cur.values())))
    STATE["src"] = src
    STATE["donor"] = None
    return s


def _renew_features():
    """After the whole game data changed (replaced from a donor, or put back), the section index is a new one."""
    s = STATE["s"]
    STATE["f"] = Features(s, NameDB(list(s.cur.values())))


# ------------------------------------------------------------------ library helpers
def _manifest(console):
    p = os.path.join(link().library(console), "Transfer-Metadata", "manifest.json")
    try:
        with open(p, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def library_saves(console):
    """Downloaded GTA VI entries in the library: [{entryId, title, user, files:[{file, path, size, kind}]}]."""
    root = link().library(console)
    out = []
    for eid, entry in _manifest(console).items():
        files = []
        title = user = ""
        for it in entry.get("files") or []:
            parts = it.get("path", "").strip("/").split("/")
            if len(parts) >= 5:
                user, title = parts[2], parts[4]
            local = os.path.join(root, "Saves", user, title, it["file"])
            if not os.path.isfile(local):
                continue
            name = it["file"]
            kind = ("autosave" if name == "sdimg_sce_sdmemory" else
                    "manual" if name.startswith("sdimg_SAVEDATASARC") else "other")
            files.append({"file": name, "path": local, "size": os.path.getsize(local), "kind": kind,
                          "edited": os.path.exists(local + ".edited")})
        if title in ("PPSA01547", "PPSA38500", "PPSA29660") and files:
            out.append({"entryId": int(eid), "title": title, "user": user, "files": files})
    return out


def _backup(console, src_path):
    d = os.path.join(paths.BACKUPS, datetime.now().strftime("%Y-%m-%d %H%M%S"))
    os.makedirs(d, exist_ok=True)
    shutil.copy2(src_path, d)
    return d


# ------------------------------------------------------------------ long tasks (decrypt / encrypt) as jobs
def task(kind, fn):
    L = link()
    L._busy()
    job = L.job = Job(kind)
    return L._thread(job, lambda: fn(job))


def _unlock_library_file(console, file_path, job):
    """Back up a library file and have GarlicSaves decrypt it. -> path of the decrypted ZIP."""
    fname = os.path.basename(file_path)
    with open(file_path, "rb") as f:
        image = f.read()
    if not os.path.exists(file_path + ".original"):
        shutil.copy2(file_path, file_path + ".original")          # pristine copy next to the library file
    _backup(console, file_path)
    z = GARLIC.decrypt(image, fname, on_status=lambda m: job.emit("log", message=str(m)))
    out = os.path.join(paths.DECRYPTED, "%s-%s.zip" % (fname, datetime.now().strftime("%Y%m%d-%H%M%S")))
    with open(out, "wb") as f:
        f.write(z)
    return out


def _lock_for_ps5(s, src, job):
    """Rebuild an open save and have GarlicSaves lock it for the account in its own param.sfo.
    -> (locked image, rebuilt ZIP path). Nothing in the library changes here."""
    with LOCK:
        r = s.export(paths.EDITED)
    with open(r["zip"], "rb") as f:
        zbytes = f.read()
    sfo = next(n for n in zipfile.ZipFile(io.BytesIO(zbytes)).namelist() if n.endswith("sce_sys/param.sfo"))
    account = read_account_id(zipfile.ZipFile(io.BytesIO(zbytes)).read(sfo))
    job.emit("status", message="Locking the save for your PS5 account with GarlicSaves…")
    name, image = GARLIC.encrypt(zbytes, account, on_status=lambda m: job.emit("log", message=str(m)))
    # Newer GarlicSaves workers name the result save_<uuid> instead of sdimg_<dir>. The name doesn't matter
    # (we store it under the library name); the image must look like the one it replaces.
    with open(src["file"], "rb") as f:
        head = f.read(4)
    size = os.path.getsize(src["file"])
    if name != src["name"] and not re.fullmatch(r"save_[0-9A-Fa-f-]{8,64}", name):
        raise RuntimeError("GarlicSaves returned %s, expected %s" % (name, src["name"]))
    if image[:4] != head or len(image) != size:
        raise RuntimeError("GarlicSaves returned an image that doesn't match %s (%d bytes, expected %d)"
                           % (src["name"], len(image), size))
    return image, r["zip"]


def _store_in_library(src, image):
    enc = os.path.join(paths.ENCRYPTED, "%s-%s" % (src["name"], datetime.now().strftime("%Y%m%d-%H%M%S")))
    with open(enc, "wb") as f:
        f.write(image)
    with open(src["file"], "wb") as f:                                      # replace in the library entry
        f.write(image)
    open(src["file"] + ".edited", "w").close()
    return enc


def open_from_ps5(console, file_path):
    def go(job):
        job.emit("status", message="Unlocking the save with GarlicSaves (a volunteer PS5 does this)…")
        out = _unlock_library_file(console, file_path, job)
        with LOCK:
            _open(out, src={"file": file_path, "name": os.path.basename(file_path)})
        job.result = {"loaded": out}
        job.emit("done", message="Save unlocked and loaded.")
    return task("decrypt", go)


def save_for_ps5():
    s, src = STATE["s"], STATE["src"]
    if s is None:
        raise RuntimeError("Open a save first.")
    if not src:
        raise RuntimeError("This save wasn't opened from the PS5 library, so there's nothing to replace. "
                           "Use Export instead.")

    def go(job):
        job.emit("status", message="Rebuilding the save…")
        image, zpath = _lock_for_ps5(s, src, job)
        enc = _store_in_library(src, image)
        job.result = {"encrypted": enc, "zip": zpath}
        job.emit("done", message="Saved. It's ready to send to your PS5.")
    return task("encrypt", go)


def batch_ps5(console, entry_id, recipe):
    """Apply one recipe (batch.py) to the autosave and every manual save of a library entry. Each slot is unlocked,
    edited with the editor's own code, rebuilt and locked; the library files are replaced only once every slot has
    passed, so a failure leaves all of them as they were."""
    r = batchmod.clean(recipe)
    e = next((x for x in library_saves(console) if x["entryId"] == int(entry_id)), None)
    if not e:
        raise RuntimeError("That save isn't in the library.")
    files = [f for f in e["files"] if f["kind"] in ("autosave", "manual")]
    if not files:
        raise RuntimeError("No autosave or manual save in this download.")

    def go(job):
        ready = []
        for n, f in enumerate(files, 1):
            label = "Autosave" if f["kind"] == "autosave" else "Manual save %s" % f["file"].replace("sdimg_SAVEDATA", "")
            job.emit("status", message="%s (%d of %d): unlocking with GarlicSaves…" % (label, n, len(files)))
            src = {"file": f["path"], "name": f["file"]}
            s = Session(_unlock_library_file(console, f["path"], job))
            for line in batchmod.apply_recipe(s, r):
                job.emit("log", message="%s: %s" % (label, line))
            if not s.changes():
                job.emit("log", message="%s: nothing to change, left as it is" % label)
                continue
            job.emit("status", message="%s (%d of %d): rebuilding…" % (label, n, len(files)))
            image, _ = _lock_for_ps5(s, src, job)
            ready.append((src, image, label))
        for src, image, _label in ready:                 # only now, once every slot has passed
            _store_in_library(src, image)
        with LOCK:
            if STATE["src"] and any(src["file"] == STATE["src"].get("file") for src, _, _ in ready):
                STATE["s"] = STATE["f"] = STATE["src"] = None          # the open copy is older than the library now
        job.result = {"edited": [x[2] for x in ready]}
        job.emit("done", message="%d of %d slots edited and locked. Send them in step 4." % (len(ready), len(files))
                 if ready else "Nothing to change in any slot.")
    return task("batch", go)


# ------------------------------------------------------------------ Xbox
def xbox_library():
    """Cloud downloads: [{folder, when, slots:[{slot,title,saved,autosave,edited}]}], newest first."""
    out = []
    if not os.path.isdir(XLIB):
        return out
    for acct in os.listdir(XLIB):
        if not os.path.isdir(os.path.join(XLIB, acct)):
            continue
        for stamp in sorted(os.listdir(os.path.join(XLIB, acct)), reverse=True):
            folder = os.path.join(XLIB, acct, stamp)
            if not os.path.isdir(folder):
                continue
            slots = []
            for name in sorted(os.listdir(folder)):
                d = os.path.join(folder, name, xbfmt.DATA_NAME)
                if name.upper().startswith("SARC") and os.path.isfile(d):
                    try:
                        with open(d, "rb") as f:
                            h = __import__("gta6save.asav", fromlist=["Header"]).Header.parse(f.read(0x170))
                        title = h.title
                        saved = datetime.fromtimestamp(h.timestamp, timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
                    except Exception:  # noqa: BLE001
                        title, saved = name, ""
                    ed = os.path.join(folder, "_edited", name)
                    slots.append({"slot": name, "title": title, "saved": saved,
                                  "autosave": name.upper() == "SARC0015", "edited": os.path.isfile(os.path.join(ed, xbfmt.DATA_NAME)),
                                  "uploaded": os.path.isfile(os.path.join(ed, "UPLOADED.txt"))})
            if slots:
                out.append({"folder": folder, "account": acct, "when": stamp, "slots": slots})
    return sorted(out, key=lambda x: x["when"], reverse=True)


def _in_library(folder, slot):
    """Only folders inside the Xbox Library, and plain slot names (the page sends both)."""
    root, f = os.path.realpath(XLIB), os.path.realpath(folder or "")
    if not f.startswith(root + os.sep) or not _safe(slot) == slot or not slot:
        raise RuntimeError("That save isn't in the Xbox Library.")
    return f


def _safe(name):
    """Cloud names become folder/file names: keep them inside their folder and legal on Windows."""
    n = "".join("_" if ch in '<>:"/\\|?*' or ord(ch) < 32 else ch for ch in str(name or "")).rstrip(". ")
    return n if n.strip(".") else "_"


def xbox_discard(folder, slot):
    """Forget the edited copy of a slot (moved to Backups, not deleted)."""
    ed = os.path.join(_in_library(folder, slot), "_edited", slot)
    if os.path.isdir(ed):
        shutil.move(ed, os.path.join(paths.BACKUPS, "xbox discarded edit %s %s" % (slot, datetime.now().strftime("%Y-%m-%d %H%M%S"))))


def xbox_download():
    def go(job):
        X = xboxlive()
        job.emit("status", message="Finding GTA VI on your Xbox account…")
        game = STATE["xgame"] = X.find_gta6()
        job.emit("status", message="Downloading your GTA VI cloud saves…")
        files, manifest = X.download_all(game)
        if not files:
            raise XboxError("No GTA VI cloud saves on this account yet. Play on Xbox once with cloud sync on.")
        acct = "".join(ch if ch.isalnum() or ch in "-_ " else "_" for ch in X.gamertag) or X.ensure()["xuid"]
        folder = os.path.join(XLIB, acct, datetime.now().strftime("%Y-%m-%d %H%M%S"))
        for cont, atoms in files.items():
            for name, data in atoms.items():
                dst = os.path.join(folder, _safe(cont), _safe(name))
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                with open(dst, "wb") as f:
                    f.write(data)
        with open(os.path.join(folder, "cloud-manifest.json"), "w", encoding="utf-8") as f:
            json.dump({"game": game, "xuid": X.ensure()["xuid"], "containers": manifest}, f, indent=1)
        bk = os.path.join(paths.BACKUPS, "xbox " + datetime.now().strftime("%Y-%m-%d %H%M%S"))
        shutil.copytree(folder, bk)
        job.result = {"folder": folder}
        job.emit("done", message="Downloaded %d save containers." % len(files))
    return task("xdownload", go)


def xbox_save():
    s, src = STATE["s"], STATE["src"]
    if s is None or s.platform != "xbox":
        raise RuntimeError("Open an Xbox save first.")
    with LOCK:
        r = s.export(paths.EDITED)
    if not (src and src.get("platform") == "xbox" and src.get("folder")):
        # opened from an XBsync ZIP/folder: stage it like a cloud download so it can be uploaded
        folder = os.path.join(XLIB, "From files", datetime.now().strftime("%Y-%m-%d %H%M%S"))
        for x in s.xbox_slots:                        # by slot: the ZIP may have extra folders around them
            for n, key in ((xbfmt.DATA_NAME, x["data"]), (xbfmt.HEADER_NAME, x["header"])):
                dst = os.path.join(folder, _safe(x["slot"]), n)
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                with open(dst, "wb") as f:
                    f.write(s.files[key])
        src = STATE["src"] = {"platform": "xbox", "folder": folder, "slot": s.slot}
    ed = os.path.join(src["folder"], "_edited", s.slot)
    os.makedirs(ed, exist_ok=True)
    for name, data in ((xbfmt.DATA_NAME, r["data"]), (xbfmt.HEADER_NAME, r["header"])):
        with open(os.path.join(ed, name), "wb") as f:
            f.write(data)
    if r["sections_changed"] and os.path.exists(os.path.join(ed, "UPLOADED.txt")):
        os.remove(os.path.join(ed, "UPLOADED.txt"))
    return {"zip": r["zip"], "slot": s.slot}


def xbox_batch(folder, recipe):
    """Apply one recipe (batch.py) to every slot of an Xbox download. Each slot continues from its edited copy if it
    has one, like Open does. The edited copies are written only once every slot has passed; the download itself is
    never changed. Uploading stays one slot at a time (step 4)."""
    r = batchmod.clean(recipe)
    d = next((x for x in xbox_library() if os.path.realpath(x["folder"]) == os.path.realpath(folder or "")), None)
    if not d:
        raise RuntimeError("That download isn't in the Xbox Library.")
    folder = d["folder"]
    slots = [x["slot"] for x in d["slots"]]

    def go(job):
        ready = []
        for n, slot in enumerate(slots, 1):
            _in_library(folder, slot)
            label = "Autosave" if slot.upper() == "SARC0015" else slot
            job.emit("status", message="%s (%d of %d): editing…" % (label, n, len(slots)))
            ed = os.path.join(folder, "_edited")
            s = Session(folder, slot, ed if os.path.isfile(os.path.join(ed, slot, xbfmt.DATA_NAME)) else None)
            if s.platform != "xbox" or s.slot != slot:
                raise RuntimeError("%s couldn't be opened as an Xbox save." % slot)
            for line in batchmod.apply_recipe(s, r):
                job.emit("log", message="%s: %s" % (label, line))
            if not s.changes():
                job.emit("log", message="%s: nothing to change, left as it is" % label)
                continue
            out = s.export(paths.EDITED)
            ready.append((slot, out, label))
        for slot, out, _label in ready:                  # only now, once every slot has passed
            ed = os.path.join(folder, "_edited", slot)
            os.makedirs(ed, exist_ok=True)
            for name, data in ((xbfmt.DATA_NAME, out["data"]), (xbfmt.HEADER_NAME, out["header"])):
                with open(os.path.join(ed, name + ".tmp"), "wb") as f:
                    f.write(data)
            for name in (xbfmt.DATA_NAME, xbfmt.HEADER_NAME):
                os.replace(os.path.join(ed, name + ".tmp"), os.path.join(ed, name))
            if os.path.exists(os.path.join(ed, "UPLOADED.txt")):
                os.remove(os.path.join(ed, "UPLOADED.txt"))
        with LOCK:
            src = STATE["src"]
            if src and src.get("folder") and os.path.realpath(src["folder"]) == os.path.realpath(folder) \
                    and any(slot == src.get("slot") for slot, _, _ in ready):
                STATE["s"] = STATE["f"] = STATE["src"] = None          # the open copy is older than the edit now
        job.result = {"edited": [x[2] for x in ready]}
        job.emit("done", message="%d of %d slots edited. Upload them in step 4." % (len(ready), len(slots))
                 if ready else "Nothing to change in any slot.")
    return task("xbatch", go)


# ------------------------------------------------------------------ PC port (Xbox version, darner) and conversion
def pc_status():
    saves = pcport.find_saves()
    return {"root": pcport.saves_root(), "found": os.path.isdir(pcport.saves_root()),
            "saves": [{k: v for k, v in x.items() if k != "ts"} for x in saves]}


def _pc_atoms(s):
    """The open save, edits included, as a PC port save version. -> (atoms, body)."""
    from . import asav as _a
    if s.header is None:
        raise RuntimeError("This save has no sealed game file to convert.")
    if s.header.kind != 1:
        raise RuntimeError("Only story saves can be converted.")
    with LOCK:
        body, n = s.build_body()
    if s.platform == "ps5":
        img = s.files[s.chives_name][s.image_off:] if s.chives_name else s.files[s.sarc_name]
        if img[:4] != b"ASAV":
            raise RuntimeError("This save has no sealed game file to convert.")
        return (pcport.to_pc(img) if n == 0 else pcport.to_pc(img, body)), body
    old = s.files[s.sarc_name]
    data = _a.encode(body, old, keep_capacity=False) if n else old
    atoms = {"data": data, "header": xbfmt.build_header(data), "manifest": pcport.manifest(_a.Header.parse(data).slot),
             "title": _a.Header.parse(data).title}
    pcport.check_atoms(atoms, body)
    return atoms, body


def pc_warnings(s):
    """What to know before this save goes to the PC port."""
    out = []
    try:
        info = summarymod.summary(s, None)["info"]
    except Exception:  # noqa: BLE001
        info = {}
    if info.get("buckmeFrozen"):
        out.append("BuckMe is frozen in this save, so it stays frozen on the PC port too. Fix it first in "
                   "Money > Fix BuckMe.")
    live = next((x for x in pcport.find_saves() if x["autosave"]), None)
    if live and isinstance(info.get("build"), (int, float)):
        try:
            pb = Session(live["path"]).info().get("build")
        except Exception:  # noqa: BLE001
            pb = None
        if isinstance(pb, (int, float)) and info["build"] > pb + 1e-6:
            out.append("This save comes from a newer game version (%.3f) than the PC port's (%.3f). A newer PS5 save "
                       "has loaded on the PC port before, but it isn't guaranteed." % (info["build"], pb))
    return out


def pc_write(where, dest=None):
    """Write the open save to the PC port: where = "install" (a new version in the live save folder) or "export"
    (a version folder inside dest). -> {"title", "slot", "number", "folder", "backup"}."""
    s = STATE["s"]
    if s is None:
        raise RuntimeError("Open a save first.")
    atoms, body = _pc_atoms(s)
    if where == "install":
        r = pcport.install(atoms, body, paths.BACKUPS)
    else:
        n, folder = pcport.export(atoms, body, (dest or "").strip().strip('"'))
        r = {"number": n, "folder": folder, "backup": None}
    r.update(title=atoms["title"], slot=_slot_name(atoms))
    if where == "install" and s.platform == "pc":                # carry on editing from the version just written
        with LOCK:
            _open(os.path.dirname(r["folder"]), {"platform": "pc", "path": os.path.dirname(r["folder"])})
    return r


def _slot_name(atoms):
    from . import asav as _a
    return _a.Header.parse(atoms["data"]).slot


def pc_to_ps5(console, target, library):
    """Put the open PC port / Xbox save (edits included) into one of the player's own PS5 saves (Replace save, docs/17).
    target: a PS5 library file (unlocked with GarlicSaves first) or a decrypted PS5 save on this PC."""
    s = STATE["s"]
    if s is None or s.platform not in ("pc", "xbox"):
        raise RuntimeError("Open a PC port or Xbox save first.")
    with LOCK:
        body, _n = s.build_body()
    doc = jsav.parse(body, deep=True)
    have = {b.hash for b in doc.blocks}
    if any(k not in have for k in transfer.SEC_REQUIRED):
        raise RuntimeError("This save is missing parts every story save has.")
    about = {"title": s.header.title, "slot": s.slot, "platform": s.platform, "build": s.info().get("build"),
             "path": s.path}

    def put(r):
        r.graft(body, about)
        try:
            with LOCK:
                r.export(os.path.join(paths.EDITED, "_fit-check"))       # every graft check, before it counts
        except Exception:
            r._undo_graft()
            raise
        finally:
            shutil.rmtree(os.path.join(paths.EDITED, "_fit-check"), ignore_errors=True)
        _renew_features()
        STATE["platform"] = "ps5"

    if library:
        if console is None:
            raise RuntimeError("Find your PS5 first.")
        e = next((x for x in library_saves(console) for f in x["files"] if f["path"] == target), None)
        if e is None:
            raise RuntimeError("That save isn't in the PS5 library.")

        def go(job):
            job.emit("status", message="Unlocking your PS5 save with GarlicSaves…")
            out = _unlock_library_file(console, target, job)
            with LOCK:
                r = _open(out, src={"file": target, "name": os.path.basename(target)})
            job.emit("status", message="Putting the progress in…")
            put(r)
            job.result = {"title": about["title"]}
            job.emit("done", message="Done. Your PS5 save now holds “%s”. Send it in step 4." % about["title"])
        return task("topss", go)
    target = (target or "").strip().strip('"')
    if pcport.detect(target) != "ps5":
        raise RuntimeError("That isn't a decrypted PS5 save.")
    with LOCK:
        r = _open(target)
    put(r)
    return {"title": about["title"]}


def xbox_check():
    def go(job):
        X = xboxlive()
        game = STATE["xgame"] = STATE["xgame"] or X.find_gta6()
        job.emit("status", message="Checking cloud access (read-only)…")
        conts = X.containers(game)
        for c in conts:
            if not c["name"].upper().startswith("SARC"):
                continue
            atoms = X.atoms(game, c["path"])
            tags = {n: X.head_atom(game, r) for n, r in atoms.items()}
            strong = all(t and not t.startswith("W/") for t in tags.values())
            job.emit("log", message="%s: %s — %s" % (c["name"], ", ".join(sorted(atoms)), "can be read" if strong else "no strong version tag"))
        up = ""
        try:
            X.bound()
            job.emit("log", message="upload sign-in: OK (signed session issued). Xbox only decides on the write itself when you upload.")
        except XboxError as e:
            up = " The upload sign-in was refused, so uploading won't work."
            job.emit("log", message="upload sign-in: REFUSED: %s" % e)
        job.result = {"containers": len(conts), "upload": not up}
        job.emit("done", message="Download access works. Found %d containers.%s" % (len(conts), up))
    return task("xcheck", go)


def xbox_upload(folder, slot, force=False):
    folder = _in_library(folder, slot)
    ed = os.path.join(folder, "_edited", slot)
    files = {}
    for name in (xbfmt.DATA_NAME, xbfmt.HEADER_NAME):
        with open(os.path.join(ed, name), "rb") as f:
            files[name] = f.read()
    from . import asav as _a
    if not all(_a.verify(files[xbfmt.DATA_NAME]).values()) or not all(xbfmt.verify(files[xbfmt.HEADER_NAME], files[xbfmt.DATA_NAME]).values()):
        raise RuntimeError("The edited files failed their own checks; not uploading.")

    def go(job):
        X = xboxlive()
        game = STATE["xgame"] = STATE["xgame"] or X.find_gta6()
        mpath, man, expect = os.path.join(folder, "cloud-manifest.json"), None, None
        if os.path.isfile(mpath):
            with open(mpath, encoding="utf-8") as f:
                man = json.load(f)
            if man.get("xuid") and man["xuid"] != X.ensure()["xuid"]:
                raise XboxError("This save was downloaded from a different Xbox account. Sign in with that account.")
            base = (man.get("containers", {}).get(slot) or {}).get("atoms") or {}
            expect = None if force else {n: [a["sha256"]] + man.get("uploaded", {}).get(slot, {}).get(n, []) for n, a in base.items()}
        bk = os.path.join(paths.BACKUPS, "xbox cloud before upload " + datetime.now().strftime("%Y-%m-%d %H%M%S"))
        r = X.upload_slot(game, slot, files, bk, log=lambda m: job.emit("status", message=m), expect=expect)
        if man is not None:                           # a later edit of the same download may replace this upload
            up = man.setdefault("uploaded", {}).setdefault(slot, {})
            for n, d in files.items():
                up.setdefault(n, []).append(hashlib.sha256(d).hexdigest())
            with open(mpath + ".tmp", "w", encoding="utf-8") as f:
                json.dump(man, f, indent=1)
            os.replace(mpath + ".tmp", mpath)
        with open(os.path.join(ed, "UPLOADED.txt"), "w") as f:
            f.write(datetime.now().isoformat())
        job.result = r
        job.emit("done", message="Uploaded %s. Start GTA VI on Xbox and load it." % slot)
    return task("xupload", go)


# ------------------------------------------------------------------ HTTP
class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def _send(self, code, body, ctype="application/json"):
        if not isinstance(body, bytes):
            body = json.dumps(body, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", ctype if ctype.startswith("image/") else ctype + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def _ok_origin(self):
        host = self.headers.get("Host", "")
        return host.startswith("127.0.0.1:") or host.startswith("localhost:")

    def _app(self):
        c = STATE["console"]
        L = link()
        j = L.job
        return {"signedIn": GARLIC.signed_in, "user": GARLIC.user, "consoles": STATE["consoles"],
                "console": c, "paired": bool(c and L.is_paired(c)),
                "library": library_saves(c) if c else [],
                "job": {"kind": j.kind, "done": j.done, "error": j.error, "result": j.result, "events": len(j.events)} if j else None,
                "loaded": STATE["s"] is not None, "src": STATE["src"], "data": paths.DATA, "frozen": paths.FROZEN,
                "platform": STATE["platform"], "loadedPlatform": STATE["s"].platform if STATE["s"] else None,
                "loadedSlot": getattr(STATE["s"], "slot", None) if STATE["s"] else None,
                "xbox": {"signedIn": xboxlive().signed_in, "gamertag": xboxlive().gamertag,
                         "game": STATE["xgame"], "library": xbox_library()},
                "pc": pc_status()}

    def do_GET(self):
        if not self._ok_origin():
            return self._send(403, {"error": "forbidden"})
        u = urlparse(self.path)
        q = {k: v[0] for k, v in parse_qs(u.query).items()}
        try:
            if u.path == "/":
                with open(paths.UI, "rb") as f:
                    return self._send(200, f.read(), "text/html")
            if u.path in ("/favicon.ico", "/icon.png"):
                with open(paths.ICON_ICO if u.path.endswith("ico") else paths.ICON_PNG, "rb") as f:
                    return self._send(200, f.read(), "image/x-icon" if u.path.endswith("ico") else "image/png")
            if u.path == "/api/ping":
                STATE["last_ping"] = time.time(); STATE["pinged"] = True
                return self._send(200, {"ok": True})
            if u.path == "/api/atlas":
                with open(os.path.join(paths.PKG, "data", "atlas.json"), encoding="utf-8") as f:
                    return self._send(200, json.load(f))
            if u.path == "/api/app":
                return self._send(200, self._app())
            if u.path == "/api/events":
                j = link().job
                return self._send(200, {"events": j.since(int(q.get("since", 0))) if j else [],
                                        "done": bool(j and j.done)})
            s = STATE["s"]
            if u.path == "/api/state":
                return self._send(200, {"loaded": s is not None, "info": s.info() if s else None,
                                        "default": DEFAULT_SRC, "out": STATE["out"]})
            if s is None:
                return self._send(409, {"error": "no save loaded"})
            with LOCK:
                f = STATE["f"]
                routes = {
                    "/api/section": lambda: s.section(int(q["i"])),
                    "/api/raw": lambda: {"text": s.cur[int(q["i"])].decode("utf-8")},
                    "/api/search": lambda: s.search(q.get("q", "")),
                    "/api/changes": lambda: s.changes(),
                    "/api/stats": lambda: f.stats(),
                    "/api/inventory": lambda: f.inventory_rows(),
                    "/api/player": lambda: f.player(),
                    "/api/unlocks": lambda: Unlocks(s).status(),
                    "/api/summary": lambda: summarymod.summary(s, f.names),
                    "/api/pc/warnings": lambda: pc_warnings(s),
                    "/api/vehicles": lambda: dict(vehicles.catalogue(), cars=vehicles.cars(s, f.names), plates=vehicles.plates(s)),
                    "/api/weapons": lambda: weapons.status(s),
                    "/api/outfits": lambda: outfits.status(s),
                    "/api/progress": lambda: progress.status(s),
                    "/api/transfer/sources": lambda: transfer.sources(paths.DECRYPTED, xbox_library(), exclude=s.path),
                }
                if u.path in routes:
                    return self._send(200, routes[u.path]())
                if u.path == "/api/names":
                    names = f.names.for_ui()
                    names.update({"%08x" % h: v for h, v in STRUCT_LABELS.items() if "%08x" % h not in names})
                    return self._send(200, names)
                if u.path == "/api/money":
                    m = f.money()
                    m.pop("mirrors", None)
                    for k in ("checking", "savings"):
                        if m[k]:
                            m[k].pop("qty_path", None)
                    for c in m["cash"]:
                        c["who"] = f.char_of(c["inv"])
                    return self._send(200, m)
            return self._send(404, {"error": "not found"})
        except Exception as e:  # noqa: BLE001
            traceback.print_exc()
            return self._send(400, {"error": str(e)})

    def do_POST(self):
        if not self._ok_origin() or self.headers.get("X-GTA6") != "1":
            return self._send(403, {"error": "forbidden"})
        n = int(self.headers.get("Content-Length", "0"))
        try:
            body = json.loads(self.rfile.read(n) or b"{}")
            p = self.path
            # ---- account / console (no save needed)
            if p == "/api/garlic/signin":
                r = GARLIC.start_signin()
                webbrowser.open(r["verification_uri"])
                return self._send(200, r)
            if p == "/api/garlic/poll":
                return self._send(200, {"status": GARLIC.poll_signin(), "user": GARLIC.user})
            if p == "/api/garlic/signout":
                GARLIC.sign_out(); return self._send(200, {"ok": True})
            if p == "/api/platform":
                STATE["platform"] = body.get("platform") if body.get("platform") in ("xbox", "pc") else "ps5"
                return self._send(200, self._app())
            if p == "/api/xbox/signin":
                r = xboxlive().start_signin()
                webbrowser.open(r["verification_uri"])
                return self._send(200, r)
            if p == "/api/xbox/poll":
                return self._send(200, {"status": xboxlive().poll_signin(), "gamertag": xboxlive().gamertag})
            if p == "/api/xbox/signout":
                xboxlive().sign_out(); STATE["xgame"] = None; return self._send(200, {"ok": True})
            if p == "/api/xbox/download":
                xbox_download(); return self._send(200, {"ok": True})
            if p == "/api/xbox/check":
                xbox_check(); return self._send(200, {"ok": True})
            if p == "/api/xbox/open":
                with LOCK:
                    src = {"platform": "xbox", "folder": body.get("folder"), "slot": body.get("slot")} if body.get("folder") else None
                    ed = None
                    if src:
                        _in_library(src["folder"], src["slot"])
                        ed = os.path.join(src["folder"], "_edited")
                        ed = ed if os.path.isfile(os.path.join(ed, src["slot"], xbfmt.DATA_NAME)) else None
                    s0 = _open(body.get("folder") or body["path"].strip().strip('"'), src, body.get("slot"), ed)
                    if s0.platform != "xbox":
                        STATE["s"] = STATE["f"] = STATE["src"] = None
                        raise RuntimeError("That isn't an Xbox save (no SARC folder with Save Game Data and Save Game Header).")
                    info = s0.info()
                return self._send(200, info)
            if p == "/api/xbox/discard":
                xbox_discard(body["folder"], body["slot"]); return self._send(200, {"ok": True})
            if p == "/api/xbox/save":
                return self._send(200, xbox_save())
            if p == "/api/pc/open":
                with LOCK:
                    path = (body.get("path") or "").strip().strip('"')
                    s0 = _open(path, {"platform": "pc", "path": path}, body.get("slot") or None)
                    if s0.platform != "pc":
                        STATE["s"] = STATE["f"] = STATE["src"] = None
                        raise RuntimeError("That isn't a PC port save.")
                    STATE["platform"] = "pc"
                    info = s0.info()
                return self._send(200, info)
            if p == "/api/pc/write":
                return self._send(200, pc_write("install" if body.get("where") == "install" else "export", body.get("dest")))
            if p == "/api/pc/to-ps5":
                r = pc_to_ps5(STATE["console"], body.get("target"), bool(body.get("library")))
                return self._send(200, r or {"ok": True})
            if p == "/api/xbox/batch":
                xbox_batch(body.get("folder"), body.get("recipe") or {}); return self._send(200, {"ok": True})
            if p == "/api/xbox/upload":
                xbox_upload(body["folder"], body["slot"], bool(body.get("force"))); return self._send(200, {"ok": True})
            if p == "/api/ps5/discover":
                STATE["consoles"] = discover((body.get("ip") or "").strip() or None)
                if len(STATE["consoles"]) == 1:
                    STATE["console"] = STATE["consoles"][0]
                return self._send(200, self._app())
            if p == "/api/ps5/select":
                STATE["console"] = next((c for c in STATE["consoles"] if c["hostId"] == body.get("hostId")), None)
                return self._send(200, self._app())
            c = STATE["console"]
            if p.startswith("/api/ps5/") and p != "/api/ps5/cancel" and c is None:
                raise RuntimeError("Find your PS5 first.")
            if p == "/api/ps5/pair":
                link().pair(c); return self._send(200, {"ok": True})
            if p == "/api/ps5/browse":
                link().browse(c); return self._send(200, {"ok": True})
            if p == "/api/ps5/download":
                link().download(body.get("entryIds") or []); return self._send(200, {"ok": True})
            if p == "/api/ps5/finish":
                link().finish(); return self._send(200, {"ok": True})
            if p == "/api/ps5/cancel":
                link().cancel(); return self._send(200, {"ok": True})
            if p == "/api/ps5/upload":
                e = next((x for x in library_saves(c) if x["entryId"] == int(body["entryId"])), None)
                if not e:
                    raise RuntimeError("That save isn't in the library.")
                link().upload(c, e["entryId"], e["user"]); return self._send(200, {"ok": True})
            if p == "/api/flow/open":
                open_from_ps5(c, body["path"]); return self._send(200, {"ok": True})
            if p == "/api/flow/save":
                save_for_ps5(); return self._send(200, {"ok": True})
            if p == "/api/batch":
                batch_ps5(c, body["entryId"], body.get("recipe") or {}); return self._send(200, {"ok": True})
            if p == "/api/flow/restore":
                f0 = body["path"]
                if os.path.exists(f0 + ".original"):
                    shutil.copy2(f0 + ".original", f0)
                    if os.path.exists(f0 + ".edited"):
                        os.remove(f0 + ".edited")
                return self._send(200, self._app())
            with LOCK:
                if p == "/api/load":                       # any save: PS5, Xbox or PC port, told apart by its files
                    path = body["path"].strip().strip('"')
                    s0 = _open(path, {"platform": "pc", "path": path} if pcport.detect(path) == "pc" else None)
                    STATE["platform"] = s0.platform
                    return self._send(200, s0.info())
                s = STATE["s"]
                if s is None:
                    return self._send(409, {"error": "no save loaded"})
                f = STATE["f"]
                if p == "/api/money":
                    cash = {int(k): int(v) for k, v in (body.get("cash") or {}).items()}
                    return self._send(200, {"log": f.set_money(
                        checking=None if body.get("checking") is None else int(body["checking"]),
                        savings=None if body.get("savings") is None else int(body["savings"]), cash=cash,
                        over_limit=bool(body.get("over_limit")))})
                if p == "/api/money/repair":
                    return self._send(200, {"log": f.repair_money()})
                if p == "/api/player":
                    return self._send(200, {"log": f.set_player(body.get("changes") or {})})
                if p == "/api/maxplayer":
                    return self._send(200, {"log": f.max_player(skills=bool(body.get("skills", True)))})
                if p == "/api/unlocks":
                    allowed = {"cheats", "story_flag", "challenges", "clothes", "inferred", "tattoos", "wardrobe_all",
                               "tattoos_all", "shop_clothes", "shop_all"}
                    opts = {k: v for k, v in body.items() if k in allowed}
                    for k in ("clothes", "tattoos", "wardrobe_all", "tattoos_all"):
                        opts[k] = [c for c in (opts.get(k) or []) if c in ("L", "J")]
                    return self._send(200, {"log": Unlocks(s).apply(opts)})
                if p == "/api/maxammo":
                    return self._send(200, {"log": f.max_ammo()})
                if p == "/api/setammo":
                    return self._send(200, {"log": f.set_ammo(body.get("value"))})
                if p == "/api/weapons/add":
                    return self._send(200, {"log": weapons.add(s, body.get("who"), body.get("ids") or [])})
                if p == "/api/stat":
                    return self._send(200, {"raw": f.set_stat(body["group"], int(body["row"]), body["value"])})
                if p == "/api/qty":
                    return self._send(200, {"raw": f.set_qty(body["path"], body["value"])})
                if p == "/api/edit":
                    return self._send(200, s.edit(int(body["i"]), int(body["id"]), body["value"]))
                if p == "/api/setraw":
                    s.set_raw(int(body["i"]), body["text"]); return self._send(200, {"ok": True})
                if p == "/api/revert":
                    whole = body.get("i") is None and s.grafted
                    s.revert(body.get("i"))
                    if whole:
                        _renew_features()
                    return self._send(200, {"ok": True})
                if p == "/api/vehicles/swap":
                    return self._send(200, {"log": vehicles.swap(s, body["guid"], body["model"])})
                if p == "/api/outfits/add":
                    return self._send(200, {"log": outfits.add(s, body.get("who"), body.get("ids"))})
                if p == "/api/outfits/clear":
                    return self._send(200, {"log": outfits.clear(s, body.get("who"), body.get("slot"))})
                if p == "/api/progress/complete":
                    return self._send(200, {"log": progress.complete(s, body.get("keys"))})
                if p == "/api/progress/cheats":
                    return self._send(200, {"log": progress.cheats(s, bool(body.get("early")))})
                if p == "/api/progress/map":
                    return self._send(200, {"log": progress.reveal_map(s)})
                if p == "/api/progress/fix":
                    return self._send(200, {"log": progress.fix(s, body.get("key"))})
                if p == "/api/progress/consumables":
                    return self._send(200, {"log": progress.fill_consumables(s, body.get("who"))})
                if p == "/api/progress/teleport":
                    return self._send(200, {"log": progress.teleport(s, body.get("spot"))})
                if p == "/api/vehicles/plate":
                    return self._send(200, {"log": vehicles.set_plate(s, body["guid"], body.get("plate"))})
                if p == "/api/transfer/preview":
                    d = transfer.read_donor(body.get("path"), body.get("slot") or None)
                    pv = transfer.preview(s, d)
                    STATE["donor"] = d
                    return self._send(200, pv)
                if p == "/api/transfer/apply":
                    d = STATE.get("donor")
                    if not d or d["path"] != os.path.abspath((body.get("path") or "").strip().strip('"')):
                        raise RuntimeError("Check the donor save first.")
                    log = transfer.apply(s, d)
                    STATE["donor"] = None
                    _renew_features()
                    return self._send(200, {"log": log})
                if p == "/api/export":
                    out = body.get("out") or STATE["out"]
                    STATE["out"] = out
                    return self._send(200, s.export(out))
            return self._send(404, {"error": "not found"})
        except Exception as e:  # noqa: BLE001
            traceback.print_exc()
            return self._send(400, {"error": str(e)})


# ------------------------------------------------------------------ window
def open_window(url):
    """Edge/Chrome 'app' window (no tabs or address bar) when available, else the default browser."""
    if os.name == "nt":
        cands = [os.path.join(os.environ.get(v, ""), r"Microsoft\Edge\Application\msedge.exe")
                 for v in ("PROGRAMFILES(X86)", "PROGRAMFILES", "LOCALAPPDATA")]
        cands += [os.path.join(os.environ.get(v, ""), r"Google\Chrome\Application\chrome.exe")
                  for v in ("PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA")]
        for exe in cands:
            if os.path.isfile(exe):
                prof = os.path.join(paths.CONFIG_DIR, "window")
                subprocess.Popen([exe, "--app=" + url, "--window-size=1320,880", "--user-data-dir=" + prof,
                                  "--no-first-run", "--no-default-browser-check",
                                  # keep the page running while it is covered: transfers need the window's messages
                                  "--disable-background-timer-throttling", "--disable-renderer-backgrounding",
                                  "--disable-backgrounding-occluded-windows"], creationflags=0x08000000)
                return
    webbrowser.open(url)


def _watchdog(srv):
    """Quit when the window has been closed: no request for IDLE_QUIT s. Browsers let a covered window's timers run only
    once a minute, so this must be well above 60 s, and never while a transfer runs (it would cut the PS5 off)."""
    while True:
        time.sleep(5)
        job = LINK.job if LINK else None
        if job and not job.done:
            STATE["last_ping"] = time.time()
            continue
        if STATE["pinged"] and time.time() - STATE["last_ping"] > IDLE_QUIT:
            srv.shutdown()
            return


def run(path=None, port=8765, open_browser=True):
    paths.ensure()
    if path is None and os.path.isdir(paths.DECRYPTED):
        zips = sorted((x for x in os.listdir(paths.DECRYPTED) if x.lower().endswith(".zip")),
                      key=lambda x: os.path.getmtime(os.path.join(paths.DECRYPTED, x)), reverse=True)
        path = os.path.join(paths.DECRYPTED, zips[0]) if zips else None
    if path:
        try:
            _open(path)
        except Exception as e:  # noqa: BLE001
            print("could not load %s: %s" % (path, e))
    for p in range(port, port + 20):
        try:
            srv = ThreadingHTTPServer(("127.0.0.1", p), Handler)
            break
        except OSError:
            continue
    else:
        sys.exit("no free port")
    url = "http://127.0.0.1:%d/" % srv.server_address[1]
    print("GTA VI Save Tool running at %s" % url, flush=True)
    if open_browser:
        threading.Timer(0.3, lambda: open_window(url)).start()
        if paths.FROZEN:
            threading.Thread(target=_watchdog, args=(srv,), daemon=True).start()
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
