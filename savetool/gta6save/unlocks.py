"""Unlocks: cheats, Progression challenges, clothing, tattoos and shop unlocks.

Everything here is written the way the game writes it, worked out from 11 real saves (PS5, Xbox, PC build); see
docs/12-unlocks.md. Edits are exact text splices into the section JSON, then re-parsed and checked.

  Unlock catalog   sections 0x6df5d2cf / 0x7f587594 (one list in two halves): UnlockItemHashArray + one state byte each
                   (UnlockItemPackedDataArray). 0 = locked; 15 = available (bought or buyable); bit 2 = a cheat unlocked.
  Cheats           state |= 2 on the cheat's entry + its tracker in challenge set d6d53427 completed (isComplete true,
                   pSaveParam -> the empty parameter). Mapping and PS5 test: EizoVoid, GTA-VI-61-CheatCodes-Unlocker
                   (GPL-3.0). The shared story marker (|= 2) lets cheats be used before the ending. The 62nd, Super Jump,
                   is Save Garage's find (not PS5-tested; left out of a save whose catalog lacks it).
  Challenges       8 menu sets x 10; counters challengescompleted.<set> and the total (int32, story000) plus
                   totalprogressmade.challengescompleted = float32(total / 70 * 100), capped at 100. Open trackers whose
                   score mirrors a counter follow it.
  Clothing         rows in the character's inventory sub-list 3 under the 'wardrobe' row: qty 1, not equipped,
                   registered as (row << 4) | 4. Only names confirmed by a real save are offered.
  Tattoos          main-list rows under 'wardrobe' in slot slotid_tattoo, registered (row << 4) | 1.
  Full wardrobe    the same rows for every garment and tattoo in data/wardrobe.json (tools/build_wardrobe.py: Save
                   Garage's item catalogue merged with ours). Items only seen in edited saves may be dropped by the game.
"""
from __future__ import annotations

import json
import os
import random
import struct

from .crypto import joaat
from .paths import PKG

J = lambda s: joaat(s.encode())  # noqa: E731
M32 = 0xFFFFFFFF
CODE = "$0x7a47cb05"
SEC_INV, SEC_STATS, SEC_CHAL = 0xD3F59A5E, 0x0635CBD9, 0x3000010D
CATALOGS = (0x6DF5D2CF, 0x7F587594)
K = lambda name: "$0x%08x" % J(name)  # noqa: E731
BUCKME_FREEZE = 0x35FBEA7B       # catalog entry that freezes the BuckMe account while it isn't 0: never switch it on
K_CAT_IDS, K_CAT_STATES = K("UnlockItemHashArray"), K("UnlockItemPackedDataArray")
K_SETS, K_SETID, K_LIST = K("savedChallengeSets"), K("challengeSetId"), K("savedChallenges")
K_PARAM, K_CID, K_DONE = K("pSaveParam"), K("challengeId"), K("isComplete")
K_SCORE = "$0x7f35e4f5"           # the tracked value inside a tracker's parameter
K_SOURCE = "$0x371c022c"          # {BaseId, ItemId, Scope} of the stat it follows
K_SRC_BASE, K_SRC_ITEM, K_SRC_SCOPE = "$0xf489d8ba", "$0xf50c1b43", "$0x24d122e8"
P_INVS = (CODE, "$0xd3f59a5e", "$0x789bdd41")
LISTS = ("$0xfc8f2620", "$0x6ebbccb1", "$0xc500ddf4", "$0x9098d12e", "$0x1085013f")   # registration tag = index + 1
K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG = ("$0xb4bfeab1", "$0xc5730137", "$0xbe8e255c", "$0x12ae4287",
                                                   "$0xe3fead7a", "$0x63b44f39")
K_PARENTS, K_ITEMS = "$0xd558e4da", "$0xabb1e011"
ITEM_LIMIT, ITEM_RESERVE = 4095, 300
P_STATS = (CODE, "$0x0635cbd9")
S_BASE, S_QUAL, S_OWNER, S_VAL = "$0x92f37a48", "$0x4d20ff5b", "$0x46be9d78", "$0x450ce2f0"
T_BASE, T_QUAL, T_OWNER = "$0x50983a95", "$0x592f1d24", "$0xe93457ea"
G_INT32, G_FLOAT = "$0x085ee24c", "$0x0d49085d"
WARDROBE, SLOT_TATTOO = J("wardrobe"), J("slotid_tattoo")
STORY000, CHALLENGES_DONE, TOTAL_PROGRESS = J("story000"), J("challengescompleted"), J("totalprogressmade")
CHAR = {"L": 0, "J": 1}
NOT_SHOP = ("mission", "placeholder", "fee", "document", "character", "base", "sp", "currency", "bank", "container",
            "wardrobe", "property", "garage", "vehicle", "vehiclespec")


class UnlockError(ValueError):
    pass


_DATA = None
_WARDROBE = None


def data():
    global _DATA
    if _DATA is None:
        with open(os.path.join(PKG, "data", "unlocks.json"), encoding="utf-8") as f:
            _DATA = json.load(f)
    return _DATA


def wardrobe():
    """Full wardrobe catalogue: {"garments": [{h, s, c, src, story}], "tattoos": [{h, c, src}]}."""
    global _WARDROBE
    if _WARDROBE is None:
        with open(os.path.join(PKG, "data", "wardrobe.json"), encoding="utf-8") as f:
            _WARDROBE = json.load(f)
    return _WARDROBE


def _full_garments(ch, inferred=False, story_done=False):
    return [g for g in wardrobe()["garments"] if g["c"] == ch and (inferred or g["src"] != "inferred")
            and (story_done or not g["story"])]


def _full_tattoos(ch):
    return [t["h"] for t in wardrobe()["tattoos"] if t["c"] == ch]


# ------------------------------------------------------------------ JSON value spans
class _Spans:
    """Byte span of every value in a JSON text, by path (keys and list indices)."""

    def __init__(self, text: bytes):
        self.t, self.span = text, {}
        i = self._value(self._ws(0), ())
        if self._ws(i) != len(text):
            raise UnlockError("unexpected text after the section")

    def _ws(self, i):
        t = self.t
        while i < len(t) and t[i] in b" \t\r\n":
            i += 1
        return i

    def _string_end(self, i):
        t = self.t
        i += 1
        while True:
            c = t[i]
            if c == 0x5C:
                i += 2
            elif c == 0x22:
                return i + 1
            else:
                i += 1

    def _value(self, i, path):
        t, c = self.t, self.t[i]
        start = i
        if c == 0x7B:                                    # {
            i = self._ws(i + 1)
            if t[i] == 0x7D:
                i += 1
            else:
                while True:
                    ke = self._string_end(i)
                    key = json.loads(t[i:ke])
                    i = self._ws(ke)
                    i = self._value(self._ws(i + 1), path + (key,))     # skip ':'
                    i = self._ws(i)
                    if t[i] == 0x2C:
                        i = self._ws(i + 1)
                        continue
                    i += 1                               # }
                    break
        elif c == 0x5B:                                  # [
            i = self._ws(i + 1)
            if t[i] == 0x5D:
                i += 1
            else:
                n = 0
                while True:
                    i = self._ws(self._value(i, path + (n,)))
                    n += 1
                    if t[i] == 0x2C:
                        i = self._ws(i + 1)
                        continue
                    i += 1                               # ]
                    break
        elif c == 0x22:
            i = self._string_end(i)
        else:
            while i < len(t) and t[i] not in b",]} \t\r\n":
                i += 1
        self.span[path] = (start, i)
        return i


def _col_path(obj, path, key):
    """Path of a column's list (columns are either bare lists or {"$content":..., "$data":[...]})."""
    v = obj.get(key)
    return path + (key, "$data") if isinstance(v, dict) else path + (key,)


def _col(obj, key):
    v = obj.get(key)
    return (v.get("$data") or []) if isinstance(v, dict) else (v or [])


def _f32(x):
    return "%.6f" % struct.unpack("<f", struct.pack("<f", x))[0]


class Unlocks:
    def __init__(self, session):
        self.s = session
        self.idx = {b.hash: b.index for b in session.doc.blocks}
        self.d = data()

    # ------------------------------------------------------------------ reading
    def _json(self, sec):
        return json.loads(self.s.cur[self.idx[sec]])

    def catalog(self):
        """{hash: (section, position, state)} over both halves of the unlock catalog."""
        out = {}
        for sec in CATALOGS:
            if sec not in self.idx:
                raise UnlockError("this save has no unlock catalog")
            c = self._json(sec)[CODE]["$0x%08x" % sec]
            ids, st = _col(c, K_CAT_IDS), _col(c, K_CAT_STATES)
            if len(ids) != len(st):
                raise UnlockError("the unlock catalog is damaged (uneven lists)")
            for p, (h, v) in enumerate(zip(ids, st)):
                out[h & M32] = (sec, p, v & 0xFF)
        return out

    def _inv(self, n):
        root = self._json(SEC_INV)
        for k in P_INVS:
            root = root[k]
        return root[n]

    def owned(self, n):
        inv = self._inv(n)
        return {x & M32 for lk in LISTS for x in _col(inv.get(lk) or {}, K_ITEM)}

    def _sets(self):
        return self._json(SEC_CHAL)[CODE]["$0x%08x" % SEC_CHAL][K_SETS]

    def status(self):
        cat = self.catalog()
        d = self.d
        untested = set(d.get("untested_cheats", ()))
        cheats = [{"name": n, "buttons": b, "unlocked": bool(cat.get(u, (0, 0, 0))[2] & 2), "tested": u not in untested,
                   "present": u in cat} for n, u, _t, b in d["cheats"]]
        sets = {int(st[K_SETID]["$data"], 16): st[K_LIST] for st in self._sets()}
        chal = [{"name": name, "done": sum(bool(r[K_DONE]) for r in sets.get(sid, [])), "of": len(sets.get(sid, []))}
                for sid, name in d["challenge_sets"]]
        out = {"cheats": cheats, "storyMarker": cat.get(d["story_marker"], (0, 0, None))[2],
               "challenges": chal, "characters": {}}
        names = d["catalog_names"]
        locked = [h for h, (_, _, v) in cat.items() if v == 0]
        out["shop"] = {"lockedNamedClothing": sum(1 for h in locked if names.get("%08x" % h, "").startswith("garment_")),
                       "lockedAll": len(self._shop_targets(cat))}
        story_done = cat.get(d["story_marker"], (0, 0, 0))[2] & 13 == 13
        for ch, n in CHAR.items():
            have = self.owned(n)
            g = [x for x in d["garments"] if x["c"] == ch]
            items = _col(self._inv(n), K_ITEMS)
            full, tat = _full_garments(ch, story_done=story_done), _full_tattoos(ch)
            out["characters"][ch] = {
                "wardrobeTotal": len(full),
                "wardrobeOwned": sum(1 for x in full if x["h"] in have),
                "wardrobeAddable": sum(1 for x in full if x["h"] not in have),
                "wardrobeInferredAddable": sum(1 for x in _full_garments(ch, inferred=True, story_done=story_done)
                                               if x["h"] not in have) - sum(1 for x in full if x["h"] not in have),
                "tattoosTotal": len(tat),
                "tattoosAllAddable": sum(1 for h in tat if h not in have),
                "clothingOwned": sum(1 for x in g if x["h"] in have),
                "clothingAddable": sum(1 for x in g if x["h"] not in have and x["how"] == "seen"),
                "clothingAddableInferred": sum(1 for x in g if x["h"] not in have and x["how"] == "family"),
                "tattoosOwned": sum(1 for h in d["tattoos"].get(ch, []) if h in have),
                "tattoosAddable": sum(1 for h in d["tattoos"].get(ch, []) if h not in have),
                "freeRows": max(0, ITEM_LIMIT - ITEM_RESERVE - len(items))}
        return out

    def _shop_targets(self, cat):
        d, names = self.d, self.d["catalog_names"]
        skip = {u for _, u, _, _ in d["cheats"]} | {d["story_marker"], BUCKME_FREEZE}
        out = []
        for h, (_, _, v) in cat.items():
            if v != 0 or h in skip:
                continue
            n = names.get("%08x" % h, "")
            if n and n.split("_")[0] in NOT_SHOP:
                continue
            out.append(h)
        return out

    # ------------------------------------------------------------------ writing
    def apply(self, opts):
        """opts: cheats, story_flag, challenges, clothes {'L','J'}, inferred, tattoos {'L','J'}, wardrobe_all {'L','J'},
        tattoos_all {'L','J'}, shop_clothes, shop_all. Returns a list of log lines. All or nothing."""
        self._edits = {}          # section index -> [(start, end, bytes)]
        self._spans = {}
        log = []
        cat = self.catalog()
        states = {}               # hash -> new state

        def bump(h, mask):
            if h in cat and h != BUCKME_FREEZE:
                old = states.get(h, cat[h][2])
                if old | mask != old:
                    states[h] = old | mask

        complete = set()          # (set id, challenge id) to complete
        sets = self._sets()
        if opts.get("cheats"):
            newly, untested, skipped = 0, set(self.d.get("untested_cheats", ())), []
            for name, u, t, _ in self.d["cheats"]:
                if u not in cat:
                    if u in untested:       # a newer find (Super Jump): left out of a save that lacks it, not a refusal
                        skipped.append(name)
                        continue
                    raise UnlockError("cheat %s isn't in this save's unlock catalog" % name)
                newly += not cat[u][2] & 2
                bump(u, 2)
                complete.add((self.d["cheat_set"], t))
            n = len(self.d["cheats"]) - len(skipped)
            log.append("Cheats: %d newly unlocked (all %d now)" % (newly, n) if newly else "Cheats: all %d were already unlocked" % n)
            for name in skipped:
                log.append("Cheats: %s isn't in this save, so it was left out" % name)
        if opts.get("story_flag") and not cat.get(self.d["story_marker"], (0, 0, 2))[2] & 2:
            bump(self.d["story_marker"], 2)
            log.append("Cheats usable before the story ends")
        if opts.get("challenges"):
            for sid, name in self.d["challenge_sets"]:
                st = next((x for x in sets if int(x[K_SETID]["$data"], 16) == sid), None)
                if st is None:
                    raise UnlockError("challenge category %s is missing from this save" % name)
                for r in st[K_LIST]:
                    if not r[K_DONE]:
                        complete.add((sid, int(r[K_CID]["$data"], 16)))
        self._challenges(sets, complete, log)

        names = self.d["catalog_names"]
        if opts.get("shop_clothes"):
            n0 = 0
            for h, (_, _, v) in cat.items():
                if v == 0 and names.get("%08x" % h, "").startswith("garment_"):
                    bump(h, 15); n0 += 1
            if n0:
                log.append("Shops: %d locked clothing items made available" % n0)
        if opts.get("shop_all"):
            t = self._shop_targets(cat)
            for h in t:
                bump(h, 15)
            if t:
                log.append("Shops (experimental): %d locked catalog entries made available" % len(t))

        full_w, full_t = set(opts.get("wardrobe_all") or ()), set(opts.get("tattoos_all") or ())
        for ch in sorted(set(opts.get("clothes") or ()) - full_w):      # the full wardrobe holds these too
            want = [g for g in self.d["garments"] if g["c"] == ch and (g["how"] == "seen" or opts.get("inferred"))]
            added = self._add_rows(CHAR[ch], 3, [(g["h"], g["s"]) for g in want], log,
                                   "%s: clothing" % ("Lucia" if ch == "L" else "Jason"))
            for h in added:
                if h in cat and cat[h][2] & 15 not in (14, 15):
                    bump(h, 15)
        for ch in sorted(set(opts.get("tattoos") or ()) - full_t):
            added = self._add_rows(CHAR[ch], 0, [(h, SLOT_TATTOO) for h in self.d["tattoos"].get(ch, [])], log,
                                   "%s: tattoos" % ("Lucia" if ch == "L" else "Jason"))
            for h in added:
                if h in cat and cat[h][2] & 15 not in (14, 15):
                    bump(h, 15)
        story_done = cat.get(self.d["story_marker"], (0, 0, 0))[2] & 13 == 13
        for ch in sorted(full_w):
            want = _full_garments(ch, inferred=bool(opts.get("inferred")), story_done=story_done)
            added = self._add_rows(CHAR[ch], 3, [(g["h"], g["s"]) for g in want], log,
                                   "%s: full wardrobe" % ("Lucia" if ch == "L" else "Jason"))
            for h in added:
                if h in cat and cat[h][2] & 15 not in (14, 15):
                    bump(h, 15)
        for ch in sorted(full_t):
            added = self._add_rows(CHAR[ch], 0, [(h, SLOT_TATTOO) for h in _full_tattoos(ch)], log,
                                   "%s: all tattoos" % ("Lucia" if ch == "L" else "Jason"))
            for h in added:
                if h in cat and cat[h][2] & 15 not in (14, 15):
                    bump(h, 15)

        for h, new in states.items():
            sec, pos, _ = cat[h]
            path = (CODE, "$0x%08x" % sec, K_CAT_STATES, "$data", pos)
            self._replace(self.idx[sec], path, str(new if new < 128 else new - 256).encode())
        if states:
            log.append("Unlock catalog: %d entries changed" % len(states))
        before = dict(self.s.cur)
        try:
            self._commit()
            self.check()
            after = self.catalog()
            if any(after[h][2] != v for h, v in states.items()):
                raise UnlockError("the unlock catalog didn't read back as written")
        except Exception:
            self.s.cur.clear(); self.s.cur.update(before); self.s._tok.clear()
            raise
        return log

    def check(self):
        """Every inventory: one registration per row, numbered 0..n-1 per list with its list's tag; unique GUIDs."""
        root = self._json(SEC_INV)
        for k in P_INVS:
            root = root[k]
        for n, inv in enumerate(root):
            items = _col(inv, K_ITEMS)
            if len(items) > ITEM_LIMIT:
                raise UnlockError("inventory %d is over the 4,095 limit" % n)
            seen, guids = set(), []
            for t, lk in enumerate(LISTS, 1):
                L = inv.get(lk) or {}
                cols = [_col(L, k) for k in (K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG)]
                if len({len(c) for c in cols}) > 1:
                    raise UnlockError("inventory %d list %d has uneven columns" % (n, t))
                regs = sorted(x >> 4 for x in items if x & 15 == t)
                if regs != list(range(len(cols[0]))):
                    raise UnlockError("inventory %d list %d registrations don't match its rows" % (n, t))
                guids += cols[0]
                seen |={x for x in items if x & 15 == t}
            if len(seen) != len(items):
                raise UnlockError("inventory %d has registrations for no list" % n)
            if len(set(guids)) != len(guids):
                raise UnlockError("inventory %d has a duplicate GUID" % n)

    # .................................................................. challenges + mirrors
    def _challenges(self, sets, complete, log):
        if not complete:
            return
        i = self.idx[SEC_CHAL]
        base = (CODE, "$0x%08x" % SEC_CHAL, K_SETS)
        menu = {sid for sid, _ in self.d["challenge_sets"]}
        added = {}
        done_ids = set()
        for si, st in enumerate(sets):
            sid = int(st[K_SETID]["$data"], 16)
            for ri, r in enumerate(st[K_LIST]):
                cid = int(r[K_CID]["$data"], 16)
                if (sid, cid) in complete and not r[K_DONE]:
                    p = base + (si, K_LIST, ri)
                    self._replace(i, p + (K_DONE,), b"true")
                    self._replace(i, p + (K_PARAM,), b'{"$type":"%s"}' % self.d["empty_param"].encode())
                    done_ids.add((sid, cid))
                    if sid in menu:
                        added[sid] = added.get(sid, 0) + 1
                elif (sid, cid) in complete:
                    done_ids.add((sid, cid))
        if not added:
            return
        stats = self._json(SEC_STATS)
        for k in P_STATS:
            stats = stats[k]
        tb = [x & M32 for x in _col(stats, T_BASE)]
        tq = [x & M32 for x in _col(stats, T_QUAL)]
        to = [x & M32 for x in _col(stats, T_OWNER)]

        def row(group, b, q):
            g = stats.get(group) or {}
            B, Q, O, V = (_col(g, k) for k in (S_BASE, S_QUAL, S_OWNER, S_VAL))
            for r in range(len(V)):
                if tb[B[r]] == b and tq[Q[r]] == q and to[O[r]] == STORY000:
                    return r, V[r], _col_path(g, P_STATS + (group,), S_VAL) + (r,)
            raise UnlockError("the challenge counter %08x/%08x isn't in this save" % (b, q))

        si = self.idx[SEC_STATS]
        counters = {}            # (b, q) -> (old, new)
        total_add = 0
        for sid, n in added.items():
            _, old, p = row(G_INT32, CHALLENGES_DONE, sid)
            counters[(CHALLENGES_DONE, sid)] = (old, old + n)
            self._replace(si, p, str(old + n).encode())
            total_add += n
            name = dict((a, b) for a, b in self.d["challenge_sets"])[sid]
            log.append("Challenges: %s %d more completed" % (name, n))
        _, old, p = row(G_INT32, CHALLENGES_DONE, 0)
        counters[(CHALLENGES_DONE, 0)] = (old, old + total_add)
        self._replace(si, p, str(old + total_add).encode())
        _, _, p = row(G_FLOAT, TOTAL_PROGRESS, CHALLENGES_DONE)
        self._replace(si, p, _f32(min(100.0, (old + total_add) / 70 * 100)).encode())
        # open trackers whose score follows a changed counter
        mir = 0
        for s_i, st in enumerate(sets):
            sid = int(st[K_SETID]["$data"], 16)
            for ri, r in enumerate(st[K_LIST]):
                if r[K_DONE] or (sid, int(r[K_CID]["$data"], 16)) in done_ids:
                    continue
                for path, obj in _walk(r[K_PARAM], (CODE, "$0x%08x" % SEC_CHAL, K_SETS, s_i, K_LIST, ri, K_PARAM)):
                    src = obj.get(K_SOURCE)
                    if K_SCORE not in obj or not isinstance(src, dict):
                        continue
                    try:
                        b = int(src[K_SRC_BASE]["$data"], 16)
                        q = int(src[K_SRC_ITEM]["$data"], 16)
                        sc = int(src[K_SRC_SCOPE]["$data"], 16)
                    except (KeyError, TypeError, ValueError):
                        continue
                    c = counters.get((b, q))
                    if c and sc == STORY000 and obj[K_SCORE] == c[0]:
                        self._replace(i, path + (K_SCORE,), str(c[1]).encode())
                        mir += 1
        if mir:
            log.append("Challenges: %d open trackers follow the new counters" % mir)

    # .................................................................. inventory rows
    def _add_rows(self, n, list_no, wanted, log, label):
        """Add (item, slot) rows the character doesn't have to list LISTS[list_no], under the 'wardrobe' row."""
        inv = self._inv(n)
        have = self.owned(n)
        todo = [(h, s) for h, s in wanted if h not in have]
        if not todo:
            log.append("%s: nothing new to add" % label)
            return []
        items = _col(inv, K_ITEMS)
        free = ITEM_LIMIT - ITEM_RESERVE - len(items)
        if free <= 0:
            log.append("%s: no free inventory rows (limit 4,095); nothing added" % label)
            return []
        if len(todo) > free:
            log.append("%s: only %d of %d fit in the inventory limit" % (label, free, len(todo)))
            todo = todo[:free]
        main = inv[LISTS[0]]
        mg, mi = _col(main, K_GUID), [x & M32 for x in _col(main, K_ITEM)]
        if mi.count(WARDROBE) != 1:
            raise UnlockError("expected exactly one wardrobe row for this character")
        wg = mg[mi.index(WARDROBE)]
        parents = _col(inv, K_PARENTS)
        i = self.idx[SEC_INV]
        ipath = P_INVS + (n,)
        if wg in parents:
            pidx = parents.index(wg)
        else:
            pidx = len(parents)
            self._append(i, _col_path(inv, ipath, K_PARENTS), [str(wg)])
        lk = LISTS[list_no]
        L = inv.get(lk)
        if not isinstance(L, dict):
            raise UnlockError("inventory list is missing")
        cols = {k: _col(L, k) for k in (K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG)}
        nrows = len(cols[K_GUID])
        if any(len(v) != nrows for v in cols.values()):
            raise UnlockError("inventory columns are uneven; refusing to add rows")
        used = set(mg) | set(parents)
        for k in LISTS:
            used |= set(_col(inv.get(k) or {}, K_GUID))
        signed = {k: any(isinstance(x, int) and x < 0 for x in cols[k] + _col(main, k)) for k in (K_ITEM, K_SLOT)}
        enc = lambda k, v: str(v - (1 << 32) if signed[k] and v >= 1 << 31 else v)  # noqa: E731
        flag = "false" if all(isinstance(x, bool) for x in cols[K_FLAG] + _col(main, K_FLAG)) else "0"
        rnd = random.SystemRandom()
        new = {k: [] for k in cols}
        for h, s in todo:
            g = rnd.randrange(1 << 60, 1 << 63)
            while g in used:
                g = rnd.randrange(1 << 60, 1 << 63)
            used.add(g)
            new[K_GUID].append(str(g)); new[K_PARENT].append(str(pidx)); new[K_ITEM].append(enc(K_ITEM, h))
            new[K_SLOT].append(enc(K_SLOT, s)); new[K_QTY].append("1"); new[K_FLAG].append(flag)
        lpath = ipath + (lk,)
        for k, vals in new.items():
            self._append(i, _col_path(L, lpath, k), vals)
        tag = list_no + 1
        self._append(i, _col_path(inv, ipath, K_ITEMS), [str(((nrows + j) << 4) | tag) for j in range(len(todo))])
        log.append("%s: %d added" % (label, len(todo)))
        return [h for h, _ in todo]

    # .................................................................. splicing
    def _sp(self, i):
        if i not in self._spans:
            self._spans[i] = _Spans(self.s.cur[i])
        return self._spans[i]

    def _replace(self, i, path, new):
        a, b = self._sp(i).span[tuple(path)]
        self._edits.setdefault(i, []).append((a, b, new))

    def _append(self, i, path, values):
        sp = self._sp(i)
        a, b = sp.span[tuple(path)]
        text = self.s.cur[i]
        if text[a] != 0x5B:
            raise UnlockError("expected a list at %s" % "/".join(map(str, path)))
        empty = text[a + 1:b - 1].strip() == b""
        self._edits.setdefault(i, []).append((b - 1, b - 1, (("" if empty else ",") + ",".join(values)).encode()))

    def _commit(self):
        for i, spans in self._edits.items():
            spans.sort(key=lambda x: (x[0], x[1]))
            for a, b in zip(spans, spans[1:]):
                if b[0] < a[1]:
                    raise UnlockError("overlapping edits")
            buf = self.s.cur[i]
            for a, e, nb in reversed(spans):
                buf = buf[:a] + nb + buf[e:]
            json.loads(buf)
            self.s.cur[i] = buf
            self.s._tok.pop(i, None)
        self._edits, self._spans = {}, {}


def _walk(obj, path):
    if isinstance(obj, dict):
        yield path, obj
        for k, v in obj.items():
            yield from _walk(v, path + (k,))
    elif isinstance(obj, list):
        for n, v in enumerate(obj):
            yield from _walk(v, path + (n,))
