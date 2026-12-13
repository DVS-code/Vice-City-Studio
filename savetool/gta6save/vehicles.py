"""Swap a garage car: the car keeps its place, and its model becomes another one (a Rhino Tank, a Banshee...).

The car's own vehicle row stays where it is, with its GUID, garage spot, property, serial number, save key and radio,
so the garage, the phone's vehicle list, ScriptVehicleTracking and ScriptFence keep pointing at the same car. Changed:
  inventory 0 (Lucia's, which holds every vehicle), section d3f59a5e:
  * the vehicle row: ItemIds -> vehiclespec_<model>_base_spec_item, OriginalPresets 0 and RepairCosts 0 (both belong
    to the old model); every other column keeps its bytes, VehicleBitSets included (the game's own owned cars carry 32;
    bit 16 is the likely save-side form of the red "tagged" mark, so it is never added);
  * the rows under the car (its fitted parts, wear rows, kit): taken out with their own sub-rows, except the trunk when
    the new model has the same trunk size. Then the new model's own rows are added the way Save Garage 1.44.2+ adds a
    car: the five base wear rows (four-wheeled civilian classes) and the trunk. No registration row: the game writes one
    only under the three edition cars, and registering a car in the game adds none;
  * Items and ParentGuids re-numbered to match, every kept value byte-identical.
  Vehicles section 7e56d644: the car's record (same id) gets the new model's record (data/vehicles.json: a donor record
  from Save Garage's vehicle data or a game-written save, or one built from a stock parts list, VEHICLE-BUILDS-NOTICE.txt)
  with the car's old plate in its plate field; a built record also takes the old record's number and end word; the CRC-32
  is worked out again.
"Store a non-storable vehicle" is this swap with a model the game never registers or parks in a garage (the Rhino Tank
first): the refusal is in the game's registration flow, and the save has no size check.
  Stats 0635cbd9: ownednow.<model>_base_spec set true for the new model (every model a game-written save owns reads
  true; Save Garage sets it for the cars it adds). The old model's row is left as it is: the game leaves some true after
  a car is gone. ScriptVehicleTracking: the car's PersonalVehicleSaveData RepairCost (if it has an entry) goes to 0
  with the old model, like RepairCosts on the vehicle row; a car it marks impounded isn't offered.
This is the donor-record route Save Garage took when a Rhino Tank it added was delivered on a PS5 (30 Nov 2026). Not
changed: the vehicle compendium (it records models seen, not cars owned), unlock states, money. Plates on added cars don't stick: the game
gives the car a plate of its own the first time it is called.

Every write is checked: the new inventory must equal the old one with exactly the planned rows and values (built
separately from the parsed save), registrations and GUIDs must be consistent, the record must read back with its CRC.
Record layout and child-row recipe: Save Garage engine/garage.py by NotHGM (GPL-3.0 with the NOTICE terms), modified.
"""
from __future__ import annotations

import copy
import json
import os
import struct
import zlib

from .crypto import joaat
from .paths import PKG
from .unlocks import CODE, LISTS, K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG, K_ITEMS, K_PARENTS, P_INVS, \
    Unlocks, _Spans

J = lambda s: joaat(s.encode())  # noqa: E731
M32, M64 = 0xFFFFFFFF, (1 << 64) - 1
SEC_INV, SEC_VEH = 0xD3F59A5E, 0x7E56D644
LUCIA = 0xC0000002
K_INV_ID = "$0x3e226822"
V_IMPOUND, V_PRESET, V_REPAIR, V_KEY, V_BITS, V_PROP = "$0x3ac987de", "$0xcba9e511", "$0xa0481ea1", "$0xd65b1f97",     "$0x28ce0fff", "$0xb4ca9f4d"
K_RECORDS, K_REC_ID, K_REC_VER, K_REC_CRC, K_REC_BYTES = "$0x74b31be3", "$0x1b60404d", "$0x68c27e33", "$0x5405a4f4", \
    "$0x08ccb621"
S_GARAGE, S_TRUNK, S_REGISTRATION = J("slotid_garage"), J("slotid_trunk"), J("slotid_registration")
GARAGES = {J("garage_01"), J("garage_02"), J("garage_03")}
SPOTS = {J("slotid_vehicle_%d" % k): k for k in range(3)}
TRUNK_ITEM = {n: J("vehicle_trunk_storage_%d" % n) for n in (2, 4, 6)}
REGISTRATION_ITEM = 0x1B0F3A0E
REGISTERED = 16                     # VehicleBitSets bit older Save Garage builds set with a registration row; never set
ADD_REGISTRATION_ROW = False        # the game writes a registration row only under the three edition cars
WEAR_ROWS = (("bodywork", 0x7521F812), ("engine", 0xF976A238), ("interior", 0xD43AD209), ("wheels", 0x9B13BCEB),
             ("tires", 0x7E417C7C))
NO_REG_CLASSES = {"Aircraft", "Watercraft", "Trains", "Trailers"}
WEAR_CLASSES = {"Coupes", "Muscle Cars", "Pickups", "SUVs", "Sedans", "Sports", "Supercars", "Vans", "Off-Road Vehicles"}
PLATE_TAG, PLATE_LEN = 7, 8
FALLBACK_PLATE = b"VCE  001"
GUID_GAP = 1000


V_SERIAL = "$0x851442d9"            # SerialNumbers: the key ScriptVehicleTracking uses for a car
SEC_STATS, SEC_TRACK = 0x0635CBD9, J("ScriptVehicleTracking")
K_PERSONAL, K_SERIAL = "$0x%08x" % J("PersonalVehicleSaveData"), "$0x%08x" % J("SerialNumber")
K_TRACK_REPAIR, K_TRACK_IMPOUND = "$0x%08x" % J("RepairCost"), "$0x%08x" % J("IsImpounded")


class VehicleError(ValueError):
    pass


def _section(session, h):
    return next((b.index for b in session.doc.blocks if b.hash == h), None)


def _tracked(text, serial):
    """ScriptVehicleTracking's PersonalVehicleSaveData entries for this serial number: [(path, entry)]."""
    out = []

    def walk(o, path):
        if isinstance(o, dict):
            for k, x in o.items():
                if k == K_PERSONAL and isinstance(x, list):
                    out.extend((path + (k, n), e) for n, e in enumerate(x)
                               if isinstance(e, dict) and isinstance(e.get(K_SERIAL), int) and e[K_SERIAL] & M32 == serial & M32)
                else:
                    walk(x, path + (k,))
    walk(json.loads(text), ())
    return out


def _clear_tracking(session, serial):
    """The old model's repair bill goes with it, like RepairCosts on the vehicle row."""
    i = _section(session, SEC_TRACK)
    if i is None:
        return []
    t = session.cur[i]
    hits = [p for p, e in _tracked(t, serial) if e.get(K_TRACK_REPAIR)]
    if not hits:
        return []
    sp = _Spans(t).span
    for a, b in sorted((sp[p + (K_TRACK_REPAIR,)] for p in hits), reverse=True):
        t = t[:a] + b"0" + t[b:]
    if any(e.get(K_TRACK_REPAIR) for _p, e in _tracked(t, serial)):
        raise VehicleError("the repair bill didn't clear; nothing was changed")
    session.cur[i] = t
    session._tok.pop(i, None)
    return ["The old car's repair bill was cleared."]


def _mark_owned(session, m):
    """ownednow.<model>_base_spec reads true for every model a game-written save owns; set it for the new model (as
    Save Garage does for the cars it adds). The old model's row is left: the game itself leaves some true after a car
    is gone, so false isn't safe to infer."""
    from .features import Features
    if not m.get("name"):
        return []
    f = Features(session, None)
    base, qual = "%08x" % J("ownednow"), "%08x" % J(m["name"] + "_base_spec")
    rows = [r for r in f.stats()["rows"] if r[4] == base and r[5] == qual and r[1] == "bool"]
    for r in rows:
        if r[7] is False:
            f.set_stat(r[0], r[2], True)
    return ["Stats: %s marked as owned." % m["label"]] if any(r[7] is False for r in rows) else []


_DATA = None


def data():
    global _DATA
    if _DATA is None:
        with open(os.path.join(PKG, "data", "vehicles.json"), encoding="utf-8") as f:
            _DATA = json.load(f)
    return _DATA


def models():
    return {m["model"]: m for m in data()["models"]}


# ------------------------------------------------------------------ records
def record_tlvs(raw):
    """[(tag, data offset, length, flag)] of a record in the layout every game-written record has: u32 size, 0, 10, 1;
    the u16 word count at 38 and the words from 42; TLVs {u32 tag 1-9, u32 length, u32 flag, data}; the end marker
    {0xffffffff, u32, u32 0}. None for anything else."""
    if len(raw) < 54 or struct.unpack_from("<IIII", raw) != (len(raw), 0, 10, 1):
        return None
    pos = 42 + 4 * struct.unpack_from("<H", raw, 38)[0]
    out = []
    while pos + 12 <= len(raw):
        tag, n, flag = struct.unpack_from("<III", raw, pos)
        if tag == M32:
            return out if pos + 12 == len(raw) and flag == 0 else None
        if not 1 <= tag <= 9 or pos + 12 + n > len(raw) - 12:
            return None
        out.append((tag, pos + 12, n, flag))
        pos += 12 + n
    return None


def record_plate(raw):
    """(offset, 8 bytes) of the record's single 8-byte plate field, or None."""
    t = record_tlvs(raw)
    p = [x for x in t or () if x[0] == PLATE_TAG]
    if len(p) != 1 or p[0][2] != PLATE_LEN or p[0][3] != 0:
        return None
    return p[0][1], raw[p[0][1]:p[0][1] + PLATE_LEN]


def _usable_plate(b8):
    s = b8.rstrip(b" \0")
    return len(b8) == PLATE_LEN and s and s != b"BOB  RU" and all(c in b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 " for c in b8)


def donor_record(m, plate, old_raw=None, rec_id=0):
    """The model's record with this plate. A record built from a stock parts list ("stock") also takes the old car's
    record number (bytes 24-25; every game-written record has a nonzero one) and the middle word of its end marker,
    so it reads like the record the game wrote for that car."""
    raw = bytes.fromhex(m["record"])
    if zlib.crc32(raw) & M32 != m["crc"] or struct.unpack_from("<I", raw, 0)[0] != len(raw) or \
            struct.unpack_from("<I", raw, 20)[0] != m["model"]:
        raise VehicleError("the %s record in the tool's data is damaged" % m["label"])
    p = record_plate(raw)
    if p is None:
        raise VehicleError("the %s record has no plate field" % m["label"])
    raw = bytearray(raw[:p[0]] + plate + raw[p[0] + PLATE_LEN:])
    if m.get("stock"):
        num = struct.unpack_from("<H", old_raw, 24)[0] if old_raw else 0
        struct.pack_into("<H", raw, 24, num or (((rec_id >> 16) ^ rec_id) & 0xFFFF) or 1)
        if old_raw and record_tlvs(old_raw) is not None:
            struct.pack_into("<I", raw, len(raw) - 8, struct.unpack_from("<I", old_raw, len(old_raw) - 8)[0])
        if record_tlvs(bytes(raw)) is None:
            raise VehicleError("the %s record didn't build" % m["label"])
    return bytes(raw), zlib.crc32(raw) & M32


def _record_raw(rec):
    x = rec.get(K_REC_BYTES)
    if not isinstance(x, dict) or not isinstance(x.get("$data"), list):
        return None
    raw = bytes(c & 0xFF for c in x["$data"])
    return raw if zlib.crc32(raw) & M32 == rec.get(K_REC_CRC, -1) & M32 else None


# ------------------------------------------------------------------ inventory view
def _cv(obj, key):
    v = obj.get(key)
    return (v.get("$data") or []) if isinstance(v, dict) else (v or [])


class _View:
    """Lucia's inventory as rows: [{list, pos, guid, parent (index), pguid, item, slot}] plus the lookups."""

    def __init__(self, session):
        self.s = session
        idx = {b.hash: b.index for b in session.doc.blocks}
        if SEC_INV not in idx or SEC_VEH not in idx:
            raise VehicleError("this save has no vehicle data")
        self.i_inv, self.i_veh = idx[SEC_INV], idx[SEC_VEH]
        root = json.loads(session.cur[self.i_inv])
        for k in P_INVS:
            root = root[k]
        self.invs = root
        self.inv = root[0]
        if self.inv.get(K_INV_ID, 0) & M32 != LUCIA:
            raise VehicleError("the first inventory isn't Lucia's; refusing")
        self.parents = list(_cv(self.inv, K_PARENTS))
        self.items = list(_cv(self.inv, K_ITEMS))
        self.rows = []
        for li, lk in enumerate(LISTS, 1):
            L = self.inv.get(lk) or {}
            cols = [_cv(L, k) for k in (K_GUID, K_PARENT, K_ITEM, K_SLOT)]
            if len({len(c) for c in cols}) > 1:
                raise VehicleError("the inventory has uneven columns; refusing")
            for pos, (g, p, it, sl) in enumerate(zip(*cols)):
                if not 0 <= p < len(self.parents):
                    raise VehicleError("the inventory has a dangling parent; refusing")
                self.rows.append({"list": li, "pos": pos, "guid": g, "parent": p, "pguid": self.parents[p],
                                  "item": it & M32, "slot": sl & M32})
        self.by_guid = {r["guid"]: r for r in self.rows}
        if len(self.by_guid) != len(self.rows):
            raise VehicleError("the inventory has a duplicate GUID; refusing")
        self.kids = {}
        for r in self.rows:
            self.kids.setdefault(r["pguid"], []).append(r)
        vt = json.loads(session.cur[self.i_veh])
        self.records = vt[CODE]["$0x%08x" % SEC_VEH][K_RECORDS]

    def col(self, li, key):
        return _cv(self.inv.get(LISTS[li - 1]) or {}, key)

    def subtree(self, guid):
        out, stack = [], [guid]
        while stack:
            for c in self.kids.get(stack.pop(), ()):
                out.append(c)
                stack.append(c["guid"])
        return out

    def record_of(self, key):
        k = key & M32
        hits = [n for n, r in enumerate(self.records) if r.get(K_REC_ID, -1) & M32 == k]
        return hits[0] if len(hits) == 1 else None


def cars(session, names=None):
    """The cars parked in garage spots, each with what a swap would need. names: a NameDB, to name the property."""
    v = _View(session)
    labels = data()["labels"]
    ti = _section(session, SEC_TRACK)
    track = session.cur[ti] if ti is not None else None
    out = []
    for r in v.rows:
        if r["list"] != 2:
            continue
        par = v.by_guid.get(r["pguid"])
        if par is None or par["slot"] != S_GARAGE or par["item"] not in GARAGES or r["slot"] not in SPOTS:
            continue
        key = v.col(2, V_KEY)[r["pos"]]
        why = None
        if v.col(2, V_IMPOUND)[r["pos"]] or (track and any(e.get(K_TRACK_IMPOUND) is True for _p, e in
                                                           _tracked(track, v.col(2, V_SERIAL)[r["pos"]]))):
            why = "impounded"
        elif not key:
            why = "the game hasn't written a record for this car yet: drive it and park it in the garage first"
        elif v.record_of(key) is None or _record_raw(v.records[v.record_of(key)]) is None:
            why = "its record isn't readable"
        elif any(c["list"] != 1 for c in v.subtree(r["guid"])):
            why = "it has parts outside the main inventory list"
        prop = v.col(2, V_PROP)[r["pos"]] & M32
        where = names.display(prop) if names and prop else None
        if where and where.startswith("property_"):
            where = where[9:].replace("_", " ").title()
        out.append({"guid": str(r["guid"]), "item": "%08x" % r["item"], "label": labels.get("%08x" % r["item"]) or
                    "Vehicle %08x" % r["item"], "spot": SPOTS[r["slot"]] + 1, "parts": len(v.subtree(r["guid"])),
                    "property": "%08x" % prop, "where": where, "swappable": why is None, "why": why})
    return out


def catalogue():
    """Every model of the catalogue: "models" can be swapped in (they have a record), "unavailable" can't (with why).
    "nonstorable" is the reason the game never stores a model in a garage ("military", "boat"...), None if it does.
    "cheat" is the model's name in the game's Spawn Vehicle cheats, None for a model no cheat spawns."""
    d = data()
    keep = ("model", "label", "class", "special", "trunk", "upgrades", "nonstorable", "cheat")
    return {"models": [{**{k: m[k] for k in keep}, "note": m.get("note")} for m in d["models"]],
            "unavailable": [{k: m[k] for k in ("model", "label", "class", "nonstorable", "cheat", "why")}
                            for m in d["unavailable"]]}


def _child_specs(m):
    """(item, slot, equipped) rows a car of model m carries under its vehicle row when it is added (Save Garage 1.44.2+'s
    recipe: the five base wear rows for four-wheeled civilian classes and the model's own trunk; no registration row)."""
    rows = []
    if m["class"] not in NO_REG_CLASSES and not m["cycle"]:
        if ADD_REGISTRATION_ROW:
            rows.append((REGISTRATION_ITEM, S_REGISTRATION, True))
        if m["class"] in WEAR_CLASSES:
            for kind, item in WEAR_ROWS:
                rows.append((item, J("slotid_vmod_%s_base_wear_%s" % (m["name"], kind)), False))
    if m["trunk"]:
        rows.append((TRUNK_ITEM[m["trunk"]], S_TRUNK, False))
    return rows


def _s64(x):
    x &= M64
    return x - (1 << 64) if x >> 63 else x


def _enc(col, value):
    """A 32-bit value in the convention its column already uses (signed if it holds a negative)."""
    if any(isinstance(x, int) and not isinstance(x, bool) and x < 0 for x in col):
        return value - (1 << 32) if value >= 1 << 31 else value
    return value


# ------------------------------------------------------------------ swap
def swap(session, guid, model):
    """Turn the garage car with this GUID into `model` (a model hash from catalogue()). -> log lines. All or nothing."""
    m = models().get(int(model))
    if m is None:
        raise VehicleError("That model can't be swapped in (no vehicle record for it).")
    guid = int(guid)
    v = _View(session)
    car = v.by_guid.get(guid)
    if car is None or car["list"] != 2:
        raise VehicleError("That car isn't in this save.")
    mine = next((c for c in cars(session) if c["guid"] == str(guid)), None)
    if mine is None:
        raise VehicleError("Only cars parked in a garage spot can be swapped.")
    if not mine["swappable"]:
        raise VehicleError("This car can't be swapped: %s." % mine["why"])
    if car["item"] == m["item"]:
        raise VehicleError("This car is already a %s." % m["label"])
    vpos = car["pos"]
    key = v.col(2, V_KEY)[vpos]
    rn = v.record_of(key)
    old_raw = _record_raw(v.records[rn])
    op = record_plate(old_raw)
    plate = op[1] if op and _usable_plate(op[1]) else FALLBACK_PLATE
    new_raw, new_crc = donor_record(m, plate, old_raw, int(v.records[rn].get(K_REC_ID) or 0) & M32)

    # ---- the plan: which rows go, which stay, which come
    sub = v.subtree(guid)
    specs = _child_specs(m)
    keep = set()
    want_trunk = TRUNK_ITEM.get(m["trunk"]) if m["trunk"] else None
    for c in v.kids.get(guid, ()):
        if want_trunk and c["item"] == want_trunk and c["slot"] == S_TRUNK and not keep:
            keep = {c["guid"]} | {x["guid"] for x in v.subtree(c["guid"])}
    if keep:
        specs = [s for s in specs if s[0] != want_trunk]
    drop = {c["guid"] for c in sub if c["guid"] not in keep}
    drop_pos = sorted(v.by_guid[g]["pos"] for g in drop)          # all in list 1 (cars() checked)
    main = v.inv[LISTS[0]]
    n_main = len(_cv(main, K_GUID))

    def new_pos(p):
        return p - sum(1 for x in drop_pos if x < p)

    # new GUIDs under the car's own prefix, above everything in use with it
    used = {x for inv in v.invs for lk in LISTS for x in _cv(inv.get(lk) or {}, K_GUID)} | set(v.parents)
    hi = (guid & M64) >> 32
    lows = [x & M32 for x in used if (x & M64) >> 32 == hi]
    lo = max(lows) + GUID_GAP
    if lo + len(specs) > M32:
        raise VehicleError("no room for new rows under this car's ID range")
    new_guids = [_s64((hi << 32) | (lo + k)) for k in range(len(specs))]
    if any(g in used for g in new_guids):
        raise VehicleError("new row IDs collide; refusing")

    kept_rows = [r for r in v.rows if r["guid"] not in drop]
    referenced = {r["pguid"] for r in kept_rows} | ({guid} if specs else set())
    new_parents = [g for g in v.parents if g in referenced]
    if specs and guid not in new_parents:
        new_parents.append(guid)
    pidx = {g: n for n, g in enumerate(new_parents)}
    n_kept_main = n_main - len(drop_pos)
    dset = set(drop_pos)
    new_items = [((new_pos(x >> 4) << 4) | 1) if x & 15 == 1 else x for x in v.items if not (x & 15 == 1 and x >> 4 in dset)]
    new_items += [((n_kept_main + k) << 4) | 1 for k in range(len(specs))]

    # ---- the expected inventory, from the parsed values
    exp = copy.deepcopy(v.inv)

    def setcol(obj, k, vals):
        if isinstance(obj[k], dict):
            obj[k]["$data"] = vals
        else:
            obj[k] = vals

    flags_bool = all(isinstance(x, bool) for x in _cv(main, K_FLAG))
    newvals = {K_GUID: new_guids, K_PARENT: [pidx[guid]] * len(specs) if specs else [],
               K_ITEM: [_enc(_cv(main, K_ITEM), s[0]) for s in specs], K_SLOT: [_enc(_cv(main, K_SLOT), s[1]) for s in specs],
               K_QTY: [1] * len(specs), K_FLAG: [s[2] if flags_bool else int(s[2]) for s in specs]}
    for li, lk in enumerate(LISTS, 1):
        L = exp.get(lk)
        if not isinstance(L, dict):
            continue
        rows_li = [r for r in kept_rows if r["list"] == li]
        for k in list(L):
            vals = _cv(L, k)
            if k == K_PARENT:
                nv = [pidx[r["pguid"]] for r in rows_li]
            elif li == 1:
                nv = [vals[r["pos"]] for r in rows_li]
            else:
                continue
            if li == 1:
                if k not in newvals:
                    raise VehicleError("the main inventory list has a column the tool doesn't know; refusing")
                nv = nv + newvals[k]
            setcol(L, k, nv)
    vl = exp[LISTS[1]]
    _cv(vl, K_ITEM)[vpos] = _enc(_cv(vl, K_ITEM), m["item"])
    _cv(vl, V_PRESET)[vpos] = 0
    _cv(vl, V_REPAIR)[vpos] = 0
    setcol(exp, K_ITEMS, new_items)
    setcol(exp, K_PARENTS, new_parents)

    # ---- splice the text: kept tokens keep their bytes
    t = session.cur[v.i_inv]
    sp = _Spans(t).span
    base = P_INVS + (0,)
    edits = []

    def lpath(obj, path, k):
        return path + (k, "$data") if isinstance(obj[k], dict) else path + (k,)

    def toks(path, n):
        return [t[slice(*sp[path + (j,)])] for j in range(n)]

    def put(path, newtoks):
        a, b = sp[path]
        edits.append((a, b, b"[" + b",".join(newtoks) + b"]"))

    for li, lk in enumerate(LISTS, 1):
        L = v.inv.get(lk)
        if not isinstance(L, dict):
            continue
        rows_li = [r for r in kept_rows if r["list"] == li]
        moved = any(pidx[r["pguid"]] != r["parent"] for r in rows_li)
        if li != 1 and not moved and li != 2:
            continue
        for k in L:
            path = lpath(L, base + (lk,), k)
            n = len(_cv(L, k))
            if k == K_PARENT:
                nt = [str(pidx[r["pguid"]]).encode() for r in rows_li]
            elif li == 1:
                old = toks(path, n)
                nt = [old[r["pos"]] for r in rows_li]
            elif li == 2 and k in (K_ITEM, V_PRESET, V_REPAIR, V_BITS):
                nt = toks(path, n)
                nt[vpos] = str(_cv(exp[LISTS[1]], k)[vpos]).encode()
            else:
                continue
            if li == 1:
                nt += [(("true" if x else "false") if isinstance(x, bool) else str(x)).encode() for x in newvals[k]]
            put(path, nt)
    put(lpath(v.inv, base, K_ITEMS), [str(x).encode() for x in new_items])
    put(lpath(v.inv, base, K_PARENTS), [str(x).encode() for x in new_parents])
    edits.sort()
    for a, b in zip(edits, edits[1:]):
        if b[0] < a[1]:
            raise VehicleError("overlapping edits; refusing")
    for a, b, nb in reversed(edits):
        t = t[:a] + nb + t[b:]

    vt = session.cur[v.i_veh]
    vsp = _Spans(vt).span
    rpath = (CODE, "$0x%08x" % SEC_VEH, K_RECORDS, rn)
    redits = sorted([(*vsp[rpath + (K_REC_CRC,)], str(new_crc).encode()),
                     (*vsp[rpath + (K_REC_BYTES, "$data")], b"[" + b",".join(str(c).encode() for c in new_raw) + b"]")])
    for a, b, nb in reversed(redits):
        vt = vt[:a] + nb + vt[b:]

    # ---- check, then commit
    new_root = json.loads(t)
    for k in P_INVS:
        new_root = new_root[k]
    if new_root[0] != exp or new_root[1:] != v.invs[1:]:
        raise VehicleError("the rebuilt inventory isn't the planned one; nothing was changed")
    nrec = json.loads(vt)[CODE]["$0x%08x" % SEC_VEH][K_RECORDS]
    if len(nrec) != len(v.records) or any(a != b for n, (a, b) in enumerate(zip(nrec, v.records)) if n != rn):
        raise VehicleError("other vehicle records would change; nothing was changed")
    r2 = _record_raw(nrec[rn])
    if r2 != new_raw or nrec[rn][K_REC_ID] != v.records[rn][K_REC_ID] or struct.unpack_from("<I", r2, 20)[0] != m["model"]:
        raise VehicleError("the new record doesn't read back; nothing was changed")
    serial = v.col(2, V_SERIAL)[vpos]
    touched = [v.i_inv, v.i_veh] + [i for i in (_section(session, SEC_STATS), _section(session, SEC_TRACK)) if i is not None]
    before = {i: session.cur[i] for i in touched}
    session.cur[v.i_inv], session.cur[v.i_veh] = t, vt
    for i in touched:
        session._tok.pop(i, None)
    extra = []
    try:
        extra += _clear_tracking(session, serial)
        extra += _mark_owned(session, m)
        Unlocks(session).check()
    except Exception:
        session.cur.update(before)
        for i in touched:
            session._tok.pop(i, None)
        raise
    log = ["%s (garage spot %d) is now a %s." % (mine["label"], mine["spot"], m["label"]),
           "Kept: the car's place, keys and record ID. Parts rows: %d removed, %d added%s." % (
               len(drop), len(specs), ", trunk kept" if keep else "")] + extra
    if m["nonstorable"]:
        log.append("The game itself never stores a %s (%s). The save now holds it in that garage spot; load it in game to "
                   "check it before you rely on it." % (m["label"], m["nonstorable"]))
    if plate == FALLBACK_PLATE:
        log.append("The old car had no plate the save holds, so the record got %s." % plate.decode().replace("  ", " "))
    return log


# ------------------------------------------------------------------ licence plates
# A plate is the 8 bytes of the record's plate field: the left half (1-3 characters) from position 1, two blanks under
# the state emblem, the right half (always 3: the game drops a plate whose last position is blank and keeps the car's
# registered one) from position 6. Characters A-Z and 0-9. "BOB  RU" is the game's placeholder. Only a car parked in a
# garage spot whose record holds nothing but the plate can be changed: once the game has spawned a car and stored its
# state in the record, it swaps a plate written there for the placeholder from one save to the next. Rules and the
# parked-car plate edit (PS5-tested) follow Save Garage engine/garage.py by NotHGM (GPL-3.0 with the NOTICE terms).
PLATE_CHARS = set("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
PLACEHOLDER = b"BOB  RU"


def plate_text(b8):
    """The plate as the game shows it, or None for the placeholder and for bytes no plate has."""
    if len(b8) != PLATE_LEN or b8.rstrip(b" \0") in (PLACEHOLDER, b"") or \
            any(c not in PLATE_CHARS and c not in " \0" for c in b8.decode("latin-1")):
        return None
    return b8.decode("ascii").rstrip(" \0")


def plate_bytes(text):
    """The 8 bytes for a plate the player typed: "ABC DEF", "AB DEF" or "ABCDEF" (the last 3 go right of the emblem)."""
    if not isinstance(text, str):
        raise VehicleError("Type a plate.")
    t = " ".join(text.upper().split())
    if not t:
        raise VehicleError("Type a plate.")
    if any(c not in PLATE_CHARS and c != " " for c in t):
        raise VehicleError("A plate can only have the letters A-Z and the numbers 0-9.")
    parts = t.split(" ")
    if len(parts) > 2:
        raise VehicleError("A plate has two halves, one each side of the emblem: use at most one space.")
    left, right = (parts[0][:-3], parts[0][-3:]) if len(parts) == 1 else parts
    if len(left) > 3 or len(right) > 3:
        raise VehicleError("Each half of a plate holds at most 3 characters (6 in all).")
    if not left or len(right) != 3:
        raise VehicleError("The right half needs exactly 3 characters and the left half 1 to 3, or the game puts its "
                           "own plate back.")
    b8 = (left.ljust(3) + "  " + right).encode("ascii")
    if b8.rstrip(b" ") == PLACEHOLDER:
        raise VehicleError("That is the game's placeholder plate; pick another.")
    return b8


def _plate_state(v, r):
    """(record index, plate text, why it can't change or None) for a garage car's row."""
    key = v.col(2, V_KEY)[r["pos"]] & M32
    if not key:
        return None, None, "the game hasn't written a record for this car yet"
    if sum(1 for x in v.col(2, V_KEY) if x & M32 == key) != 1:
        return None, None, "its record is shared with another car"
    rn = v.record_of(key)
    raw = _record_raw(v.records[rn]) if rn is not None else None
    tl = record_tlvs(raw) if raw is not None else None
    p = record_plate(raw) if raw is not None else None
    if tl is None or p is None:
        return None, None, "its record isn't laid out the way the game writes one"
    text = plate_text(p[1])
    if [x[0] for x in tl] != [PLATE_TAG]:
        return rn, text, "the game has stored this car's state in its record, so it would put its own plate back"
    if text is None:
        return rn, None, "the game hasn't given this car a plate yet"
    return rn, text, None


def plates(session):
    """{guid: {"plate", "editable", "why"}} for every car parked in a garage spot."""
    v = _View(session)
    out = {}
    for c in cars(session):
        _rn, text, why = _plate_state(v, v.by_guid[int(c["guid"])])
        out[c["guid"]] = {"plate": " ".join(text.split()) if text else None, "editable": why is None, "why": why}
    return out


def set_plate(session, guid, text):
    """Write a new plate into a parked car's record (only the 8 plate bytes and the record's CRC change). -> log lines."""
    b8 = plate_bytes(text)
    v = _View(session)
    r = v.by_guid.get(int(guid))
    mine = next((c for c in cars(session) if c["guid"] == str(int(guid))), None) if r else None
    if mine is None:
        raise VehicleError("Only cars parked in a garage spot can get a new plate.")
    rn, old, why = _plate_state(v, r)
    if why:
        raise VehicleError("This car's plate can't be changed: %s." % why)
    raw = _record_raw(v.records[rn])
    off = record_plate(raw)[0]
    new_raw = raw[:off] + b8 + raw[off + PLATE_LEN:]
    new_crc = zlib.crc32(new_raw) & M32
    if new_raw == raw:
        raise VehicleError("The car already has that plate.")
    vt = session.cur[v.i_veh]
    sp = _Spans(vt).span
    rpath = (CODE, "$0x%08x" % SEC_VEH, K_RECORDS, rn)
    for a, b, nb in sorted([(*sp[rpath + (K_REC_CRC,)], str(new_crc).encode()),
                            (*sp[rpath + (K_REC_BYTES, "$data")],
                             b"[" + b",".join(str(c).encode() for c in new_raw) + b"]")], reverse=True):
        vt = vt[:a] + nb + vt[b:]
    nrec = json.loads(vt)[CODE]["$0x%08x" % SEC_VEH][K_RECORDS]
    if len(nrec) != len(v.records) or any(a != b for n, (a, b) in enumerate(zip(nrec, v.records)) if n != rn) or \
            _record_raw(nrec[rn]) != new_raw or {k: x for k, x in nrec[rn].items() if k not in (K_REC_CRC, K_REC_BYTES)} != \
            {k: x for k, x in v.records[rn].items() if k not in (K_REC_CRC, K_REC_BYTES)}:
        raise VehicleError("the new plate doesn't read back; nothing was changed")
    session.cur[v.i_veh] = vt
    session._tok.pop(v.i_veh, None)
    return ["%s (garage spot %d): plate %s is now %s. Load the save in game to see it." % (
        mine["label"], mine["spot"], " ".join(old.split()), " ".join(b8.decode().split()))]
