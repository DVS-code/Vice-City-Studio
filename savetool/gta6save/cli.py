"""gta6save - GTA VI story-save (ASAV/JSAV) codec.

  info     FILE                    header, integrity, sections
  decode   FILE OUT.jsav           ASAV -> JSAV body
  encode   JSAV TEMPLATE OUT       JSAV + original ASAV (for header metadata) -> ASAV
  unpack   FILE DIR                ASAV/JSAV -> DIR/sections/*.json + manifest (edit these)
  pack     DIR OUT                 DIR -> rebuilt ASAV (verified by re-decoding)
  reseal   FILE OUT                recompute header checksum + trailer only
  verify   FILE                    integrity checks, exit 1 on failure
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from datetime import datetime, timezone

from . import asav, jsav

SAFE = "".join(c for c in map(chr, range(32, 127)) if c.isalnum() or c in "_-")


def _read_any(path):
    data = open(path, "rb").read()
    if data[:4] == b"JSAV":
        return data, None, None
    off = asav.locate(data)
    return data, off, data[off:]


def _sha(b):
    return hashlib.sha256(b).hexdigest()[:16]


def cmd_info(a):
    data, off, image = _read_any(a.file)
    if image is None:
        body = data
        print("JSAV body (already decoded), %d bytes" % len(data))
    else:
        h = asav.Header.parse(image)
        print("ASAV @ file offset %d" % off)
        print("  version %d  kind %d  mode %d  flags 0x%x  header 0x%x" % (h.version, h.kind, h.mode, h.flags, h.header_size))
        print("  packed %d  decoded %d  stored end %d  file %d" % (h.packed_end - 0x170, h.decoded_end - 0x170, h.stored_end, len(image)))
        try:
            ts = datetime.fromtimestamp(h.timestamp, timezone.utc).isoformat() if h.timestamp < 1 << 40 else str(h.timestamp)
        except (OverflowError, OSError, ValueError):
            ts = str(h.timestamp)
        print("  timestamp %s  title %r  slot %r" % (ts, h.title, h.slot))
        for k, v in asav.verify(image).items():
            print("  %-20s %s" % (k, "OK" if v else "FAIL"))
        d = asav.decode(image, strict=not a.force)
        body = d.jsav
        if h.mode == asav.MODE_RAW:
            kind = "JSON text" if body[:1] == b"{" else "binary"
            print("raw body (mode 1, %s), %d bytes" % (kind, len(body)))
            return
    doc = jsav.parse(body, deep=True)
    print("JSAV v3: %d code + %d script blocks, json %d bytes" % (doc.codes, doc.scripts, doc.json_end - doc.json_start))
    if a.sections:
        for b in doc.blocks:
            print("  %3d %-6s %-28s %8d bytes" % (b.index, b.group, b.name, b.size))


def cmd_decode(a):
    data, off, image = _read_any(a.file)
    if image is None:
        sys.exit("already JSAV")
    d = asav.decode(image, strict=not a.force)
    if d.header.mode != asav.MODE_RAW:
        jsav.parse(d.jsav, deep=True)
    open(a.out, "wb").write(d.jsav)
    print("wrote %s (%d bytes)" % (a.out, len(d.jsav)))


def _write_image(out_path, original_file, off, new_image):
    """Put the rebuilt ASAV back into the same wrapper it came from (e.g. chives.dat)."""
    if off:
        prefix = bytearray(original_file[:off])
        # GarlicSaves chives.dat: 'SLAYER1\0', u32 1, u32 8, name[8], u64 inner ASAV size
        if prefix[:8] == b"SLAYER1\0":
            at = 16 + int.from_bytes(prefix[12:16], "little")
            prefix[at:at + 8] = len(new_image).to_bytes(8, "little")
        open(out_path, "wb").write(bytes(prefix) + new_image)
    else:
        open(out_path, "wb").write(new_image)


def _check_rebuilt(image, expect_jsav):
    d = asav.decode(image, strict=True)
    if d.jsav != expect_jsav:
        raise SystemExit("rebuilt image does not decode back to the intended body")


def cmd_encode(a):
    body = open(a.jsav, "rb").read()
    jsav.parse(body, deep=True)
    data, off, image = _read_any(a.template)
    if image is None:
        sys.exit("template must be the original ASAV save")
    new = asav.encode(body, image)
    _check_rebuilt(new, body)
    _write_image(a.out, data, off, new)
    print("wrote %s (verified: header checksum, HMAC trailer, decode == input)" % a.out)


def cmd_unpack(a):
    data, off, image = _read_any(a.file)
    body = asav.decode(image, strict=not a.force).jsav if image is not None else data
    doc = jsav.parse(body, deep=True)
    sec = os.path.join(a.dir, "sections")
    os.makedirs(sec, exist_ok=True)
    open(os.path.join(a.dir, "original.jsav"), "wb").write(body)
    if image is not None:
        open(os.path.join(a.dir, "original.bin"), "wb").write(data)
    man = {"source": os.path.basename(a.file), "asav_offset": off, "blocks": []}
    for b in doc.blocks:
        name = "".join(c if c in SAFE else "_" for c in b.name)
        fn = "%03d_%s_%s.json" % (b.index, b.group, name)
        raw = doc.block_bytes(b)
        if a.pretty:
            raw = json.dumps(json.loads(raw), indent=1, ensure_ascii=False).encode()
        open(os.path.join(sec, fn), "wb").write(raw)
        man["blocks"].append({"index": b.index, "name": b.name, "file": fn, "sha": _sha(doc.block_bytes(b)), "pretty": a.pretty})
    json.dump(man, open(os.path.join(a.dir, "manifest.json"), "w"), indent=1)
    print("unpacked %d sections to %s" % (len(doc.blocks), sec))


def _compact(raw):
    # Compact re-serialisation only for files the user pretty-printed; ints stay exact (Python bigints).
    return json.dumps(json.loads(raw), separators=(",", ":"), ensure_ascii=False).encode()


def cmd_pack(a):
    man = json.load(open(os.path.join(a.dir, "manifest.json")))
    body = open(os.path.join(a.dir, "original.jsav"), "rb").read()
    doc = jsav.parse(body, deep=True)
    changes = {}
    for m in man["blocks"]:
        raw = open(os.path.join(a.dir, "sections", m["file"]), "rb").read()
        orig = doc.block_bytes(doc.blocks[m["index"]])
        if m.get("pretty"):
            if json.loads(raw) == json.loads(orig):
                continue
            raw = _compact(raw)
        if raw != orig:
            changes[m["index"]] = raw
            print("  changed: %s" % m["name"])
    new_body = jsav.replace_blocks(doc, changes) if changes else body
    if not changes:
        print("  no changes")
    orig_path = os.path.join(a.dir, "original.bin")
    if not os.path.exists(orig_path):
        open(a.out, "wb").write(new_body)
        print("wrote JSAV %s" % a.out)
        return
    data = open(orig_path, "rb").read()
    off = man["asav_offset"]
    image = data[off:]
    new = image if not changes else asav.encode(new_body, image)
    _check_rebuilt(new, new_body)
    _write_image(a.out, data, off, new)
    if a.jsav_out:
        open(a.jsav_out, "wb").write(new_body)
        print("wrote matching JSAV %s" % a.jsav_out)
    print("wrote %s (%d section(s) changed, verified)" % (a.out, len(changes)))


def cmd_reseal(a):
    data, off, image = _read_any(a.file)
    _write_image(a.out, data, off, asav.reseal(image))
    print("wrote %s" % a.out)


def cmd_verify(a):
    data, off, image = _read_any(a.file)
    if image is None:
        jsav.parse(data, deep=True); print("JSAV structure OK"); return
    r = asav.verify(image)
    ok = all(v for k, v in r.items() if k != "trailer_reversed")
    try:
        d = asav.decode(image)
        jsav.parse(d.jsav, deep=True)
        r["decode+jsav"] = True
    except Exception as e:  # noqa: BLE001
        r["decode+jsav"] = False; ok = False
        print("decode error:", e)
    for k, v in r.items():
        print("%-20s %s" % (k, "OK" if v else "FAIL"))
    sys.exit(0 if ok else 1)


# The only modules ps5link starts. Workers run without the licence check: the app that starts them has passed it.
WORKERS = ("poc.dt_pair", "poc.dt_backend", "poc.dt_metadata", "poc.dt_source")


def run_worker(module, args):
    """Hidden entry used by ps5link: run a vendored PS5 Data Transfer module as its own process."""
    import runpy
    from .paths import VENDOR
    if module not in WORKERS:
        sys.exit("unknown worker")
    sys.path.insert(0, VENDOR)
    sys.argv = [module] + list(args)
    runpy.run_module(module, run_name="__main__", alter_sys=True)


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if argv and argv[0] == "worker":
        return run_worker(argv[1], argv[2:])
    from . import paths
    if paths.FROZEN:
        from . import licence
        licence.require()
    if not argv:   # double-clicked exe: open the app
        from .gui import run
        return run(None)
    p = argparse.ArgumentParser(prog="gta6save", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--force", action="store_true", help="decode even if integrity checks fail")
    s = p.add_subparsers(dest="cmd", required=True)
    x = s.add_parser("info"); x.add_argument("file"); x.add_argument("-s", "--sections", action="store_true"); x.set_defaults(f=cmd_info)
    x = s.add_parser("decode"); x.add_argument("file"); x.add_argument("out"); x.set_defaults(f=cmd_decode)
    x = s.add_parser("encode"); x.add_argument("jsav"); x.add_argument("template"); x.add_argument("out"); x.set_defaults(f=cmd_encode)
    x = s.add_parser("unpack"); x.add_argument("file"); x.add_argument("dir"); x.add_argument("--pretty", action="store_true", help="indent JSON (repacked compactly)"); x.set_defaults(f=cmd_unpack)
    x = s.add_parser("pack"); x.add_argument("dir"); x.add_argument("out")
    x.add_argument("--jsav-out", help="also write the decoded body (e.g. GarlicSaves SARCxxxx)"); x.set_defaults(f=cmd_pack)
    x = s.add_parser("reseal"); x.add_argument("file"); x.add_argument("out"); x.set_defaults(f=cmd_reseal)
    x = s.add_parser("verify"); x.add_argument("file"); x.set_defaults(f=cmd_verify)
    x = s.add_parser("gui", help="open the editor in your browser"); x.add_argument("file", nargs="?")
    x.add_argument("--port", type=int, default=8765); x.add_argument("--no-browser", action="store_true")
    x.set_defaults(f=lambda a: __import__("gta6save.gui", fromlist=["run"]).run(a.file, a.port, not a.no_browser))
    a = p.parse_args(argv)
    a.f(a)


if __name__ == "__main__":
    main()
