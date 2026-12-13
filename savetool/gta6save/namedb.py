"""Runtime name index for hashed IDs in a save.

Nothing is bundled: at startup we read text files from the name-source folders (default: ./names next to the tool and
the reference projects under "GTA6 Mods/ref"), pull out every quoted identifier, joaat-hash it (exact case and lower
case), and keep it only if that hash really occurs in the loaded save. Human labels written as `0xHASH: 'Label'` and
stat labels written as `(0xBASE, 0xQUAL, 0xOWNER): 'Label'` are read too (shown as labels, not verified names).
"""
from __future__ import annotations

import ast
import hashlib
import json
import os
import re

from .crypto import joaat

M32 = 0xFFFFFFFF
TOOL_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_SOURCES = [os.path.join(TOOL_DIR, "names"), os.path.join(os.path.dirname(TOOL_DIR), "ref")]
SKIP_PARTS = ("native-db", "node_modules", ".git", "i18n", "fonts", "art")
EXTS = (".py", ".cjs", ".js", ".json", ".tsv", ".txt", ".csv", ".md")
CACHE = os.path.join(TOOL_DIR, "names", ".candidates-cache.json")

_ID = re.compile(r"""['"`]([A-Za-z_][A-Za-z0-9_.\-]{1,95})['"`]""")
_STR = r"""('(?:[^'\\\n]|\\.)*'|"(?:[^"\\\n]|\\.)*")"""
_LABEL = re.compile(r"0x([0-9a-fA-F]{8})\s*:\s*" + _STR)
_TRIPLE = re.compile(r"\(\s*0x([0-9a-fA-F]{8})\s*,\s*0x([0-9a-fA-F]{8})\s*,\s*0x([0-9a-fA-F]{8})\s*\)\s*:\s*" + _STR)
_TSV_ID = re.compile(r"(?m)^([a-z_][a-z0-9_]{2,95})\t")


def _files(sources):
    for src in sources:
        if not os.path.isdir(src):
            continue
        for root, dirs, names in os.walk(src):
            dirs[:] = [d for d in dirs if not any(p in d.lower() for p in SKIP_PARTS)]
            if any(p in root.lower() for p in ("native-db",)):
                continue
            for n in names:
                if n.lower().endswith(EXTS) and not n.startswith(".candidates"):
                    p = os.path.join(root, n)
                    try:
                        if os.path.getsize(p) <= 8 * 1024 * 1024:
                            yield p
                    except OSError:
                        pass


def _lit(s):
    try:
        v = ast.literal_eval(s)
        return v if isinstance(v, str) else None
    except (ValueError, SyntaxError):
        return None


def _scan(sources):
    """-> (names {hash: name}, labels {hash: label}, triples {"b,q,o": label}) from all source files, cached."""
    files = sorted(_files(sources))
    fp = hashlib.sha1(json.dumps([(f, os.path.getmtime(f), os.path.getsize(f)) for f in files]).encode()).hexdigest()
    try:
        c = json.load(open(CACHE, encoding="utf-8"))
        if c.get("fp") == fp:
            return {int(k): v for k, v in c["names"].items()}, {int(k): v for k, v in c["labels"].items()}, c["triples"]
    except (OSError, ValueError, KeyError):
        pass
    cands, labels, triples = set(), {}, {}
    for f in files:
        try:
            t = open(f, encoding="utf-8", errors="replace").read()
        except OSError:
            continue
        cands.update(m.group(1) for m in _ID.finditer(t))
        cands.update(m.group(1) for m in _TSV_ID.finditer(t))
        for m in _TRIPLE.finditer(t):
            v = _lit(m.group(4))
            if v:
                triples.setdefault("%d,%d,%d" % (int(m.group(1), 16), int(m.group(2), 16), int(m.group(3), 16)), v)
        for m in _LABEL.finditer(t):
            v = _lit(m.group(2))
            if v:
                labels.setdefault(int(m.group(1), 16), v)
    names = {}
    for c in cands:
        for v in {c, c.lower()}:
            names.setdefault(joaat(v.encode()), v)
    try:
        os.makedirs(os.path.dirname(CACHE), exist_ok=True)
        json.dump({"fp": fp, "names": names, "labels": labels, "triples": triples}, open(CACHE, "w", encoding="utf-8"))
    except OSError:
        pass
    return names, labels, triples


_HEX_KEY = re.compile(rb'"\$0x([0-9a-f]{8})"')
_HEX_STR = re.compile(rb'"0x([0-9a-f]{8})"')
_NUM = re.compile(rb'(?<=[\[,:])(-?\d{5,20})(?=[,\]}])')


def save_hashes(blobs):
    hs = set()
    for b in blobs:
        hs.update(int(m, 16) for m in _HEX_KEY.findall(b))
        hs.update(int(m, 16) for m in _HEX_STR.findall(b))
        for m in _NUM.findall(b):
            v = int(m)
            if -(1 << 31) <= v < (1 << 32):
                hs.add(v & M32)
    hs.discard(0)
    return hs


BUNDLED = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "names.json")


def load_bundled():
    """Name data shipped with the exe (built by tools/build_names.py from the credited sources)."""
    try:
        with open(BUNDLED, encoding="utf-8") as f:
            d = json.load(f)
        return ({int(k, 16): v for k, v in d["names"].items()}, {int(k, 16): v for k, v in d["labels"].items()},
                d["triples"])
    except (OSError, ValueError, KeyError):
        return {}, {}, {}


class NameDB:
    def __init__(self, blobs, sources=None):
        names, labels, triples = _scan(sources or DEFAULT_SOURCES)
        b_names, b_labels, b_triples = load_bundled()
        for h, v in b_names.items():
            names.setdefault(h, v)
        for h, v in b_labels.items():
            labels.setdefault(h, v)
        for k, v in b_triples.items():
            triples.setdefault(k, v)
        present = save_hashes(blobs)
        self.names = {h: n for h, n in names.items() if h in present}
        # A label whose text hashes to its own key is a real name too.
        for h, l in labels.items():
            if h in present and h not in self.names and joaat(l.encode()) == h:
                self.names[h] = l
        self.labels = {h: l for h, l in labels.items() if h in present and self.names.get(h) != l}
        self.triples = triples
        self.present = len(present)

    def name(self, h):
        return self.names.get(h & M32)

    def label(self, h):
        return self.labels.get(h & M32)

    def display(self, h):
        h &= M32
        n, l = self.names.get(h), self.labels.get(h)
        if n and l:
            return "%s (%s)" % (l, n)
        return l or n

    def for_ui(self):
        out = {}
        for h in set(self.names) | set(self.labels):
            out["%08x" % h] = self.display(h)
        return out
