"""The Xbox-version PC port's saves (VIctory / darner), and conversion between them and PS5 saves.

Save folder (darner):
  %LOCALAPPDATA%\\darner\\data\\7952987A\\saves\\<user>\\<container guid>\\<Container>~<fnv1a64>\\v<N>\\{0,1,manifest}
  Container = the slot name (SARC0000 manual saves, SARC0015 the autosave, plus Player and SettingsProfileSettings).
  v<N> counts how often darner saved that container: it writes v<N+1> (atoms 0 and 1 first, manifest last) and loads
  the newest version with a readable manifest; older versions are deleted at a later save.
  0 = "Save Game Data" (the ASAV, Xbox format: version 2, exactly stored_end bytes)
  1 = "Save Game Header" (296 bytes, see xbox.py; every field follows from atom 0, built by xbox.build_header)
  manifest = container name twice, "Save Game Data", "Save Game Header", each as u32 length + ASCII.

PS5 -> PC (to_pc): the recipe that loaded in game on 2026-12-03 (the standalone Save Importer, folded in here). The PS5
save's own ASAV header becomes a SARC0015 autosave the way the game names one, and the game data is encoded with it:
  0x04 version 1 -> 2; 0x28 title gets "(Autosave) " once; 0x128 slot SARC0015; 0x152 1 = autosave;
  0x15C slot number 15; 0x160 checksum, 0x168 stored end and the HMAC trailer recomputed by asav.encode.
  Kept: timestamp, 0x154 story position, 0x158 completion %, everything else. An unedited save keeps its own LZ4 block
  byte for byte (the in-game proof); an edited one is compressed again.
PC -> PS5: the PC save is the donor of "Replace save" (transfer.py, docs/17): its whole game data goes into the
player's own PS5 container, so the result stays locked to their account.

Writing: a new version folder only (write_version refuses an existing one). Into the live darner folder only when the
player asks for it (install), after the whole container is copied to Backups; never over an existing version.
Undo = delete the new v<N> folder, and the version before it is the newest again.
"""
from __future__ import annotations

import hashlib
import os
import shutil
import struct
from datetime import datetime, timezone

from . import asav, xbox

TITLE_ID = "7952987A"
AUTOSAVE = "SARC0015"
AUTOSAVE_NUMBER = 15
AUTOSAVE_PREFIX = "(Autosave) "
ATOMS = ("0", "1", "manifest")              # darner's write order
ATOM_NAMES = (xbox.DATA_NAME, xbox.HEADER_NAME)


class PortError(ValueError):
    pass


# ------------------------------------------------------------------ names and folders
def fnv1a64(s):
    h = 0xCBF29CE484222325
    for c in s.encode():
        h = ((h ^ c) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def container_folder(name):
    """darner's folder name for a container: <name>~<FNV-1a 64 of the name>."""
    return "%s~%016x" % (name, fnv1a64(name))


def manifest(name):
    return b"".join(struct.pack("<I", len(s)) + s.encode() for s in (name, name) + ATOM_NAMES)


def read_manifest(folder):
    """The manifest's strings, or None if it's missing or unreadable."""
    try:
        with open(os.path.join(folder, "manifest"), "rb") as f:
            raw = f.read()
    except OSError:
        return None
    names, i = [], 0
    while i < len(raw):
        if i + 4 > len(raw):
            return None
        n = int.from_bytes(raw[i:i + 4], "little")
        if n > 256 or i + 4 + n > len(raw):
            return None
        names.append(raw[i + 4:i + 4 + n].decode("ascii", "replace"))
        i += 4 + n
    return names


def saves_root():
    base = os.environ.get("LOCALAPPDATA") or os.path.join(os.path.expanduser("~"), "AppData", "Local")
    return os.path.join(base, "darner", "data", TITLE_ID, "saves")


def _is_container(p):
    n = os.path.basename(os.path.normpath(p))
    name, _, h = n.partition("~")
    return bool(h) and os.path.isdir(p) and n == container_folder(name)


def _is_version(p):
    return os.path.isdir(p) and all(os.path.isfile(os.path.join(p, a)) for a in ATOMS)


def versions(container):
    """[(number, folder)] of every v<N> folder, oldest first."""
    out = []
    for n in os.listdir(container):
        p = os.path.join(container, n)
        if n[:1] == "v" and n[1:].isdigit() and os.path.isdir(p):
            out.append((int(n[1:]), p))
    return sorted(out)


def current(container):
    """(number, folder) of the version darner loads: the newest with a readable manifest and both atoms, or None."""
    for n, p in reversed(versions(container)):
        if read_manifest(p) is not None and _is_version(p):
            return n, p
    return None


def _containers_under(path):
    """Every container folder at or under path (a saves root, a user folder, a guid folder or a container)."""
    if _is_container(path):
        return [path]
    out = []
    for r, dirs, _files in os.walk(path):
        for d in list(dirs):
            p = os.path.join(r, d)
            if _is_container(p):
                out.append(p)
                dirs.remove(d)
        if r.count(os.sep) - path.count(os.sep) > 4:
            dirs[:] = []
    return sorted(out)


def _story(container):
    return os.path.basename(container).split("~")[0].upper().startswith("SARC")


def resolve(path):
    """A PC port save location -> {"files": {"<slot>/Save Game Data": ..., "<slot>/Save Game Header": ...},
    "versions": {slot: (container, number, folder)}}, or None when path isn't one. path may be the saves root, a user
    or guid folder (every story slot), a container (its current version) or one version folder."""
    path = os.path.normpath(path or "")
    if not os.path.isdir(path):
        return None
    picks = []
    if _is_version(path) and read_manifest(path):
        c = os.path.dirname(path)
        name = read_manifest(path)[0]
        n = os.path.basename(path)[1:]
        picks.append((name, c, int(n) if n.isdigit() else 0, path))
    else:
        for c in _containers_under(path):
            cur = current(c) if _story(c) else None
            if cur:
                picks.append((os.path.basename(c).split("~")[0], c, cur[0], cur[1]))
    if not picks:
        return None
    files, vers = {}, {}
    for name, c, n, folder in picks:
        with open(os.path.join(folder, "0"), "rb") as f:
            data = f.read()
        with open(os.path.join(folder, "1"), "rb") as f:
            head = f.read()
        if data[:4] != b"ASAV":
            continue
        if name in vers and vers[name][1] >= n:
            continue
        files["%s/%s" % (name, xbox.DATA_NAME)], files["%s/%s" % (name, xbox.HEADER_NAME)] = data, head
        vers[name] = (c, n, folder)
    return {"files": files, "versions": vers} if files else None


def find_saves(root=None):
    """Every story slot in the live PC port save folder, newest first:
    [{"path", "container", "slot", "version", "title", "saved", "autosave", "build"}]. Read-only."""
    root = root or saves_root()
    out = []
    if not os.path.isdir(root):
        return out
    for c in _containers_under(root):
        cur = current(c) if _story(c) else None
        if not cur:
            continue
        try:
            with open(os.path.join(cur[1], "0"), "rb") as f:
                h = asav.Header.parse(f.read(asav.HEADER_SIZE))
        except (OSError, asav.AsavError, ValueError):
            continue
        slot = os.path.basename(c).split("~")[0]
        out.append({"path": c, "container": c, "slot": slot, "version": cur[0], "title": h.title, "ts": h.timestamp,
                    "saved": datetime.fromtimestamp(h.timestamp, timezone.utc).strftime("%Y-%m-%d %H:%M UTC"),
                    "autosave": slot.upper() == AUTOSAVE})
    return sorted(out, key=lambda x: x["ts"], reverse=True)


def detect(path):
    """"pc", "xbox", "ps5" or None, from the files alone (nothing is decoded)."""
    import zipfile
    path = (path or "").strip().strip('"')
    if not os.path.exists(path):
        return None
    if os.path.isdir(path):
        if resolve(path):
            return "pc"
        for r, _d, ns in os.walk(path):
            if xbox.DATA_NAME in ns and xbox.HEADER_NAME in ns:
                return "xbox"
            if any(n == "chives.dat" or n.startswith("SARC") or n == "memory.dat" for n in ns):
                return "ps5"
        return None
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as z:
            names = [n.rsplit("/", 1)[-1] for n in z.namelist()]
        if xbox.DATA_NAME in names:
            return "xbox"
        if any(n == "chives.dat" or n.startswith("SARC") or n == "memory.dat" for n in names):
            return "ps5"
    return None


# ------------------------------------------------------------------ PS5 -> PC
def autosave_title(title):
    return title if title.startswith(AUTOSAVE_PREFIX) else AUTOSAVE_PREFIX + title


def to_pc(image, body=None, packed=None):
    """image: a sealed PS5 ASAV (its header is the template). body: the game data to put in it (default: the image's
    own); packed: its LZ4 block when body is unedited (keeps the compressed data byte-identical).
    -> {"data", "header", "manifest", "title"} for a SARC0015 autosave."""
    h = asav.Header.parse(image)
    if h.kind != 1:
        raise PortError("this isn't a story save")
    if body is None:
        dec = asav.decode(image)
        body, packed = dec.jsav, dec.packed
    title = autosave_title(h.title)
    t16 = title.encode("utf-16le")
    if len(t16) >= 0x100:
        raise PortError("the save's name is too long for the autosave slot: %r" % title)
    t = bytearray(image[:asav.HEADER_SIZE])
    struct.pack_into("<I", t, 0x04, 2)
    t[0x28:0x128] = t16.ljust(0x100, b"\0")
    t[0x128:0x150] = AUTOSAVE.encode().ljust(0x28, b"\0")
    t[0x152] = 1
    struct.pack_into("<I", t, 0x15C, AUTOSAVE_NUMBER)
    data = asav.encode(body, bytes(t) + image[asav.HEADER_SIZE:], keep_capacity=False, packed=packed)
    out = {"data": data, "header": xbox.build_header(data), "manifest": manifest(AUTOSAVE), "title": title}
    check_atoms(out, body)
    return out


def check_atoms(atoms, body):
    """Every check a PC port version must pass. Raises PortError naming the ones that fail."""
    data, head = atoms["data"], atoms["header"]
    r = {}
    try:
        dec = asav.decode(data, strict=True)
    except (asav.AsavError, ValueError):
        raise PortError("the PC save doesn't decode") from None
    r.update({k: v for k, v in asav.verify(data).items() if k != "trailer_reversed"})
    r.update(xbox.verify(head, data))
    h = dec.header
    r["exact_length"] = len(data) == h.stored_end
    r["same_game_data"] = dec.jsav == body
    r["header_matches_data"] = head == xbox.build_header(data)
    r["manifest"] = atoms["manifest"] == manifest(h.slot)
    r["pc_format"] = h.version == 2 and h.kind == 1
    bad = [k for k, v in r.items() if v is not True]
    if bad:
        raise PortError("the PC save failed its checks: %s" % ", ".join(bad))
    return r


def write_version(container, number, atoms):
    """Write v<number> with atoms in darner's order (0, 1, manifest last). The folder must not exist."""
    dst = os.path.join(container, "v%d" % number)
    os.makedirs(dst)                      # raises if it exists: an existing version is never touched
    try:
        for name, key in zip(ATOMS, ("data", "header", "manifest")):
            with open(os.path.join(dst, name), "xb") as f:
                f.write(atoms[key])
                f.flush()
                os.fsync(f.fileno())
    except BaseException:
        shutil.rmtree(dst, ignore_errors=True)
        raise
    return dst


def read_back(folder, body):
    a = {}
    for name, key in zip(ATOMS, ("data", "header", "manifest")):
        with open(os.path.join(folder, name), "rb") as f:
            a[key] = f.read()
    return check_atoms(a, body)


def _slot_of(atoms):
    return asav.Header.parse(atoms["data"]).slot


def next_version(container):
    """A version number above every version of this container, here and in the live PC port save folder (darner
    loads the newest, so a lower number would be ignored once copied in)."""
    seen = [n for n, _p in versions(container)] if os.path.isdir(container) else []
    name = os.path.basename(os.path.normpath(container))
    root = saves_root()
    for x in _containers_under(root) if os.path.isdir(root) else []:
        if os.path.basename(x) == name:
            seen += [n for n, _p in versions(x)]
    return max(seen) + 1 if seen else 1


def _write_checked(container, atoms, body, number=None):
    n = number or next_version(container)
    folder = write_version(container, n, atoms)
    try:
        read_back(folder, body)
    except Exception:
        shutil.rmtree(folder, ignore_errors=True)
        raise
    return n, folder


def export(atoms, body, dest_dir):
    """Write a PC save into a folder the player picked, as <dest>\\<Container>~<hash>\\v<N>. -> (number, folder)."""
    if not dest_dir or not os.path.isdir(dest_dir):
        raise PortError("Pick an existing folder to save into.")
    name = container_folder(_slot_of(atoms))
    c = dest_dir if os.path.basename(os.path.normpath(dest_dir)) == name else os.path.join(dest_dir, name)
    return _write_checked(c, atoms, body)


def live_container(slot):
    """The live container folder for a slot (the newest user/guid that has PC port saves), or None."""
    root = saves_root()
    if not os.path.isdir(root):
        return None
    name = container_folder(slot)
    have = [c for c in _containers_under(root) if os.path.basename(c) == name]
    if have:
        return max(have, key=lambda c: current(c)[0] if current(c) else 0)
    guids = sorted({os.path.dirname(c) for c in _containers_under(root)},
                   key=lambda g: max([os.path.getmtime(os.path.join(g, x)) for x in os.listdir(g)] or [0]))
    return os.path.join(guids[-1], name) if guids else None


def install(atoms, body, backups):
    """Put a PC save into the live PC port save folder as a new version of its slot. The container is copied to
    backups first; no existing version is changed. -> {"number", "folder", "backup"}."""
    c = live_container(_slot_of(atoms))
    if c is None:
        raise PortError("No PC port save folder found on this PC. Start the PC port and save once, or use Export.")
    bk = None
    if os.path.isdir(c):
        bk = os.path.join(backups, "pc port %s %s" % (os.path.basename(c).split("~")[0],
                                                      datetime.now().strftime("%Y-%m-%d %H%M%S")))
        shutil.copytree(c, bk)
    os.makedirs(c, exist_ok=True)
    n, folder = _write_checked(c, atoms, body)
    return {"number": n, "folder": folder, "backup": bk}


def file_hashes(top):
    out = {}
    for r, _d, ns in os.walk(top):
        for n in ns:
            p = os.path.join(r, n)
            with open(p, "rb") as f:
                out[os.path.relpath(p, top).replace("\\", "/")] = hashlib.sha256(f.read()).hexdigest()
    return out
