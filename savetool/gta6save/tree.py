"""Byte-preserving JSON tokenizer: every scalar keeps its exact byte span, so edits never
reformat untouched values (float spellings like 130.000000, big ints, escapes)."""
from __future__ import annotations

import json
import re

WS = b" \t\r\n"
_NUM_END = set(b" \t\r\n,]}")


class Scalar:
    __slots__ = ("id", "start", "end", "kind", "path")

    def __init__(self, id, start, end, kind, path):
        self.id, self.start, self.end, self.kind, self.path = id, start, end, kind, path


def tokenize(b: bytes):
    """Returns (tree, scalars). tree node = [kind, key, payload, id]:
    kind o/a -> payload = children list; n/s/b/z -> payload = raw text, id = scalar index."""
    scalars: list[Scalar] = []
    pos = 0
    n = len(b)

    def ws():
        nonlocal pos
        while pos < n and b[pos] in WS:
            pos += 1

    def string_end(a):
        i = a + 1
        while True:
            c = b[i]
            if c == 92:
                i += 2
                continue
            i += 1
            if c == 34:
                return i

    def value(key, path):
        nonlocal pos
        ws()
        c = b[pos]
        if c == 123:  # {
            pos += 1
            kids = []
            ws()
            if b[pos] == 125:
                pos += 1
                return ["o", key, kids, -1]
            while True:
                ws()
                e = string_end(pos)
                k = json.loads(b[pos:e])
                pos = e
                ws()
                pos += 1  # :
                kids.append(value(k, path + (k,)))
                ws()
                c = b[pos]; pos += 1
                if c == 125:
                    return ["o", key, kids, -1]
        if c == 91:  # [
            pos += 1
            kids = []
            ws()
            if b[pos] == 93:
                pos += 1
                return ["a", key, kids, -1]
            i = 0
            while True:
                kids.append(value(i, path + (i,)))
                i += 1
                ws()
                c = b[pos]; pos += 1
                if c == 93:
                    return ["a", key, kids, -1]
        a = pos
        if c == 34:
            pos = string_end(pos)
            kind = "s"
        else:
            while pos < n and b[pos] not in _NUM_END:
                pos += 1
            tok = b[a:pos]
            kind = "b" if tok in (b"true", b"false") else "z" if tok == b"null" else "n"
        sid = len(scalars)
        scalars.append(Scalar(sid, a, pos, kind, path))
        return [kind, key, b[a:pos].decode("utf-8"), sid]

    tree = value(None, ())
    return tree, scalars


_FLOAT_RE = re.compile(r"^-?\d+\.(\d+)$")


def format_value(kind: str, old_raw: str, new) -> str:
    """Validate a user value against the original scalar and spell it like the original."""
    if kind == "b":
        v = str(new).strip().lower()
        if v not in ("true", "false"):
            raise ValueError("must be true or false")
        return v
    if kind == "s":
        return json.dumps(str(new), ensure_ascii=False)
    if kind == "z":
        if str(new).strip() != "null":
            raise ValueError("null values can only be edited in raw section mode")
        return "null"
    s = str(new).strip()
    m = _FLOAT_RE.match(old_raw)
    if m:  # keep the original fixed decimal count
        f = float(s)
        if f != f or f in (float("inf"), float("-inf")):
            raise ValueError("not a finite number")
        return "%.*f" % (len(m.group(1)), f)
    if re.fullmatch(r"-?\d+", old_raw):
        if not re.fullmatch(r"-?\d+", s):
            raise ValueError("this field is a whole number")
        return str(int(s))
    f = float(s)  # exponent spellings etc.
    return repr(f)
