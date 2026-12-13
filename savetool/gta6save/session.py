"""Editing session over a GarlicSaves/GarlicTransfer decrypted save (ZIP or folder)."""
from __future__ import annotations

import io
import json
import os
import struct
import zipfile
from datetime import datetime, timezone

from . import asav, jsav
from .names import section_name
from .tree import tokenize, format_value

# The PS5 Autosave (sdimg_sce_sdmemory/memory.dat) goes back in a fixed 2 MiB slot. A re-pack on the way back can be
# about 0.4% bigger than the save, so an edited Autosave may not end past this (Save Garage holds the same figure).
AUTOSAVE_MAX = 2_080_000


def is_ps5_autosave(name: str | None) -> bool:
    return bool(name) and (name.rsplit("/", 1)[-1] == "memory.dat" or "sce_sdmemory" in name)


def wrap_image(original_file: bytes, off: int, new_image: bytes) -> bytes:
    prefix = bytearray(original_file[:off])
    if prefix[:8] == b"SLAYER1\0":
        at = 16 + int.from_bytes(prefix[12:16], "little")   # u64 inner size follows the name
        if at + 8 != off:
            raise ValueError("unexpected SLAYER1 wrapper layout")
        prefix[at:at + 8] = len(new_image).to_bytes(8, "little")
    return bytes(prefix) + new_image


def fix_chives_json(data: bytes, gone=()) -> bytes:
    """GarlicTransfer's decrypt writes directory ownership paths like "sce_sys/", but its own encrypt validator
    rejects a trailing slash ("invalid chives.json ownership"). Drop it; everything else stays byte-identical.
    gone: file paths (relative to the save folder) that are no longer sent; their ownership lines are removed."""
    import re
    fixed = re.sub(rb'("path"\s*:\s*"[^"]*?)/+(")', rb"\1\2", data)
    for p in gone:
        line = rb'\s*\{\s*"path"\s*:\s*"' + re.escape(p.encode()) + rb'"[^{}]*\}\s*,?'
        fixed = re.sub(line, b"", fixed, count=1)
    fixed = re.sub(rb',(\s*\])', rb"\1", fixed)                  # a removed last entry leaves a trailing comma
    meta = json.loads(fixed)
    left = {o.get("path") for o in meta.get("ownership") or []}
    if any(p in left for p in gone):
        raise ValueError("couldn't remove %s from chives.json" % ", ".join(sorted(gone)))
    return fixed


def chives_target(raw: bytes):
    """Name of the console file a SLAYER1 chives.dat holds the original of (e.g. "memory.dat"), or None."""
    if raw[:8] != b"SLAYER1\0":
        return None
    n = int.from_bytes(raw[12:16], "little")
    return raw[16:16 + n].split(b"\0", 1)[0].decode("ascii", "replace") or None


def _read_source(path):
    """-> {relative path: bytes} for every file in the ZIP / folder."""
    files = {}
    if os.path.isdir(path):
        for root, dirs, names in os.walk(path):
            dirs[:] = [x for x in dirs if x != "_edited"]            # our own edited copies next to a cloud download
            for n in names:
                full = os.path.join(root, n)
                with open(full, "rb") as f:
                    files[os.path.relpath(full, path).replace("\\", "/")] = f.read()
    else:
        with zipfile.ZipFile(path) as z:
            for i in z.infolist():
                if i.is_dir():
                    continue
                name = i.filename.replace("\\", "/")
                if name.startswith("/") or ".." in name.split("/"):
                    raise ValueError("unsafe path in ZIP: %s" % name)
                if i.file_size > 256 * 1024 * 1024:
                    raise ValueError("ZIP member too large")
                files[name] = z.read(i)
    return files


class Session:
    def __init__(self, path, slot=None, overlay=None):
        """overlay: folder whose files replace the same-named ones (continue from an earlier edit)."""
        self.path = os.path.abspath(path)
        from . import pcport
        self.pcport = pcport.resolve(self.path) if os.path.isdir(self.path) else None   # the Xbox-version PC port
        self.files = dict(self.pcport["files"]) if self.pcport else _read_source(self.path)
        for name, data in (_read_source(overlay) if overlay else {}).items():
            if name in self.files:
                self.files[name] = data
        self.sarc_name = self.chives_name = None
        self.platform = "ps5"
        self.xbox_header_name = None
        self.xbox_slots = self._xbox_slots()
        if self.xbox_slots:
            self.platform = "pc" if self.pcport else "xbox"
            pick = next((x for x in self.xbox_slots if x["slot"] == slot), None) if slot else None
            pick = pick or max(self.xbox_slots, key=lambda x: x["ts"])          # newest by default
            self.slot = pick["slot"]
            self.sarc_name, self.xbox_header_name = pick["data"], pick["header"]
        for name, data in ([] if self.xbox_slots else self.files.items()):
            base = name.rsplit("/", 1)[-1]
            if "/sce_sys/" in "/" + name or base.startswith("sce_sys"):
                continue
            if base == "chives.dat":
                self.chives_name = name
            elif data[:4] in (b"JSAV", b"ASAV"):   # SARCxxxx manual saves, memory.dat etc. for the autosave
                if self.sarc_name is None or base.startswith("SARC"):
                    self.sarc_name = name
        if not self.sarc_name and not self.chives_name:
            names = ", ".join(sorted(self.files)[:12])
            raise ValueError("no GTA VI game file (ASAV/JSAV) found here. Files: %s" % names)
        # Two GarlicSaves decrypt layouts exist (its volunteer workers run different versions):
        #   old: game file decoded to JSAV + chives.dat (SLAYER1 wrapper holding the original ASAV)
        #   new: the console's own files as they are, game file in native ASAV, no chives.dat
        # chives.dat is never a console file. Next to an ASAV game file it is a stale leftover (an earlier upload
        # packed it into the save), so the ASAV file is the truth and chives.dat is dropped on export.
        self.stray = []
        if self.chives_name and self.sarc_name and self.files[self.sarc_name][:4] == b"ASAV":
            self.stray.append(self.chives_name)
            self.chives_name = None
        self.integrity = {}
        self.header = None
        self.image_off = None
        body = None
        if self.chives_name:
            raw = self.files[self.chives_name]
            self.image_off = asav.locate(raw)
            image = raw[self.image_off:]
            self.integrity = asav.verify(image)
            d = asav.decode(image)
            self.header = d.header
            body = d.jsav
        if self.platform in ("xbox", "pc"):
            from . import xbox
            s = self.files[self.sarc_name]
            self.integrity = asav.verify(s)
            self.integrity.update(xbox.verify(self.files[self.xbox_header_name], s))
            d = asav.decode(s)
            self.header, body = d.header, d.jsav
        elif self.sarc_name:
            s = self.files[self.sarc_name]
            if s[:4] == b"ASAV" and body is None:
                self.integrity = asav.verify(s)
                self.header = asav.decode(s).header
            sbody = asav.decode(s).jsav if s[:4] == b"ASAV" else s
            if body is not None and sbody != body:
                self.integrity["sarc_matches_chives"] = False
            elif body is not None:
                self.integrity["sarc_matches_chives"] = True
            body = sbody if body is None else body
        self.doc = jsav.parse(body, deep=True)
        self.orig = {b.index: self.doc.block_bytes(b) for b in self.doc.blocks}
        self.cur = dict(self.orig)
        self._tok = {}
        self._orig_tok = {}
        self.grafted = None
        self._before_graft = None

    # ------------------------------------------------------------------ replace game data (docs/17)
    def graft(self, donor_jsav, about):
        """Replace the whole game data with a donor's JSAV (checked by transfer.read_donor). The receiver's container and
        ASAV header stay; export re-encodes onto them and checks the result (_check_graft)."""
        if self.platform != "ps5" or self.header is None:
            raise ValueError("game data can only be replaced in a sealed PS5 save")
        doc = jsav.parse(donor_jsav, deep=True)
        if self._before_graft is None:
            self._before_graft = (self.doc, self.orig, self.cur)
        self.doc = doc
        self.orig = {b.index: doc.block_bytes(b) for b in doc.blocks}
        self.cur = dict(self.orig)
        self._tok, self._orig_tok = {}, {}
        self.grafted = dict(about, receiver_title=self.header.title)

    def _undo_graft(self):
        self.doc, self.orig, self.cur = self._before_graft
        self.cur = dict(self.orig)
        self._tok, self._orig_tok = {}, {}
        self.grafted = self._before_graft = None

    def _check_graft(self, new_files, body):
        """The export of a replaced save must be exactly the donor's game data in the receiver's own container."""
        game = new_files.get(self.sarc_name)
        if game is None or game[:4] != b"ASAV":
            raise RuntimeError("the rebuilt game file is missing")
        checks = asav.verify(game)
        if not all(checks.get(k) is True for k in ("header_checksum", "stored_end_in_range", "trailer")):
            raise RuntimeError("the rebuilt game file doesn't verify: %s" % checks)
        if asav.decode(game).jsav != body:
            raise RuntimeError("the rebuilt game file doesn't hold the donor's game data")
        tpl = self.files[self.chives_name][self.image_off:] if self.chives_name else self.files[self.sarc_name]
        h, th = asav.Header.parse(game), asav.Header.parse(tpl)
        room = min(len(tpl), AUTOSAVE_MAX) if is_ps5_autosave(self.sarc_name) else len(tpl)
        if h.stored_end > room or len(game) > len(tpl):
            raise RuntimeError("the donor's game data doesn't fit this save slot (%d bytes, the slot holds %d). "
                               "Use a manual save slot, which is larger." % (h.stored_end, room))
        if (h.slot, h.kind, h.version, h.title) != (th.slot, th.kind, th.version, th.title):
            raise RuntimeError("the rebuilt header isn't this save's own")
        for name, data in self.files.items():
            if "sce_sys/" in name and new_files.get(name) != data:
                raise RuntimeError("%s would change; refusing" % name)
        return {"identical_game_data": True, "seal": True, "fits": True, "own_header": True, "own_container": True}

    def _xbox_slots(self):
        """XBsync layout: <slot>/Save Game Data (+ Save Game Header). Story slots only (SARCxxxx)."""
        from . import xbox
        out = []
        for name, data in self.files.items():
            parts = name.split("/")
            if parts[-1] != xbox.DATA_NAME or len(parts) < 2 or not parts[-2].upper().startswith("SARC"):
                continue
            hname = "/".join(parts[:-1] + [xbox.HEADER_NAME])
            if hname not in self.files or data[:4] != b"ASAV":
                continue
            try:
                h = asav.Header.parse(data)
                saved = datetime.fromtimestamp(h.timestamp, timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
            except (ValueError, OverflowError, OSError, struct.error):
                continue
            out.append({"slot": parts[-2], "data": name, "header": hname, "title": h.title, "ts": h.timestamp,
                        "saved": saved,
                        "autosave": parts[-2].upper() == "SARC0015" or h.title.startswith("(Autosave)")})
        return sorted(out, key=lambda x: x["slot"])

    # ------------------------------------------------------------------ info
    def info(self):
        h = self.header
        hdr = None
        if h:
            hdr = {"title": h.title, "slot": h.slot, "version": h.version,
                   "saved": datetime.fromtimestamp(h.timestamp, timezone.utc).strftime("%Y-%m-%d %H:%M UTC") if h.timestamp < 1 << 40 else str(h.timestamp)}
        mv = None
        try:
            mv = json.loads(self.orig[0])
            mv = next(iter(next(iter(mv.values())).values())).get("$0x2d2c7d8c")
        except Exception:  # noqa: BLE001
            pass
        return {"path": self.path, "sarc": self.sarc_name, "chives": self.chives_name, "header": hdr,
                "graft": {k: v for k, v in self.grafted.items() if k != "path"} if self.grafted else None,
                "platform": self.platform, "slot": getattr(self, "slot", None),
                "pcVersion": self.pcport["versions"][self.slot][1] if self.pcport and self.slot in self.pcport["versions"] else None,
                "slots": [{k: v for k, v in x.items() if k in ("slot", "title", "saved", "autosave")} for x in self.xbox_slots],
                "integrity": self.integrity, "build": mv,
                "sections": [{"i": b.index, "name": b.name, "group": b.group, "size": len(self.cur[b.index]),
                              "changed": self.cur[b.index] != self.orig[b.index]} for b in self.doc.blocks]}

    # ------------------------------------------------------------------ tokens
    def tok(self, i):
        if i not in self._tok:
            self._tok[i] = tokenize(self.cur[i])
        return self._tok[i]

    def orig_tok(self, i):
        if i not in self._orig_tok:
            self._orig_tok[i] = tokenize(self.orig[i])[1]
        return self._orig_tok[i]

    def section(self, i):
        tree, scalars = self.tok(i)
        changed = []
        if len(scalars) == len(self.orig_tok(i)):
            o = self.orig_tok(i)
            cb, ob = self.cur[i], self.orig[i]
            changed = [s.id for s, t in zip(scalars, o) if cb[s.start:s.end] != ob[t.start:t.end]]
        return {"i": i, "name": section_name(self.doc.blocks[i].hash), "tree": tree, "changed": changed}

    # ------------------------------------------------------------------ edits
    def edit(self, i, sid, value):
        _, scalars = self.tok(i)
        s = scalars[sid]
        old = self.cur[i][s.start:s.end].decode("utf-8")
        new = format_value(s.kind, old, value)
        self.cur[i] = self.cur[i][:s.start] + new.encode("utf-8") + self.cur[i][s.end:]
        self._tok.pop(i, None)
        return {"raw": new}

    def set_raw(self, i, text):
        raw = text.encode("utf-8")
        json.loads(raw)
        self.cur[i] = raw
        self._tok.pop(i, None)

    def revert(self, i=None):
        if i is None and self.grafted:
            self._undo_graft()
            return
        for k in ([i] if i is not None else list(self.cur)):
            self.cur[k] = self.orig[k]
            self._tok.pop(k, None)

    def changes(self):
        out = []
        if self.grafted:
            g = self.grafted
            out.append({"i": -1, "section": "Whole save", "path": [], "old": g["receiver_title"],
                        "new": "game data from “%s” (%s %s)" % (g["title"], g["platform"].upper(), g["slot"])})
        for b in self.doc.blocks:
            i = b.index
            if self.cur[i] == self.orig[i]:
                continue
            _, cs = self.tok(i)
            os_ = self.orig_tok(i)
            if len(cs) != len(os_):
                out.append({"i": i, "section": b.name, "path": [], "old": "(raw edit)", "new": "(raw edit)"})
                continue
            for s, t in zip(cs, os_):
                nv, ov = self.cur[i][s.start:s.end], self.orig[i][t.start:t.end]
                if nv != ov:
                    out.append({"i": i, "id": s.id, "section": b.name, "path": list(s.path),
                                "old": ov.decode("utf-8"), "new": nv.decode("utf-8")})
        return out

    # ------------------------------------------------------------------ search
    def search(self, q, limit=400):
        q = q.strip()
        if not q:
            return []
        num = None
        try:
            num = float(q.replace(",", ""))
        except ValueError:
            pass
        ql = q.lower()
        hits = []
        for b in self.doc.blocks:
            i = b.index
            _, scalars = self.tok(i)
            data = self.cur[i]
            for s in scalars:
                raw = data[s.start:s.end]
                ok = False
                if num is not None and s.kind == "n":
                    try:
                        ok = abs(float(raw) - num) < 1e-6 * max(1.0, abs(num))
                    except ValueError:
                        pass
                elif num is None:
                    ok = (s.kind == "s" and ql in raw.decode("utf-8", "replace").lower()) or \
                         any(isinstance(p, str) and ql in p.lower() for p in s.path[-1:])
                if ok:
                    hits.append({"i": i, "section": b.name, "id": s.id, "path": list(s.path), "value": raw.decode("utf-8")})
                    if len(hits) >= limit:
                        return hits
        return hits

    # ------------------------------------------------------------------ export
    def build_body(self):
        changes = {i: v for i, v in self.cur.items() if v != self.orig[i]}
        body = jsav.replace_blocks(self.doc, changes) if changes else self.doc.data
        return body, len(changes) + (1 if self.grafted else 0)

    def export(self, out_dir):
        body, n = self.build_body()
        new_files = dict(self.files)
        if self.platform in ("xbox", "pc"):
            return self._export_xbox(out_dir, body, n, new_files)
        # Write back only what the console itself holds: the game file in its native ASAV form. chives.dat is a
        # decrypt helper; sending it back packs it into the console save as an extra file (seen 2026-11-30).
        drop = set(self.stray)
        if self.chives_name:                                   # old layout: re-encode onto the original ASAV
            raw = self.files[self.chives_name]
            image = raw[self.image_off:]
            new_image = image if n == 0 else asav.encode(body, image)
            if asav.decode(new_image).jsav != body:
                raise RuntimeError("rebuilt save does not decode back to the edited save")
            inner = chives_target(raw)
            if not self.sarc_name and not inner:
                raise RuntimeError("can't tell which game file chives.dat belongs to")
            target = self.sarc_name or self.chives_name.rsplit("/", 1)[0] + "/" + inner
            new_files[target] = new_image
            self.sarc_name = self.sarc_name or target
            drop.add(self.chives_name)
        elif self.sarc_name:
            if self.files[self.sarc_name][:4] == b"ASAV":
                old = self.files[self.sarc_name]
                new_files[self.sarc_name] = asav.encode(body, old) if n else old
            else:
                new_files[self.sarc_name] = body
        for name in drop:
            new_files.pop(name, None)
        for name in list(new_files):
            if name.rsplit("/", 1)[-1] == "chives.json":
                root = name.rsplit("/", 1)[0] + "/" if "/" in name else ""
                gone = {x[len(root):] for x in drop if x.startswith(root)}
                new_files[name] = fix_chives_json(new_files[name], gone)
        # verify the written SARC as well
        s = new_files.get(self.sarc_name)
        if s is not None:
            jsav.parse(asav.decode(s).jsav if s[:4] == b"ASAV" else s, deep=True)
            if n and s[:4] == b"ASAV" and is_ps5_autosave(self.sarc_name):
                end = asav.Header.parse(s).stored_end
                if end > AUTOSAVE_MAX:
                    raise RuntimeError("These edits make the Autosave too big for the PS5 (%s bytes; it holds at most %s). "
                                       "Add less at once, or make the edits on a manual save, which is larger."
                                       % (f"{end:,}", f"{AUTOSAVE_MAX:,}"))
        graft_checks = self._check_graft(new_files, body) if self.grafted else None
        os.makedirs(out_dir, exist_ok=True)
        stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
        zpath = os.path.join(out_dir, "edited-decrypted-%s.zip" % stamp)
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
            for name in sorted(new_files):
                z.writestr(name, new_files[name])
        with open(zpath, "wb") as f:
            f.write(buf.getvalue())
        folder = os.path.join(out_dir, "edited-decrypted-%s" % stamp)
        for name, data in new_files.items():
            p = os.path.join(folder, *name.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as f:
                f.write(data)
        changelog = os.path.join(folder, "CHANGES.txt")
        with open(changelog, "w", encoding="utf-8") as f:
            for c in self.changes():
                f.write("%s %s: %s -> %s\n" % (c["section"], "/".join(map(str, c["path"])), c["old"], c["new"]))
        return {"zip": zpath, "folder": folder, "sections_changed": n, "graft_checks": graft_checks}

    def _export_xbox(self, out_dir, body, n, new_files):
        from . import xbox
        old = self.files[self.sarc_name]
        data = asav.encode(body, old, keep_capacity=False) if n else old       # Xbox blobs are exactly stored_end long
        if asav.decode(data).jsav != body:
            raise RuntimeError("rebuilt Xbox save does not decode back to the edited save")
        header = xbox.rebuild_header(self.files[self.xbox_header_name], data) if n else self.files[self.xbox_header_name]
        if not all(xbox.verify(header, data).values()):
            raise RuntimeError("rebuilt Xbox header failed its own checks")
        new_files[self.sarc_name], new_files[self.xbox_header_name] = data, header
        os.makedirs(out_dir, exist_ok=True)
        stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
        zpath = os.path.join(out_dir, "%s-%s-edited-%s.zip" % (self.platform, self.slot, stamp))
        with zipfile.ZipFile(zpath, "w", zipfile.ZIP_DEFLATED) as z:
            for name in sorted(new_files):
                z.writestr(name, new_files[name])
        folder = os.path.join(out_dir, "%s-%s-edited-%s" % (self.platform, self.slot, stamp))
        for name, d in new_files.items():
            p = os.path.join(folder, *name.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as f:
                f.write(d)
        with open(os.path.join(folder, "CHANGES.txt"), "w", encoding="utf-8") as f:
            for c in self.changes():
                f.write("%s %s: %s -> %s\n" % (c["section"], "/".join(map(str, c["path"])), c["old"], c["new"]))
        return {"zip": zpath, "folder": folder, "sections_changed": n, "platform": self.platform, "slot": self.slot,
                "data": data, "header": header}
