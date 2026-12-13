"""GTA VI ASAV crypto primitives.

Body cipher : AES-256-CTR, one fixed key + fixed 128-bit big-endian initial counter,
              a single continuous keystream over the PKCS#7-padded LZ4 block.
Trailer     : HMAC-SHA256 over header||ciphertext. The HMAC key itself is unknown;
              the game ships the two SHA-256 midstates (after the ipad / opad block),
              so we resume SHA-256 from those states (processed length = 64 bytes).
Header sum  : Jenkins one-at-a-time over the 0x170-byte header (signed bytes),
              seed 0x4BF672ED, checksum field 0x160..0x164 zeroed.

Constants are the publicly documented values (alfizari/GTA-6-Save-decrypt); they are
consistent with the white-box/encoded structure reconstructed by Twiggy4K/gta-vi-save-tools
(14 AES rounds = AES-256 schedule, CTR on a fixed counter, SHA-256 continuation at 64 bytes).
"""
from __future__ import annotations

import struct

SAVE_KEY = bytes.fromhex("76a15074d1daeea87a1d19efac61e8bab3cce5a19658c5f5cb998d2261919eb2")
INITIAL_COUNTER = bytes.fromhex("6370edc3c58aa56eaac4550b68556e06")

HMAC_INNER_STATE = (0x4710EAAA, 0x037CCC2C, 0x6F0951E4, 0xF47E5CAB,
                    0x4336B48A, 0xD406CCBD, 0xFFB06142, 0x3AB12B69)
HMAC_OUTER_STATE = (0x249F1D72, 0x38AF7FB4, 0xFB751A8B, 0x18CC9974,
                    0x1983CA88, 0x9600194A, 0x1F423665, 0x81B17751)

HEADER_SEED = 0x4BF672ED

# ---------------------------------------------------------------- AES-256-CTR

def aes_ctr(data: bytes, key: bytes = SAVE_KEY, counter: bytes = INITIAL_COUNTER) -> bytes:
    """Encrypt == decrypt. Full 128-bit big-endian counter increment (what `cryptography` does)."""
    try:
        from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
    except ImportError as e:  # pragma: no cover
        raise RuntimeError("pip install cryptography") from e
    c = Cipher(algorithms.AES(key), modes.CTR(counter)).encryptor()
    return c.update(bytes(data)) + c.finalize()

# ---------------------------------------------------------------- SHA-256 resume

_K = (
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
)
SHA256_IV = (0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
             0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19)
_M = 0xFFFFFFFF


def _compress(state, block: bytes, _K=_K):
    w = list(struct.unpack(">16I", block))
    for i in range(16, 64):
        x = w[i - 15]; y = w[i - 2]
        s0 = ((x >> 7) | (x << 25)) ^ ((x >> 18) | (x << 14)) ^ (x >> 3)
        s1 = ((y >> 17) | (y << 15)) ^ ((y >> 19) | (y << 13)) ^ (y >> 10)
        w.append((w[i - 16] + s0 + w[i - 7] + s1) & _M)
    a, b, c, d, e, f, g, h = state
    for i in range(64):
        S1 = (((e >> 6) | (e << 26)) ^ ((e >> 11) | (e << 21)) ^ ((e >> 25) | (e << 7))) & _M
        t1 = (h + S1 + ((e & f) ^ (~e & g)) + _K[i] + w[i]) & _M
        S0 = (((a >> 2) | (a << 30)) ^ ((a >> 13) | (a << 19)) ^ ((a >> 22) | (a << 10))) & _M
        t2 = (S0 + ((a & b) ^ (a & c) ^ (b & c))) & _M
        h = g; g = f; f = e; e = (d + t1) & _M
        d = c; c = b; b = a; a = (t1 + t2) & _M
    return ((state[0] + a) & _M, (state[1] + b) & _M, (state[2] + c) & _M, (state[3] + d) & _M,
            (state[4] + e) & _M, (state[5] + f) & _M, (state[6] + g) & _M, (state[7] + h) & _M)


def sha256_resume(state, data: bytes, processed: int = 64) -> bytes:
    """SHA-256 of (<processed bytes already absorbed into `state`> || data)."""
    if processed % 64:
        raise ValueError("processed length must be block aligned")
    bits = (processed + len(data)) * 8
    pad = b"\x80" + b"\x00" * ((55 - len(data)) % 64) + struct.pack(">Q", bits)
    msg = memoryview(bytes(data) + pad)
    st = tuple(state)
    for off in range(0, len(msg), 64):
        st = _compress(st, msg[off:off + 64].tobytes())
    return struct.pack(">8I", *st)


def hmac_midstates(key: bytes):
    """For tests: the (inner, outer) midstates a real HMAC key would produce."""
    import hashlib
    if len(key) > 64:
        key = hashlib.sha256(key).digest()
    key = key.ljust(64, b"\0")
    inner = _compress(SHA256_IV, bytes(b ^ 0x36 for b in key))
    outer = _compress(SHA256_IV, bytes(b ^ 0x5C for b in key))
    return inner, outer


def trailer(covered: bytes, inner=HMAC_INNER_STATE, outer=HMAC_OUTER_STATE) -> bytes:
    return sha256_resume(outer, sha256_resume(inner, covered))

# ---------------------------------------------------------------- header checksum

def joaat(data: bytes, seed: int = 0, signed: bool = False) -> int:
    h = seed & _M
    for c in data:
        if signed and c > 127:
            c -= 256
        h = (h + c) & _M
        h = (h + (h << 10)) & _M
        h ^= h >> 6
    h = (h + (h << 3)) & _M
    h ^= h >> 11
    return (h + (h << 15)) & _M


def header_checksum(header: bytes) -> int:
    hdr = bytearray(header[:0x170])
    hdr[0x160:0x164] = b"\0\0\0\0"
    return joaat(hdr, HEADER_SEED, signed=True)
