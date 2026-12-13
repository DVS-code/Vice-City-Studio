"""JSAV v3 body: 16-byte header, (code+script) x 20-byte index, JSON document, zero pad.

  0x00 'JSAV'  0x04 u32 3  0x08 u32 code blocks  0x0C u32 script blocks
  index[i] = <5I: section hash, 1, 0, byte offset, byte size>   (offset into the whole body)
  JSON starts at align16(16 + 20*count):  {"CodeSaveBlocks":[...],"ScriptSaveBlocks":[...]}
  Each index entry spans exactly one block object of that document.
"""
from __future__ import annotations

import json
import struct
from dataclasses import dataclass, field

from .names import section_name


class JsavError(ValueError):
    pass


@dataclass
class Block:
    index: int
    group: str          # 'code' | 'script'
    hash: int
    f1: int
    f2: int
    offset: int
    size: int

    @property
    def name(self):
        return section_name(self.hash)


@dataclass
class Document:
    data: bytes
    codes: int
    scripts: int
    json_start: int
    json_end: int
    blocks: list = field(default_factory=list)

    def block_bytes(self, b: Block) -> bytes:
        return self.data[b.offset:b.offset + b.size]

    def root(self):
        return json.loads(self.data[self.json_start:self.json_end])


def _align16(n):
    return (n + 15) & ~15


def parse(data: bytes, deep: bool = False) -> Document:
    if data[:4] != b"JSAV":
        raise JsavError("not JSAV")
    ver, codes, scripts = struct.unpack_from("<3I", data, 4)
    if ver != 3:
        raise JsavError("unsupported JSAV version %d" % ver)
    count = codes + scripts
    start = _align16(16 + count * 20)
    if count > 10000 or start > len(data):
        raise JsavError("bad index")
    end = len(data)
    while end > start and data[end - 1] == 0:
        end -= 1
    doc = Document(bytes(data), codes, scripts, start, end)
    for i in range(count):
        h, f1, f2, off, size = struct.unpack_from("<5I", data, 16 + i * 20)
        if off < start or off + size > end:
            raise JsavError("block %d out of range" % i)
        doc.blocks.append(Block(i, "code" if i < codes else "script", h, f1, f2, off, size))
    if deep:
        root = doc.root()
        if len(root.get("CodeSaveBlocks", ())) != codes or len(root.get("ScriptSaveBlocks", ())) != scripts:
            raise JsavError("block count mismatch")
        allb = root["CodeSaveBlocks"] + root["ScriptSaveBlocks"]
        for b, v in zip(doc.blocks, allb):
            if json.loads(doc.block_bytes(b)) != v:
                raise JsavError("index/document disagree at block %d" % b.index)
    return doc


def replace_blocks(doc: Document, new: dict[int, bytes]) -> bytes:
    """Splice replacement JSON bytes for given block indices; rewrite index offsets/sizes."""
    for i, raw in new.items():
        json.loads(raw)  # must be valid JSON
    order = sorted(doc.blocks, key=lambda b: b.offset)
    for a, b in zip(order, order[1:]):
        if b.offset < a.offset + a.size:
            raise JsavError("overlapping blocks")
    out = bytearray(doc.data[:doc.json_start])
    pos = doc.json_start
    placed = {}
    for b in order:
        out += doc.data[pos:b.offset]
        raw = new.get(b.index, doc.block_bytes(b))
        placed[b.index] = (len(out), len(raw))
        out += raw
        pos = b.offset + b.size
    out += doc.data[pos:doc.json_end]
    for b in doc.blocks:
        off, size = placed[b.index]
        struct.pack_into("<5I", out, 16 + b.index * 20, b.hash, b.f1, b.f2, off, size)
    out += b"\0" * (_align16(len(out)) - len(out))
    result = bytes(out)
    parse(result, deep=True)
    return result
