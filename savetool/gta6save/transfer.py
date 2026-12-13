"""Replace game data from another save (docs/17): the donor's whole game file goes into the receiver's OWN container.

Only the whole JSAV moves, byte for byte: story state is spread over ~50 sections, so anything less gives a save the game
never wrote (docs/17 §2). Everything else stays the receiver's: param.sfo (so the save is locked for the account in it),
keystone, icon, the ASAV header (slot name, kind) used as the encode template.

Donor checks (all must pass, else the donor is refused): a sealed ASAV story save (kind 1) whose header checksum, stored
end and HMAC trailer verify; for the old GarlicSaves layout the game file must match its chives.dat copy; Xbox slots
must match their Save Game Header; the body must parse in full and hold the sections every story save has.
Export checks (Session._check_graft): the rebuilt game file decodes to exactly the donor's JSAV, verifies, is no larger
than the receiver's own image, keeps the receiver's slot name, and every sce_sys file is byte-identical to the
receiver's.
"""
from __future__ import annotations

import os

from .session import Session

SEC_REQUIRED = {0xD3F59A5E: "inventory", 0x0635CBD9: "stats", 0x6DF5D2CF: "unlock catalog", 0x7F587594: "unlock catalog"}
SEAL_KEYS = ("header_checksum", "stored_end_in_range", "trailer")
XBOX_KEYS = ("xbox_header", "xbox_size", "xbox_data_hash", "xbox_header_hash")


class TransferError(ValueError):
    pass


def read_donor(path, slot=None):
    """Open and check a donor save. -> {"session", "jsav", "title", "slot", "platform", "build", "checks", "path"}."""
    path = (path or "").strip().strip('"')
    if not path or not os.path.exists(path):
        raise TransferError("Donor save not found: %s" % (path or "(no path)"))
    try:
        d = Session(path, slot)
    except Exception as e:  # noqa: BLE001
        raise TransferError("That donor can't be read as a GTA VI save: %s" % e) from e
    if slot and d.platform in ("xbox", "pc") and d.slot != slot:
        raise TransferError("The donor has no slot %s." % slot)
    h, ig = d.header, d.integrity
    if h is None:
        raise TransferError("The donor has no sealed game file (no ASAV), so its seal can't be checked. Use a decrypted "
                            "save as GarlicSaves gives it, an Xbox download or a PC port save.")
    if h.kind != 1:
        raise TransferError("The donor isn't a story save (kind %d)." % h.kind)
    bad = [k for k in SEAL_KEYS if ig.get(k) is not True]
    if d.platform in ("xbox", "pc"):
        bad += [k for k in XBOX_KEYS if ig.get(k) is not True]
    if bad:
        raise TransferError("The donor's seal doesn't verify (%s). It is damaged or was edited by hand; refusing it."
                            % ", ".join(bad))
    if ig.get("sarc_matches_chives") is False:
        raise TransferError("The donor's game file doesn't match its sealed copy (chives.dat); refusing a mismatched donor.")
    have = {b.hash for b in d.doc.blocks}
    missing = sorted({v for k, v in SEC_REQUIRED.items() if k not in have})
    if missing:
        raise TransferError("The donor is missing parts every story save has (%s)." % ", ".join(missing))
    return {"session": d, "jsav": d.doc.data, "title": h.title, "slot": d.slot if d.platform in ("xbox", "pc") else h.slot,
            "platform": d.platform, "build": d.info().get("build"), "checks": {k: ig.get(k) for k in ig},
            "path": d.path}


def preview(receiver, donor):
    """What the replacement would do, and what to be careful about. Doesn't change anything."""
    from .summary import Summary
    warn = []
    if receiver.platform != "ps5":
        raise TransferError("Replacing game data works on PS5 saves (your own container). Open your PS5 save first.")
    if receiver.header is None:
        raise TransferError("This save has no sealed game file to use as the template.")
    rb, db = receiver.info().get("build"), donor["build"]
    if isinstance(rb, (int, float)) and isinstance(db, (int, float)) and db > rb + 1e-6:
        warn.append("The donor was saved by a newer game version (%s) than this save (%s). Update GTA VI on your PS5 "
                    "before loading it." % (_ver(db), _ver(rb)))
    rk = "autosave" if receiver.header.title.startswith("(Autosave)") else "manual"
    dk = "autosave" if donor["title"].startswith("(Autosave)") else "manual"
    if rk != dk:
        warn.append("You're putting %s %s into %s %s. Manual into manual (or autosave into autosave) is the tested "
                    "pairing." % ("an" if dk == "autosave" else "a", dk, "an" if rk == "autosave" else "a", rk))
    if receiver.doc.data == donor["jsav"]:
        warn.append("The donor's game data is the same as this save's.")
    if getattr(receiver, "grafted", None):
        warn.append("This save already holds replaced game data; it will be replaced again.")
    if any(receiver.cur[i] != receiver.orig[i] for i in receiver.cur):
        warn.append("The edits you made to this save so far are dropped by the replacement. Make them again "
                    "afterwards (they apply to the new game data).")
    return {"receiver": Summary(receiver).info(), "donor": Summary(donor["session"]).info(),
            "donorPlatform": donor["platform"], "donorSlot": donor["slot"], "warnings": warn}


def sources(ps5_dir, xbox_folders, exclude=None, limit=20):
    """Saves on this PC that can be used as the other save: decrypted PS5 saves (newest first), PC port saves and Xbox
    download slots.
    -> [{"path", "slot", "platform", "title", "saved"}]. Reads only the 0x170-byte game-file headers."""
    import zipfile
    from datetime import datetime, timezone
    from . import asav
    out = []

    def head(raw):
        h = asav.Header.parse(raw[asav.locate(raw):][:0x170])
        return h.title, datetime.fromtimestamp(h.timestamp, timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    ex = os.path.abspath(exclude) if exclude else None
    if ps5_dir and os.path.isdir(ps5_dir):
        zips = sorted((os.path.join(ps5_dir, n) for n in os.listdir(ps5_dir) if n.lower().endswith(".zip")),
                      key=os.path.getmtime, reverse=True)
        for z in zips:
            if len([x for x in out if x["platform"] == "ps5"]) >= limit or os.path.abspath(z) == ex:
                continue
            try:
                with zipfile.ZipFile(z) as zf:
                    names = zf.namelist()
                    cands = [n for n in names if n.rsplit("/", 1)[-1].startswith("SARC") or n.endswith("memory.dat")]
                    cands += [n for n in names if n.endswith("chives.dat")]
                    raw = next((r for r in (zf.read(n) for n in cands) if b"ASAV" in r[:4096]), None)
                if raw is None:
                    continue
                title, saved = head(raw)
                out.append({"path": z, "slot": None, "platform": "ps5", "title": title, "saved": saved})
            except Exception:  # noqa: BLE001
                continue
    from . import pcport
    for x in pcport.find_saves():
        if ex and os.path.abspath(x["path"]) == ex:
            continue
        out.append({"path": x["path"], "slot": x["slot"], "platform": "pc", "title": x["title"], "saved": x["saved"]})
    for d in xbox_folders or []:
        for s in d["slots"]:
            out.append({"path": d["folder"], "slot": s["slot"], "platform": "xbox", "title": s["title"],
                        "saved": s["saved"]})
    return out


def _ver(b):
    return "%.3f" % b


def apply(receiver, donor):
    preview(receiver, donor)                    # same refusals
    receiver.graft(donor["jsav"], {"title": donor["title"], "slot": donor["slot"], "platform": donor["platform"],
                                   "build": donor["build"], "path": donor["path"]})
    return ["Game data replaced with “%s” from the donor save. Your container, account lock and slot stay the same."
            % donor["title"]]
