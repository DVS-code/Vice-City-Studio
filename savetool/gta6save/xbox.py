"""Xbox (GDK connected storage) GTA VI save files, as downloaded by XBsync.

Each save slot is a container folder with two blobs:
  "Save Game Data"    the ASAV file itself (version 2, same AES key / HMAC as PS5), exactly stored_end bytes long
  "Save Game Header"  296 bytes:
      0x00 u32 6                    format version
      0x04 u32 len(data)
      0x08 u32 sj(data)             joaat, signed bytes, seed 0
      0x0C u32 header hash          sj chained over 0x10-18, 0x24-124, 0x18-1C, 0x1C-20, 0x20-24, 0x08-0C
                                    (each range seeded with the previous result, first seed 0)
      0x10 u64 timestamp            = ASAV header 0x20
      0x18 u32 = ASAV 0x154         (story position; holds on every real header seen)
      0x1C u32 = ASAV 0x18 (0x170 + packed LZ4 size)
      0x20 u32 = ASAV 0x1C (0x170 + decoded size)
      0x24 UTF-16LE title[0x100]    = ASAV 0x28
      0x124 u32 0
Verified on six real Xbox headers (2026-11-29) and nine more, cloud and PC port (2026-12-03). The PC port (darner)
stores the same two blobs as atoms "0" and "1" of a save version (pcport.py).
"""
from __future__ import annotations

import struct

from .crypto import joaat

HEADER_SIZE = 296
DATA_NAME = "Save Game Data"
HEADER_NAME = "Save Game Header"
CHAIN = ((0x10, 0x18), (0x24, 0x124), (0x18, 0x1C), (0x1C, 0x20), (0x20, 0x24), (0x08, 0x0C))


def sj(data: bytes, seed: int = 0) -> int:
    return joaat(data, seed, signed=True)


def header_hash(h: bytes) -> int:
    v = 0
    for a, b in CHAIN:
        v = sj(h[a:b], v)
    return v


def verify(header: bytes, data: bytes) -> dict:
    ok = len(header) == HEADER_SIZE and struct.unpack_from("<I", header, 0)[0] == 6
    size, dh, hh = struct.unpack_from("<III", header, 4) if ok else (None, None, None)
    return {"xbox_header": ok, "xbox_size": ok and size == len(data), "xbox_data_hash": ok and dh == sj(data),
            "xbox_header_hash": ok and hh == header_hash(header)}


def build_header(data: bytes) -> bytes:
    """The Save Game Header for an ASAV data blob, built from that blob alone (as the standalone Save Importer did)."""
    if data[:4] != b"ASAV":
        raise ValueError("not an ASAV data blob")
    h = bytearray(HEADER_SIZE)
    struct.pack_into("<III", h, 0, 6, len(data), sj(data))
    h[0x10:0x18] = data[0x20:0x28]
    h[0x18:0x1C] = data[0x154:0x158]
    h[0x1C:0x24] = data[0x18:0x20]
    h[0x24:0x124] = data[0x28:0x128]
    struct.pack_into("<I", h, 0x0C, header_hash(bytes(h)))
    return bytes(h)


def rebuild_header(old: bytes, data: bytes) -> bytes:
    """New header for an edited data blob. Keeps the version; refreshes everything that follows from the data
    (0x18 too, so a header stays right when the data comes from another save)."""
    if len(old) != HEADER_SIZE:
        raise ValueError("unexpected Xbox header size")
    h = bytearray(old)
    if data[:4] == b"ASAV":
        struct.pack_into("<Q", h, 0x10, struct.unpack_from("<Q", data, 0x20)[0])
        h[0x18:0x1C] = data[0x154:0x158]
        struct.pack_into("<II", h, 0x1C, *struct.unpack_from("<II", data, 0x18))
        h[0x24:0x124] = data[0x28:0x128]
    struct.pack_into("<II", h, 4, len(data), sj(data))
    struct.pack_into("<I", h, 0x0C, header_hash(bytes(h)))
    return bytes(h)
