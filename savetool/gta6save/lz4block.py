"""Raw LZ4 block codec (no frame header). Uses python-lz4 when installed, else pure Python."""
from __future__ import annotations

try:
    import lz4.block as _lz4
except ImportError:  # pragma: no cover
    _lz4 = None

MIN_MATCH = 4
LAST_LITERALS = 5
MF_LIMIT = 12


def decompress(src: bytes, size: int) -> bytes:
    if _lz4 is not None:
        out = _lz4.decompress(bytes(src), uncompressed_size=size)
        if len(out) != size:
            raise ValueError("LZ4 size mismatch")
        return out
    return decompress_pure(src, size)


def decompress_pure(src: bytes, size: int) -> bytes:
    out = bytearray()
    ip, n = 0, len(src)
    while ip < n:
        token = src[ip]; ip += 1
        lit = token >> 4
        if lit == 15:
            while True:
                b = src[ip]; ip += 1; lit += b
                if b != 255:
                    break
        if ip + lit > n:
            raise ValueError("truncated literals")
        out += src[ip:ip + lit]; ip += lit
        if ip == n:
            break
        off = src[ip] | (src[ip + 1] << 8); ip += 2
        if off == 0 or off > len(out):
            raise ValueError("bad match offset")
        ml = token & 15
        if ml == 15:
            while True:
                b = src[ip]; ip += 1; ml += b
                if b != 255:
                    break
        ml += MIN_MATCH
        start = len(out) - off
        if off >= ml:
            out += out[start:start + ml]
        else:
            for i in range(ml):
                out.append(out[start + i])
        if len(out) > size:
            raise ValueError("output overflow")
    if len(out) != size:
        raise ValueError("LZ4 size mismatch (%d != %d)" % (len(out), size))
    return bytes(out)


def compress(src: bytes) -> bytes:
    if _lz4 is not None:
        return _lz4.compress(bytes(src), mode="high_compression", compression=9, store_size=False)
    return compress_pure(src)


def _put_len(out: bytearray, n: int):
    while n >= 255:
        out.append(255); n -= 255
    out.append(n)


def compress_pure(src: bytes) -> bytes:
    """Greedy hash-chain-free LZ4 block encoder honouring the end-of-block rules."""
    src = bytes(src)
    n = len(src)
    out = bytearray()
    table: dict[bytes, int] = {}
    anchor = ip = 0
    limit = n - MF_LIMIT
    while ip < limit:
        key = src[ip:ip + 4]
        ref = table.get(key)
        table[key] = ip
        if ref is None or ip - ref > 0xFFFF:
            ip += 1
            continue
        ml = 4
        max_ml = n - LAST_LITERALS - ip
        while ml < max_ml and src[ref + ml] == src[ip + ml]:
            ml += 1
        lit = ip - anchor
        tok = (min(lit, 15) << 4) | min(ml - 4, 15)
        out.append(tok)
        if lit >= 15:
            _put_len(out, lit - 15)
        out += src[anchor:ip]
        off = ip - ref
        out += bytes((off & 255, off >> 8))
        if ml - 4 >= 15:
            _put_len(out, ml - 4 - 15)
        ip += ml
        anchor = ip
    lit = n - anchor
    out.append(min(lit, 15) << 4)
    if lit >= 15:
        _put_len(out, lit - 15)
    out += src[anchor:]
    return bytes(out)
