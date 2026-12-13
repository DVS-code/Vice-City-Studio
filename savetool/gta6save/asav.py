"""ASAV container: 0x170-byte header + AES-CTR(PKCS7(LZ4(JSAV))) + 32-byte HMAC trailer.

Header (little-endian):
  0x000  'ASAV'
  0x004  u32 version        (1 = PS5 retail, 2 = Xbox build; same codec)
  0x008  u32 kind           (1 = story save, 2 = profile settings, 3 = player profile)
  0x00C  u32 storage mode   (3 = LZ4 [+AES/HMAC per flags]; 1 = raw body, packed field 0, flags 0)
  0x010  u32 flags          (0x80 encrypted | 0x100 integrity trailer; story saves 0x180)
  0x014  u32 header size    (0x170)
  0x018  u32 0x170 + LZ4 block length (before padding)
  0x01C  u32 0x170 + decoded JSAV length
  0x020  u64 timestamp
  0x028  UTF-16LE title     (0x100 bytes)
  0x128  ASCII slot / container name
  0x160  u32 header checksum (joaat seed 0x4BF672ED, signed bytes, field zeroed)
  0x168  u64 stored end     (= 0x170 + ciphertext + 32 when flags has 0x100)
"""
from __future__ import annotations

import struct
from dataclasses import dataclass

from . import crypto, lz4block

HEADER_SIZE = 0x170
FLAG_ENCRYPTED = 0x80
FLAG_INTEGRITY = 0x100
TRAILER_SIZE = 32
MODE_RAW = 1


class AsavError(ValueError):
    pass


@dataclass
class Header:
    raw: bytes
    version: int
    kind: int
    mode: int
    flags: int
    header_size: int
    packed_end: int
    decoded_end: int
    timestamp: int
    title: str
    slot: str
    checksum: int
    stored_end: int

    @classmethod
    def parse(cls, data: bytes) -> "Header":
        if data[:4] != b"ASAV":
            raise AsavError("not an ASAV file (magic %r)" % bytes(data[:4]))
        if len(data) < HEADER_SIZE:
            raise AsavError("truncated ASAV header (%d bytes)" % len(data))
        version, kind, mode, flags, hsize, packed, decoded = struct.unpack_from("<7I", data, 4)
        ts, = struct.unpack_from("<Q", data, 0x20)
        title = data[0x28:0x128].decode("utf-16le", "replace").split("\0", 1)[0]
        slot = data[0x128:0x160].split(b"\0", 1)[0].decode("ascii", "replace")
        csum, = struct.unpack_from("<I", data, 0x160)
        end, = struct.unpack_from("<Q", data, 0x168)
        return cls(bytes(data[:HEADER_SIZE]), version, kind, mode, flags, hsize, packed, decoded,
                   ts, title, slot, csum, end)

    @property
    def encrypted(self):
        return bool(self.flags & FLAG_ENCRYPTED)

    @property
    def has_trailer(self):
        return bool(self.flags & FLAG_INTEGRITY)


@dataclass
class Decoded:
    header: Header
    jsav: bytes
    packed: bytes
    checks: dict


def locate(data: bytes) -> int:
    """Offset of the ASAV image inside a file (0 for a bare game file, 32 for GarlicSaves chives.dat)."""
    if data[:4] == b"ASAV":
        return 0
    for off in (32, 16, 64):
        if data[off:off + 4] == b"ASAV":
            return off
    i = data.find(b"ASAV")
    if i >= 0 and i < 4096:
        return i
    if data[:4] == b"JSAV":
        raise AsavError("this is already a decoded JSAV body, not ASAV")
    raise AsavError("no ASAV header found (still PS5-encrypted? decrypt the platform container first)")


def verify(data: bytes) -> dict:
    h = Header.parse(data)
    res = {"header_checksum": crypto.header_checksum(data) == h.checksum}
    end = h.stored_end
    res["stored_end_in_range"] = HEADER_SIZE + (TRAILER_SIZE if h.has_trailer else 0) <= end <= len(data)
    if h.has_trailer and res["stored_end_in_range"]:
        tag = crypto.trailer(data[:end - TRAILER_SIZE])
        stored = bytes(data[end - TRAILER_SIZE:end])
        res["trailer"] = tag == stored
        if not res["trailer"]:
            res["trailer_reversed"] = tag[::-1] == stored
    return res


def decode(data: bytes, strict: bool = True) -> Decoded:
    h = Header.parse(data)
    checks = verify(data)
    if strict:
        bad = [k for k, v in checks.items() if v is False and k != "trailer_reversed"]
        if bad:
            raise AsavError("integrity check failed: %s" % ", ".join(bad))
    end = h.stored_end if checks["stored_end_in_range"] else len(data)
    body = data[HEADER_SIZE:end - (TRAILER_SIZE if h.has_trailer else 0)]
    if h.mode == MODE_RAW:              # profile/settings containers: body stored as-is, packed field 0
        raw = bytes(body[:h.decoded_end - HEADER_SIZE])
        return Decoded(h, raw, raw, checks)
    if h.encrypted:
        if len(body) % 16:
            raise AsavError("ciphertext not block aligned")
        padded = crypto.aes_ctr(body)
        pad = padded[-1]
        if not 1 <= pad <= 16 or padded[-pad:] != bytes([pad]) * pad:
            raise AsavError("bad PKCS#7 padding (wrong key or not a story save)")
        packed = padded[:-pad]
    else:
        packed = body[:h.packed_end - HEADER_SIZE]
    if len(packed) + HEADER_SIZE != h.packed_end:
        checks["packed_length"] = False
        if strict:
            raise AsavError("packed length mismatch")
    jsav = lz4block.decompress(packed, h.decoded_end - HEADER_SIZE)
    return Decoded(h, jsav, packed, checks)


def encode(jsav: bytes, template: bytes, keep_capacity: bool = True, packed: bytes | None = None) -> bytes:
    """Rebuild an ASAV image from a JSAV body, reusing the template's header metadata."""
    th = Header.parse(template)
    raw_mode = th.mode == MODE_RAW
    if raw_mode:
        packed = jsav
    elif packed is None:
        packed = lz4block.compress(jsav)
    hdr = bytearray(template[:HEADER_SIZE])
    struct.pack_into("<I", hdr, 0x18, 0 if raw_mode else HEADER_SIZE + len(packed))
    struct.pack_into("<I", hdr, 0x1C, HEADER_SIZE + len(jsav))
    if th.encrypted:
        pad = 16 - len(packed) % 16
        body = crypto.aes_ctr(packed + bytes([pad]) * pad)
    else:
        body = packed
    end = HEADER_SIZE + len(body) + (TRAILER_SIZE if th.has_trailer else 0)
    struct.pack_into("<Q", hdr, 0x168, end)
    struct.pack_into("<I", hdr, 0x160, crypto.header_checksum(hdr))
    size = max(len(template), end) if keep_capacity else end
    out = bytearray(size)               # stale slack beyond stored end is zeroed
    out[:HEADER_SIZE] = hdr
    out[HEADER_SIZE:HEADER_SIZE + len(body)] = body
    if th.has_trailer:
        out[end - TRAILER_SIZE:end] = crypto.trailer(bytes(out[:end - TRAILER_SIZE]))
    return bytes(out)


def reseal(data: bytes) -> bytes:
    """Recompute header checksum + trailer after a raw header edit (e.g. title / version)."""
    h = Header.parse(data)
    out = bytearray(data)
    struct.pack_into("<I", out, 0x160, crypto.header_checksum(out))
    if h.has_trailer:
        end = h.stored_end
        out[end - TRAILER_SIZE:end] = crypto.trailer(bytes(out[:end - TRAILER_SIZE]))
    return bytes(out)
