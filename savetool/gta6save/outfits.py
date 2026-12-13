"""Saved outfits: copy ready-made outfits into Jason's and Lucia's outfit slots, or clear a slot.

Where they are (PlayerAppearance section 9653b39d): PlayerSavedOutfits $0x32fe6867 holds two entries, Jason ($key
0x072b3ff4) then Lucia (0xd058819f). Each entry's SavedOutfits $0x05d6ce7c holds 31 records, one per slot, the same slot
keys in the same order in every save. A record, as compact JSON:
  {"$key":"0x<slot>","$0xfb5bb20d":[<kit>,...],"$0x890aca98":[],"$0xce95106e":{"$data":"0x<label>"},"$0xd690d968":0}
  <kit> = {"$0x65121749":{"$data":"0x<garment>"},"$0x3eaddcd7":{"$data":"0x<how it is worn>"}}
11 of the 31 slots hold saved outfits (empty record, or named); the other 20 are the game's own and are never touched.
The game lists at most 10 saved outfits a character, so an edit never fills more than 10. An outfit goes into the first
empty outfit slot in the save's order; one the character already has (the same record in any slot) isn't added again.
Nothing else changes: not the outfit being worn, not ActiveOutfitSlot, not the inventory (the game shows a saved outfit
whose garments the character doesn't own). Every write is checked: the section must read back as the old one with
exactly the planned records replaced.
Layout, rules and outfit data: Save Garage engine/outfits.py and outfitdata.py by NotHGM (GPL-3.0 with the NOTICE terms),
modified. The blue fursuit: gta6-fursuit-save by v.victory (GPL-3.0-or-later).
"""
from __future__ import annotations

import json
import os
import re

from .paths import PKG
from .unlocks import CODE, _Spans

SEC = 0x9653B39D
K_SEC, K_PLAYERS, K_OUTFITS = "$0x%08x" % SEC, "$0x32fe6867", "$0x05d6ce7c"
ENTRIES = (("jason", 0x072B3FF4), ("lucia", 0xD058819F))
LIMIT = 10
GENERIC = 0xCBE62F7C                 # the game's plain "Outfit" name
_KIT = rb'\{"\$0x65121749":\{"\$data":"0x[0-9a-f]{8}"\},"\$0x3eaddcd7":\{"\$data":"0x[0-9a-f]{8}"\}\}'
RECORD = re.compile(rb'\{"\$key":"0x([0-9a-f]{8})","\$0xfb5bb20d":\[((?:' + _KIT + rb'(?:,' + _KIT + rb')*)?)\],'
                    rb'"\$0x890aca98":\[\],"\$0xce95106e":\{"\$data":"0x([0-9a-f]{8})"\},"\$0xd690d968":([0-9]+)\}')
KEY_LEN = len(b'{"$key":"0x00000000"')


class OutfitError(ValueError):
    pass


_DATA = None


def data():
    global _DATA
    if _DATA is None:
        with open(os.path.join(PKG, "data", "outfits.json"), encoding="utf-8") as f:
            d = json.load(f)
        d["_slots"] = [int(x, 16) for x in d["slots"]]
        d["_outfit"] = {int(x, 16) for x in d["outfitSlots"]}
        d["_by_id"] = {o["id"]: o for o in d["outfits"]}
        d["_names"] = {int(o["label"], 16): o["name"] for o in d["outfits"] if o.get("name")}
        _DATA = d
    return _DATA


def record_text(slot, kits, label, flag):
    k = b",".join(b'{"$0x65121749":{"$data":"0x%08x"},"$0x3eaddcd7":{"$data":"0x%08x"}}' % (g, s) for g, s in kits)
    return (b'{"$key":"0x%08x","$0xfb5bb20d":[' % slot + k
            + b'],"$0x890aca98":[],"$0xce95106e":{"$data":"0x%08x"},"$0xd690d968":%d}' % (label, flag))


def empty_text(slot):
    return record_text(slot, (), 0, 0)


def outfit_text(o, slot):
    return record_text(slot, [(int(g, 16), int(s, 16)) for g, s in o["kits"]], int(o["label"], 16), o["flag"])


def _body(rec):
    return rec[KEY_LEN:]


def _index(session):
    i = next((b.index for b in session.doc.blocks if b.hash == SEC), None)
    if i is None:
        raise OutfitError("This save has no saved-outfit data.")
    return i


def _layout(t):
    """{who: [(slot, start, end), ...]} for the 31 records of each character, after every check."""
    d = data()
    try:
        sp = _Spans(t).span
    except Exception as e:  # noqa: BLE001
        raise OutfitError("The outfit data in this save can't be read.") from e
    out = {}
    for n, (who, h) in enumerate(ENTRIES):
        kp = (CODE, K_SEC, K_PLAYERS, n, "$key")
        if kp not in sp or t[slice(*sp[kp])] != b'"0x%08x"' % h:
            raise OutfitError("The saved outfits in this save aren't laid out the way the tool knows (Jason, then Lucia).")
        recs = []
        for j, slot in enumerate(d["_slots"]):
            p = (CODE, K_SEC, K_PLAYERS, n, K_OUTFITS, j)
            if p not in sp:
                raise OutfitError("%s has fewer saved-outfit slots than the tool knows." % who.title())
            a, b = sp[p]
            m = RECORD.fullmatch(t[a:b])
            if not m or int(m.group(1), 16) != slot:
                raise OutfitError("%s's saved outfits aren't laid out the way the tool knows." % who.title())
            kits, named = bool(m.group(2)), m.group(3) != b"00000000"
            if slot in d["_outfit"] and kits and not named or slot not in d["_outfit"] and named or \
                    not kits and not named and m.group(4) != b"0":
                raise OutfitError("%s's saved outfits hold a record the tool doesn't expect." % who.title())
            recs.append((slot, a, b))
        if (CODE, K_SEC, K_PLAYERS, n, K_OUTFITS, len(d["_slots"])) in sp:
            raise OutfitError("%s has more saved-outfit slots than the tool knows." % who.title())
        out[who] = recs
    return out


def _name(label):
    if label == GENERIC:
        return "Outfit"
    return data()["_names"].get(label) or "Saved outfit"


def status(session):
    """Per character: its outfit slots (filled ones named), how many are filled, and the ready-made outfits with
    whether each is already there."""
    d = data()
    t = session.cur[_index(session)]
    lay = _layout(t)
    out = {}
    for who, _h in ENTRIES:
        recs = {slot: t[a:b] for slot, a, b in lay[who] if slot in d["_outfit"]}
        bodies = {_body(r): slot for slot, r in recs.items() if r != empty_text(slot)}
        mine = [o for o in d["outfits"] if o["who"] == who]
        shown, n = {}, 0
        for o in mine:                                   # unnamed ones read "Outfit 1", "Outfit 2"...
            if not o.get("name"):
                n += 1
            shown[o["id"]] = (o.get("name") or "Outfit %d" % n) + (" (%s)" % o["variant"].replace("_", " ")
                                                                  if o.get("variant") else "")
        by_body = {_body(outfit_text(o, 0)): o for o in mine}
        slots = []
        for slot, r in recs.items():
            m = RECORD.fullmatch(r)
            empty = r == empty_text(slot)
            known = by_body.get(_body(r)) if not empty else None
            slots.append({"slot": "%08x" % slot, "empty": empty,
                          "name": None if empty else shown[known["id"]] if known else _name(int(m.group(3), 16)),
                          "pieces": 0 if empty else m.group(2).count(b'"$0x65121749"')})
        filled = sum(1 for x in slots if not x["empty"])
        ready = []
        for o in mine:
            # Save Garage's bundled outfits were tested on a PS5 (listed and wearable); the community "Outfit" ones
            # (src modded) and the blue fursuit (a PC port test) haven't been
            ready.append({"id": o["id"], "name": shown[o["id"]], "variant": None,
                          "tested": o["src"] in ("both", "mega", "leonida") or bool(o.get("tested")),
                          "notes": o.get("notes") or [], "has": _body(outfit_text(o, 0)) in bodies})
        out[who] = {"slots": slots, "filled": filled, "limit": LIMIT, "outfits": ready}
    return out


def _commit(session, i, t, t2, planned):
    """Check t2 is t with exactly the planned {slot index: new record} of one character replaced, then keep it."""
    lay1, lay2 = _layout(t), _layout(t2)
    for who, _h in ENTRIES:
        for (slot, a, b), (slot2, a2, b2) in zip(lay1[who], lay2[who]):
            want = planned.get((who, slot), t[a:b])
            if slot != slot2 or t2[a2:b2] != want:
                raise OutfitError("The outfit change didn't read back; nothing was changed.")
    json.loads(t2)
    session.cur[i] = t2
    session._tok.pop(i, None)


def _write(t, lay, who, writes):
    """t with the records of `writes` {slot: text} replaced (from the end, so earlier spans stay valid)."""
    spans = {slot: (a, b) for slot, a, b in lay[who]}
    for slot in sorted(writes, key=lambda s: spans[s][0], reverse=True):
        a, b = spans[slot]
        t = t[:a] + writes[slot] + t[b:]
    return t


def add(session, who, ids):
    """Copy these ready-made outfits into the character's first empty outfit slots. -> log lines."""
    d = data()
    if who not in dict(ENTRIES):
        raise OutfitError("Pick Jason or Lucia.")
    want = []
    for x in ids or []:
        o = d["_by_id"].get(x)
        if o is None or o["who"] != who:
            raise OutfitError("That outfit isn't offered for %s." % who.title())
        if o not in want:
            want.append(o)
    if not want:
        raise OutfitError("Pick at least one outfit.")
    i = _index(session)
    t = session.cur[i]
    lay = _layout(t)
    recs = {slot: t[a:b] for slot, a, b in lay[who] if slot in d["_outfit"]}
    filled = sum(1 for s, r in recs.items() if r != empty_text(s))
    free = [s for s, r in recs.items() if r == empty_text(s)]
    have = {_body(r) for s, r in recs.items() if r != empty_text(s)}
    writes, log = {}, []
    for o in want:
        label = (o.get("name") or "Outfit") + (" (%s)" % o["variant"].replace("_", " ") if o.get("variant") else "")
        if _body(outfit_text(o, 0)) in have:
            log.append("%s: already in %s's saved outfits." % (label, who.title()))
            continue
        if not free or filled >= LIMIT:
            log.append("%s: skipped, %s already has %d saved outfits (the game lists %d)." % (label, who.title(), filled,
                                                                                            LIMIT))
            continue
        slot = free.pop(0)
        writes[slot] = outfit_text(o, slot)
        have.add(_body(writes[slot]))
        filled += 1
        log.append("%s: added to %s's saved outfits." % (label, who.title()))
    if writes:
        t2 = _write(t, lay, who, writes)
        _commit(session, i, t, t2, {(who, s): r for s, r in writes.items()})
        log.append("Pick it from the wardrobe's Saved Outfits in game.")
    return log


def clear(session, who, slot):
    """Empty one of the character's outfit slots. -> log lines."""
    d = data()
    if who not in dict(ENTRIES):
        raise OutfitError("Pick Jason or Lucia.")
    try:
        slot = int(str(slot), 16)
    except ValueError as e:
        raise OutfitError("Pick an outfit slot.") from e
    if slot not in d["_outfit"]:
        raise OutfitError("That isn't a saved-outfit slot.")
    i = _index(session)
    t = session.cur[i]
    lay = _layout(t)
    a, b = next((a, b) for s, a, b in lay[who] if s == slot)
    if t[a:b] == empty_text(slot):
        raise OutfitError("That slot is already empty.")
    name = _name(int(RECORD.fullmatch(t[a:b]).group(3), 16))
    t2 = _write(t, lay, who, {slot: empty_text(slot)})
    _commit(session, i, t, t2, {(who, slot): empty_text(slot)})
    return ["%s: removed from %s's saved outfits." % (name, who.title())]
