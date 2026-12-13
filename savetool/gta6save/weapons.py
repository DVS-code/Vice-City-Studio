"""Add a weapon: give Lucia or Jason a weapon they don't have, written the way the game writes a weapon it gives you.

Changed, in the character's own inventory (section d3f59a5e, InventoryId 0xC0000002 Lucia / 0xC0000003 Jason):
  * the weapons list (sub-list 3, 14 columns): one row under the character's weapon_container, at
    slotid_owned_weapons_0: Quantities 1, EquippedFlags false, DamageModes 0, AttachPoints 0xFFFFFFFF, $0x73d707b5 0,
    Locations 0, SourceLocations = the character's InventoryId, IsFavouriteFlags true, $0x0882cd47 true,
    $0x590ad213 false. A grenade or sticky bomb sits at slotid_unowned_weapons_0 with Locations = the InventoryId and
    SourceLocations 0;
  * the main list: the weapon's kit under the weapon row and its default parts under the kit, each holding 1 and
    equipped (data/weapons.json). A grenade or sticky bomb instead gets the ammo row the game adds with it, under the
    character row: 5 grenades, 4 sticky bombs;
  * ParentGuids: the weapon_container, the new weapon and its kit when they have rows under them;
  * Items: (row << 4) | list for every new row;
  * OwnedWeaponsHistory: the weapon in its sorted place (not for the grenade or sticky bomb, which the game leaves out).
Not changed: money, purchase stats, the unlock catalog, the weapon compendium, ammo of other types. A weapon that is
anywhere in the character's weapons list already (also a stored copy) isn't offered again.

Every write is checked: before, the inventory must follow the game's rules (registrations, unique GUIDs, one character
row with one weapon container, a sorted history); after, it must be the old inventory plus exactly the planned rows.
Row recipes: Save Garage engine/guns.py, gundata.py and gunvariants.py by NotHGM (GPL-3.0 with the NOTICE terms),
modified; see tools/build_weapons.py.
"""
from __future__ import annotations

import json
import os
import random

from .crypto import joaat
from .paths import PKG
from .unlocks import CODE, LISTS, K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG, K_ITEMS, K_PARENTS, P_INVS, \
    ITEM_LIMIT, ITEM_RESERVE, Unlocks, UnlockError, _Spans, _col, _col_path

J = lambda s: joaat(s.encode())  # noqa: E731
M32 = 0xFFFFFFFF
SEC_INV = 0xD3F59A5E
K_INV_ID, K_HISTORY = "$0x3e226822", "$0x62edb0ef"
W_DAMAGE, W_ATTACH, W_X73, W_LOC, W_SRC, W_FAV, W_X08, W_X59 = (
    "$0x4b22373a", "$0xc0251e62", "$0x73d707b5", "$0xce559722", "$0x37cd3fc1", "$0xc84eb3e9", "$0x0882cd47", "$0x590ad213")
MAIN_COLUMNS = (K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG)
WEAPON_COLUMNS = MAIN_COLUMNS + (W_DAMAGE, W_ATTACH, W_X73, W_LOC, W_SRC, W_FAV, W_X08, W_X59)
MAIN, WEAPONS, CHARLIST = LISTS[0], LISTS[2], LISTS[4]
CHARS = {"Lucia": 0xC0000002, "Jason": 0xC0000003}
SEEN = {"Lucia": "L", "Jason": "J"}
ROOT_ITEM = J("character")
ROOT_SLOT = {"Lucia": J("slotid_character_0"), "Jason": J("slotid_character_1")}
CONTAINER, CONTAINER_SLOT = J("weapon_container"), J("slotid_weapon_container")
OWNED_SLOT, UNOWNED_SLOT, AMMO_SLOT = J("slotid_owned_weapons_0"), J("slotid_unowned_weapons_0"), J("slotid_ammo")
UNARMED = J("weaponspec_unarmed_default")


class WeaponError(ValueError):
    pass


_DATA = None


def data():
    global _DATA
    if _DATA is None:
        with open(os.path.join(PKG, "data", "weapons.json"), encoding="utf-8") as f:
            _DATA = json.load(f)
    return _DATA


def weapons():
    return {int(w["id"], 16): w for w in data()["weapons"]}


def rows_of(w):
    """Inventory rows one weapon adds (each takes an Items entry)."""
    if "thrown" in w:
        return 2
    return 1 + (0 if w["kit"] is None else 1 + len(w["parts"]))


# ------------------------------------------------------------------ reading
def _inventories(session):
    i = next((b.index for b in session.doc.blocks if b.hash == SEC_INV), None)
    if i is None:
        raise WeaponError("this save has no inventory")
    root = json.loads(session.cur[i])
    for k in P_INVS:
        root = root[k]
    return i, root


def _find(invs, who):
    n = [k for k, inv in enumerate(invs) if isinstance(inv.get(K_INV_ID), int) and inv[K_INV_ID] & M32 == CHARS[who]]
    if len(n) != 1:
        raise WeaponError("%s's inventory isn't in this save" % who)
    return n[0]


def _view(inv, who):
    """What an add needs from one character's inventory, after checking its shape. Raises WeaponError."""
    for k in (K_ITEMS, K_PARENTS, K_HISTORY) + LISTS:
        if k not in inv:
            raise WeaponError("%s's inventory isn't laid out as expected" % who)
    if tuple(inv[MAIN]) != MAIN_COLUMNS or tuple(inv[WEAPONS]) != WEAPON_COLUMNS:
        raise WeaponError("%s's weapons list isn't laid out as expected" % who)
    rows = []
    for t, lk in enumerate(LISTS, 1):
        L = inv[lk]
        g, p, it, sl = (_col(L, k) for k in (K_GUID, K_PARENT, K_ITEM, K_SLOT))
        if any(len(_col(L, k)) != len(g) for k in L):
            raise WeaponError("%s's inventory has uneven columns" % who)
        rows += [{"list": t, "pos": r, "guid": g[r], "parent": p[r], "item": it[r] & M32, "slot": sl[r] & M32}
                 for r in range(len(g))]
    parents = _col(inv, K_PARENTS)
    for r in rows:
        if not 0 <= r["parent"] < len(parents):
            raise WeaponError("%s's inventory has a row with no parent" % who)
        r["pguid"] = parents[r["parent"]]
    roots = [r for r in rows if r["list"] == 5 and r["item"] == ROOT_ITEM and r["slot"] == ROOT_SLOT[who]]
    if len(roots) != 1:
        raise WeaponError("%s's character row isn't in the inventory" % who)
    conts = [r for r in rows if r["list"] == 1 and r["item"] == CONTAINER and r["slot"] == CONTAINER_SLOT]
    if len(conts) != 1 or conts[0]["pguid"] != roots[0]["guid"]:
        raise WeaponError("%s has no single weapon container" % who)
    hist = inv[K_HISTORY]
    if not isinstance(hist, list) or not all(isinstance(x, dict) and set(x) == {"$data"} and isinstance(x["$data"], str)
                                             for x in hist):
        raise WeaponError("%s's weapon history isn't laid out as expected" % who)
    history = [int(x["$data"], 16) for x in hist]
    if history != sorted(set(history)):
        raise WeaponError("%s's weapon history isn't in the game's order" % who)
    return {"rows": rows, "parents": parents, "items": _col(inv, K_ITEMS), "history": history,
            "root": roots[0]["guid"], "container": conts[0]["guid"],
            "weapons": {r["item"] for r in rows if r["list"] == 3},
            "ammo": {r["item"] for r in rows if r["list"] == 1 and r["slot"] == AMMO_SLOT and r["pguid"] == roots[0]["guid"]}}


def _state(w, view):
    """'owned', 'can_add', or 'ammo_only' (a grenade or sticky bomb ammo row without its weapon row; left alone)."""
    if int(w["id"], 16) in view["weapons"]:
        return "owned"
    if "thrown" in w and int(w["thrown"][0], 16) in view["ammo"]:
        return "ammo_only"
    return "can_add"


def status(session):
    """Per character: the weapons it has, the ones that can be added (with 'experimental' when no game-written save
    showed that weapon on that character in this shape), and the catalogue weapons nobody can be given yet."""
    i, invs = _inventories(session)
    cat = data()["weapons"]
    known = weapons()
    out = []
    for who in CHARS:
        c = {"who": who, "problem": None, "owned": [], "addable": [], "free": None}
        try:
            view = _view(invs[_find(invs, who)], who)
        except WeaponError as e:
            c["problem"] = str(e)
            out.append(c)
            continue
        c["free"] = max(0, ITEM_LIMIT - ITEM_RESERVE - len(view["items"]))
        for h in sorted(view["weapons"] - {UNARMED}):
            w = known.get(h)
            c["owned"].append({"id": "%08x" % h, "label": w["label"] if w else None, "kind": w["kind"] if w else None})
        for w in cat:
            if _state(w, view) == "can_add":
                c["addable"].append({"id": w["id"], "label": w["label"], "kind": w["kind"], "rows": rows_of(w),
                                     "experimental": SEEN[who] not in w["seen"], "thrown": "thrown" in w})
        out.append(c)
    return {"characters": out, "unavailable": data()["unavailable"]}


# ------------------------------------------------------------------ writing
def _enc(vals, v):
    """A 32-bit value in the column's own spelling (some saves write these columns signed)."""
    return str(v - (1 << 32) if v >= 1 << 31 and any(isinstance(x, int) and x < 0 for x in vals) else v)


def _flag(vals, b):
    return ("true" if b else "false") if all(isinstance(x, bool) for x in vals) else ("1" if b else "0")


def add(session, who, ids):
    """Give `who` ("Lucia" / "Jason") the weapons `ids` (hex ids from status()). All or nothing. Returns the log."""
    if who not in CHARS:
        raise WeaponError("pick Lucia or Jason")
    known = weapons()
    want = []
    for x in ids or ():
        try:
            h = int(str(x), 16)
        except ValueError:
            raise WeaponError("not a weapon id: %s" % x) from None
        if h not in known:
            raise WeaponError("weapon %08x can't be added" % h)
        if known[h] not in want:
            want.append(known[h])
    if not want:
        raise WeaponError("pick a weapon to add")
    try:
        Unlocks(session).check()
    except UnlockError as e:
        raise WeaponError("the save's inventory already breaks a game rule (%s); nothing added" % e) from None
    i, invs = _inventories(session)
    n = _find(invs, who)
    inv = invs[n]
    view = _view(inv, who)
    log = []
    for w in want:
        st = _state(w, view)
        if st != "can_add":
            raise WeaponError("%s already has the %s" % (who, w["label"]) if st == "owned" else
                              "%s has %s ammo without the weapon; left alone" % (who, w["label"]))
    need = sum(rows_of(w) for w in want)
    if len(view["items"]) + need > ITEM_LIMIT - ITEM_RESERVE:
        raise WeaponError("not enough free inventory rows for %d new rows" % need)

    used = {r["guid"] for r in view["rows"]} | set(view["parents"])
    rnd = random.SystemRandom()

    def guid():
        g = rnd.randrange(1 << 60, 1 << 63)
        while g in used:
            g = rnd.randrange(1 << 60, 1 << 63)
        used.add(g)
        return g
    parents = list(view["parents"])

    def pidx(g):
        if g not in parents:
            parents.append(g)
        return parents.index(g)
    main_cols = {k: _col(inv[MAIN], k) for k in MAIN_COLUMNS}
    w_cols = {k: _col(inv[WEAPONS], k) for k in WEAPON_COLUMNS}
    nmain, nweap = len(main_cols[K_GUID]), len(w_cols[K_GUID])
    new_main = {k: [] for k in MAIN_COLUMNS}
    new_w = {k: [] for k in WEAPON_COLUMNS}
    regs, history = [], []

    def main_row(g, parent, item, slot, qty, eq):
        for k, v in ((K_GUID, str(g)), (K_PARENT, str(parent)), (K_ITEM, _enc(main_cols[K_ITEM], item)),
                     (K_SLOT, _enc(main_cols[K_SLOT], slot)), (K_QTY, str(qty)), (K_FLAG, _flag(main_cols[K_FLAG], eq))):
            new_main[k].append(v)
        regs.append(str(((nmain + len(new_main[K_GUID]) - 1) << 4) | 1))

    for w in want:
        h, thrown = int(w["id"], 16), "thrown" in w
        g = guid()
        cidx = pidx(view["container"])
        vals = {K_GUID: str(g), K_PARENT: str(cidx), K_ITEM: _enc(w_cols[K_ITEM], h),
                K_SLOT: _enc(w_cols[K_SLOT], UNOWNED_SLOT if thrown else OWNED_SLOT), K_QTY: "1",
                K_FLAG: _flag(w_cols[K_FLAG], False), W_DAMAGE: "0", W_ATTACH: _enc(w_cols[W_ATTACH], M32), W_X73: "0",
                W_LOC: _enc(w_cols[W_LOC], CHARS[who] if thrown else 0), W_SRC: _enc(w_cols[W_SRC], 0 if thrown else CHARS[who]),
                W_FAV: _flag(w_cols[W_FAV], True), W_X08: _flag(w_cols[W_X08], True), W_X59: _flag(w_cols[W_X59], False)}
        for k in WEAPON_COLUMNS:
            new_w[k].append(vals[k])
        regs.append(str(((nweap + len(new_w[K_GUID]) - 1) << 4) | 3))
        if thrown:
            ammo, amount = w["thrown"]
            main_row(guid(), pidx(view["root"]), int(ammo, 16), AMMO_SLOT, amount, False)
        elif w["kit"] is not None:
            kg = guid()
            main_row(kg, pidx(g), int(w["kit"], 16), int(w["kit_slot"], 16), 1, True)
            for part, slot in w["parts"]:
                main_row(guid(), pidx(kg), int(part, 16), int(slot, 16), 1, True)
        if not thrown and h not in view["history"]:
            history.append(h)
        k = rows_of(w)
        log.append("%s: added the %s (%d row%s)%s" % (who, w["label"], k, "" if k == 1 else "s",
                                                       "" if SEEN[who] in w["seen"] else ", experimental"))

    text = session.cur[i]
    sp = _Spans(text)
    edits = []
    ipath = P_INVS + (n,)

    def append(path, values):
        if not values:
            return
        a, b = sp.span[tuple(path)]
        if text[a] != 0x5B:
            raise WeaponError("expected a list at %s" % "/".join(map(str, path)))
        empty = text[a + 1:b - 1].strip() == b""
        edits.append((b - 1, b - 1, (("" if empty else ",") + ",".join(values)).encode()))
    for k in MAIN_COLUMNS:
        append(_col_path(inv[MAIN], ipath + (MAIN,), k), new_main[k])
    for k in WEAPON_COLUMNS:
        append(_col_path(inv[WEAPONS], ipath + (WEAPONS,), k), new_w[k])
    append(_col_path(inv, ipath, K_ITEMS), regs)
    append(_col_path(inv, ipath, K_PARENTS), [str(g) for g in parents[len(view["parents"]):]])
    if history:
        hp = ipath + (K_HISTORY,)
        a, b = sp.span[hp]
        old = {view["history"][k]: text[slice(*sp.span[hp + (k,)])].decode() for k in range(len(view["history"]))}
        merged = sorted(set(view["history"]) | set(history))
        edits.append((a, b, ("[" + ",".join(old.get(x) or '{"$data":"0x%08x"}' % x for x in merged) + "]").encode()))

    edits.sort(key=lambda x: (x[0], x[1]))
    for x, y in zip(edits, edits[1:]):
        if y[0] < x[1]:
            raise WeaponError("overlapping edits")
    buf = text
    for a, e, nb in reversed(edits):
        buf = buf[:a] + nb + buf[e:]
    snap = session.cur[i]
    session.cur[i] = buf
    session._tok.pop(i, None)
    try:
        _verify(session, n, who, inv, view, want, need, history)
    except Exception:
        session.cur[i] = snap
        session._tok.pop(i, None)
        raise
    return log


def _verify(session, n, who, old_inv, old_view, want, need, history):
    """The new inventory is the old one plus exactly the planned rows, registrations, parents and history entries."""
    try:
        Unlocks(session).check()
    except UnlockError as e:
        raise WeaponError("the edit didn't check out (%s); nothing changed" % e) from None
    _, invs = _inventories(session)
    new = invs[n]
    nv = _view(new, who)
    if list(new) != list(old_inv) or any(new[k] != old_inv[k] for k in new if k not in LISTS + (K_ITEMS, K_PARENTS, K_HISTORY)):
        raise WeaponError("the edit touched more than the weapon rows; nothing changed")
    for lk in LISTS:
        for k in old_inv[lk]:
            o, z = _col(old_inv[lk], k), _col(new[lk], k)
            if z[:len(o)] != o or (lk not in (MAIN, WEAPONS) and z != o):
                raise WeaponError("the edit changed an existing row; nothing changed")
    if nv["items"][:len(old_view["items"])] != old_view["items"] or len(nv["items"]) != len(old_view["items"]) + need:
        raise WeaponError("the new rows aren't registered as planned; nothing changed")
    if nv["parents"][:len(old_view["parents"])] != old_view["parents"]:
        raise WeaponError("the parent list changed; nothing changed")
    with_kids = {r["pguid"] for r in nv["rows"]}
    if any(g not in with_kids for g in nv["parents"]):
        raise WeaponError("a parent entry has nothing under it; nothing changed")
    added = [r for r in nv["rows"] if r["guid"] not in {x["guid"] for x in old_view["rows"]}]
    if len(added) != need or sum(r["list"] == 3 for r in added) != len(want):
        raise WeaponError("the wrong number of rows was added; nothing changed")
    for w in want:
        if _state(w, nv) != "owned":
            raise WeaponError("the %s didn't read back; nothing changed" % w["label"])
    if nv["history"] != sorted(set(old_view["history"]) | set(history)):
        raise WeaponError("the weapon history didn't read back; nothing changed")
