"""Friendly views over a save: money, stats, inventory. All writes are exact in-place scalar edits.

Layout facts (documented by the Save Garage / gta-vi-save-tools research and re-checked on the user's save):
  Inventory section 0xd3f59a5e: CodeSaveBlock.0xd3f59a5e.Inventories[n].main = parallel arrays
     Guids / ParentGuidIndices (-> ParentGuids) / ItemIds / SlotIds / Quantities / EquippedFlags.
  Money: item currency_cash (qty = dollars) inside a money box under bank_checking / bank_savings, or a wallet row
     (slot slotid_currency_cash_20000). Box capacities below; the game trims a box over capacity on load.
  Stats section 0x0635cbd9: typed groups of parallel arrays base/qual/owner index + value, name tables of hashes.
     Mirrors: int64 group base 262 = checking, 274 = cash + checking, 275 = Family Savings (per owner).
  ScriptBankLedger: history lists; the newest entry's balance mirrors the account. $0x92a8e532 is the game's queue of
     pending deposits (balance -1), whose cash sits under item 0x72151ac3. Money stats count it. We leave both alone.
  BuckMe freeze: unlock 0x35fbea7b in the unlock catalog; not 0 = the app shows the account frozen (docs/04, docs/12).
"""
from __future__ import annotations

import bisect
import json

from .crypto import joaat

J = lambda s: joaat(s.encode())  # noqa: E731
M32 = 0xFFFFFFFF

SEC_INV, SEC_STATS, SEC_LEDGER = 0xD3F59A5E, 0x0635CBD9, 0x6296C122
P_INV = ("$0x7a47cb05", "$0xd3f59a5e", "$0x789bdd41")
K_MAIN, K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY = "$0xfc8f2620", "$0xb4bfeab1", "$0xc5730137", "$0xbe8e255c", "$0x12ae4287", "$0xe3fead7a"
K_PARENTS = "$0xd558e4da"
K_FLAG, K_ITEMS = "$0x63b44f39", "$0xabb1e011"
K_SUBLISTS = ("$0x6ebbccb1", "$0xc500ddf4", "$0x9098d12e", "$0x1085013f")
ITEM_LIMIT, ITEM_RESERVE = 4095, 300
P_STATS = ("$0x7a47cb05", "$0x0635cbd9")
S_BASE, S_QUAL, S_OWNER, S_VAL = "$0x92f37a48", "$0x4d20ff5b", "$0x46be9d78", "$0x450ce2f0"
T_BASE, T_QUAL, T_OWNER = "$0x50983a95", "$0x592f1d24", "$0xe93457ea"
STAT_GROUPS = {"$0x085ee24c": "int32", "$0x0d49085d": "float", "$0x77096582": "bool", "$0x21b27639": "bool",
               "$0x456ae73c": "u8", "$0xa17a2c2b": "int16", "$0x40ee3695": "u32", "$0x97232209": "int64",
               "$0x35e4daa8": "int64"}
INT_RANGE = {"int32": (-(1 << 31), (1 << 31) - 1), "u32": (0, (1 << 32) - 1), "int64": (-(1 << 63), (1 << 63) - 1),
             "int16": (-(1 << 15), (1 << 15) - 1), "u8": (0, 255)}
MONEY_GROUP, STAT_CHECKING, STAT_CASH_CHECKING, STAT_SAVINGS = "$0x97232209", 262, 274, 275
P_LEDGER = ("$0x24d043f2", "$0x6296c122", "$0x45a134ec")
L_CHECKING, L_SAVINGS = "$0x1e1e8a08", "$0xf4a14422"
L_ENTRY, L_DELTA, L_BAL = "$0x9d8e7980", "$0xa662d8be", "$0x818f6f6d"

MONEY = J("currency_cash")
# money slot of each box (savings ones are named slotid_currency_cash_<capacity>; checking ones read from game-written rows)
BOX_SLOTS = {0x26457C8E: 0x006854CF, 0x33894998: 0x81CC2559, 0x00FC0216: 0x9E5F7B71, 0xDB44180C: 0x33AFF5CF,
             0xCFEFDCF1: J("slotid_currency_cash_5000"), 0xB84A2DA6: J("slotid_currency_cash_95000"),
             0xA61B8949: J("slotid_currency_cash_400000"), 0x6AB81283: J("slotid_currency_cash_500000"),
             0x88E64EDF: J("slotid_currency_cash_1000000")}
WALLET_BOX, WALLET_001 = J("currency_container_wallet"), J("currency_container_wallet_001")
CASH_SLOT, CASH_CAP = J("slotid_currency_cash_20000"), 20000
ACCOUNTS = {
    "checking": (J("bank_checking"), [(0x26457C8E, 15000), (0x33894998, 85000), (0x00FC0216, 400000), (0xDB44180C, 1500000)]),  # tier 4 1.5M: game-written row seen 2026-11-29  # box3 = 400k: PS5 trimmed 999,899,999 to it (2026-11-29)
    "savings": (J("bank_savings"), [(0xCFEFDCF1, 5000), (0xB84A2DA6, 95000), (0xA61B8949, 400000),
                                    (0x6AB81283, 500000), (0x88E64EDF, 1000000)]),
}

PENDING_ACCOUNT = 0x72151AC3
OVER_LIMIT_MAX = 999_999_999


# Our own structural labels (not hashes of known names).
STRUCT_LABELS = {
    0xD3F59A5E: "Inventory (section)", 0x0635CBD9: "Stats (section)", 0xFC8F2620: "MainItemList",
    0xB4BFEAB1: "Guids", 0xC5730137: "ParentGuidIndices", 0xBE8E255C: "ItemIds", 0x12AE4287: "SlotIds",
    0xE3FEAD7A: "Quantities", 0x63B44F39: "EquippedFlags", 0xABB1E011: "ItemRegistrations",
    0xD558E4DA: "ParentGuids", 0x4D20FF5B: "qualifierIds", 0x46BE9D78: "ownerIds", 0x50983A95: "StatBaseNames",
    0x592F1D24: "StatQualifierNames", 0xE93457EA: "StatOwnerNames", 0x97232209: "Stats int64",
    0x085EE24C: "Stats int32", 0x0D49085D: "Stats float", 0x77096582: "Stats bool", 0x21B27639: "Stats bool (2)",
    0x456AE73C: "Stats u8", 0xA17A2C2B: "Stats int16", 0x40EE3695: "Stats u32", 0x35E4DAA8: "Stats int64 (2)",
    0x9D8E7980: "EntryNumber", 0xA662D8BE: "Delta", 0xF4A14422: "SavingsLedger", 0x26457C8E: "Checking box 15k",
    0x33894998: "Checking box 85k", 0x00FC0216: "Checking box 400k", 0xDB44180C: "Checking box 1.5M",
    0xCFEFDCF1: "Savings box 5k", 0xB84A2DA6: "Savings box 95k", 0xA61B8949: "Savings box 400k",
    0x6AB81283: "Savings box 500k", 0x88E64EDF: "Savings box 1M",
}


class FeatureError(ValueError):
    pass


def _col(obj, key):
    """(list, path-suffix) for a column that may be {"$data":[...]} or a bare list."""
    v = obj.get(key)
    if isinstance(v, dict):
        return v.get("$data") or [], (key, "$data")
    return v or [], (key,)


class Features:
    def __init__(self, session, names):
        self.s = session
        self.names = names
        self.idx = {b.hash: b.index for b in session.doc.blocks}

    # ------------------------------------------------------------ helpers
    def _json(self, sec):
        return json.loads(self.s.cur[self.idx[sec]])

    def _pathmap(self, i):
        _, scalars = self.s.tok(i)
        return {s.path: s for s in scalars}

    def _raw(self, i, path):
        sc = self._pathmap(i).get(tuple(path))
        if sc is None:
            raise FeatureError("value not found at %s" % "/".join(map(str, path)))
        return self.s.cur[i][sc.start:sc.end].decode()

    def apply(self, edits):
        """edits: (section, path, new raw, expected old raw or None) replaces, ("ins", section, path of an array's last
        element, text to insert after it), or ("arr", section, array path, old length, new raw elements). All or nothing."""
        maps, by_sec = {}, {}
        for e in edits:
            if e[0] == "arr":
                _, i, path, n, raws = e
                pm = maps.setdefault(i, self._pathmap(i))
                a, b = pm.get(tuple(path) + (0,)), pm.get(tuple(path) + (n - 1,))
                if a is None or b is None or tuple(path) + (n,) in pm or not raws:
                    raise FeatureError("array not found at %s" % "/".join(map(str, path)))
                by_sec.setdefault(i, []).append((a.start, b.end, ",".join(raws).encode()))
                continue
            ins = e[0] == "ins"
            i, path = (e[1], e[2]) if ins else (e[0], e[1])
            pm = maps.setdefault(i, self._pathmap(i))
            sc = pm.get(tuple(path))
            if sc is None:
                raise FeatureError("value not found at %s" % "/".join(map(str, path)))
            if ins:
                by_sec.setdefault(i, []).append((sc.end, sc.end, e[3].encode()))
            else:
                cur = self.s.cur[i][sc.start:sc.end].decode()
                if e[3] is not None and cur != e[3]:
                    raise FeatureError("save changed underneath (expected %s, found %s)" % (e[3], cur))
                by_sec.setdefault(i, []).append((sc.start, sc.end, e[2].encode()))
        for i, spans in by_sec.items():
            spans.sort(key=lambda x: (x[0], x[1]))
            for a, b in zip(spans, spans[1:]):
                if b[0] < a[1]:
                    raise FeatureError("overlapping edits")
            buf = self.s.cur[i]
            for a, e, nb in reversed(spans):
                buf = buf[:a] + nb + buf[e:]
            json.loads(buf)
            self.s.cur[i] = buf
            self.s._tok.pop(i, None)
        return len(edits)

    # ------------------------------------------------------------ inventory
    def inventories(self):
        root = self._json(SEC_INV)
        invs = root
        for k in P_INV:
            invs = invs[k]
        out = []
        for n, inv in enumerate(invs):
            main = inv.get(K_MAIN) or {}
            guid, _ = _col(main, K_GUID)
            par, _ = _col(main, K_PARENT)
            item, _ = _col(main, K_ITEM)
            slot, _ = _col(main, K_SLOT)
            qty, qpath = _col(main, K_QTY)
            parents, _ = _col(inv, K_PARENTS)
            iid = inv.get("$%s" % ("0x%08x" % J("InventoryId")))
            out.append({"n": n, "id": (iid & M32) if isinstance(iid, int) else None, "guid": guid, "parent": par, "item": [x & M32 for x in item],
                        "slot": [x & M32 for x in slot], "qty": qty, "parents": parents,
                        "qty_path": P_INV + (n, K_MAIN) + qpath})
        return out

    @staticmethod
    def _children(v, row):
        g = v["guid"][row]
        try:
            p = v["parents"].index(g)
        except ValueError:
            return []
        return [r for r, x in enumerate(v["parent"]) if x == p and r != row]

    def inventory_rows(self):
        rows = []
        for v in self.inventories():
            who = {0xC0000002: "Lucia", 0xC0000003: "Jason"}.get(v["id"], "Inventory %d" % v["n"])
            prow = {}
            for r in range(len(v["guid"])):
                for c in self._children(v, r) if v["guid"][r] in v["parents"] else ():
                    prow[c] = r
            for r in range(len(v["item"])):
                if r >= len(v["qty"]):
                    break
                it = v["item"][r]
                p = prow.get(r)
                rows.append({"inv": v["n"], "who": who, "row": r, "item": "%08x" % it, "slot": "%08x" % v["slot"][r],
                             "parent": "%08x" % v["item"][p] if p is not None else None, "qty": v["qty"][r],
                             "path": list(v["qty_path"] + (r,)), "money": it == MONEY})
        return {"section": self.idx[SEC_INV], "rows": rows}

    # ------------------------------------------------------------ money
    def money(self):
        res = {"checking": None, "savings": None, "cash": [], "warnings": []}
        for v in self.inventories():
            seen = set()
            for kind, (acc, caps) in ACCOUNTS.items():
                capd = dict(caps)
                order = [b for b, _ in caps]
                for r, it in enumerate(v["item"]):
                    if it != acc:
                        continue
                    boxes = []
                    for b in self._children(v, r):
                        ms = [c for c in self._children(v, b) if v["item"][c] == MONEY]
                        seen.update(ms)
                        q = sum(v["qty"][c] for c in ms)
                        boxes.append({"box": v["item"][b], "box_row": b, "label": STRUCT_LABELS.get(v["item"][b], "box %08x" % v["item"][b]),
                                      "rows": ms, "qty": q, "cap": capd.get(v["item"][b])})
                    boxes.sort(key=lambda x: order.index(x["box"]) if x["box"] in order else 99)
                    acc_info = {"inv": v["n"], "total": sum(x["qty"] for x in boxes), "boxes": boxes, "qty_path": v["qty_path"]}
                    own = sum(x["cap"] if (x["cap"] is not None and (x["rows"] or x["box"] in BOX_SLOTS)) else x["qty"] for x in boxes)
                    acc_info["max"] = max(own, acc_info["total"])
                    if kind == "checking":
                        acc_info["native"] = own
                        acc_info["extra_rows"] = sum(max(0, len(x["rows"]) - 1) for x in boxes)
                        over = acc_info["extra_rows"] or any(x["cap"] is not None and x["qty"] > x["cap"] for x in boxes)
                        acc_info["max"] = own
                        acc_info["over"] = bool(over)
                        big = max((x["cap"] for x in boxes if x["cap"] is not None), default=0)
                        free = self._free_item_slots(v["n"])
                        acc_info["stack_cap"], acc_info["free_rows"] = big, free
                        acc_info["max_stacks"] = min(OVER_LIMIT_MAX, own + (acc_info["extra_rows"] + free) * big)
                        acc_info["pending"] = sum(v["qty"][c] for p, x in enumerate(v["item"]) if x == PENDING_ACCOUNT
                                                  for c in self._children(v, p) if v["item"][c] == MONEY)
                    if res[kind] is not None:
                        res["warnings"].append("more than one %s account found; only the first is editable" % kind)
                        continue
                    res[kind] = acc_info
            have = set()
            for r, it in enumerate(v["item"]):
                if it == MONEY and r not in seen and r < len(v["qty"]):
                    if v["slot"][r] == CASH_SLOT:
                        have.add(v["inv"] if "inv" in v else v["n"])
                        res["cash"].append({"inv": v["n"], "row": r, "qty": v["qty"][r], "max": CASH_CAP,
                                            "path": list(v["qty_path"] + (r,))})
            if v["n"] not in have and v.get("id") in (0xC0000002, 0xC0000003):
                for r, it in enumerate(v["item"]):
                    if it == WALLET_BOX:   # wallet with no money row (the game deletes it at $0): can be recreated
                        res["cash"].append({"inv": v["n"], "row": None, "wallet_row": r, "qty": 0, "max": CASH_CAP,
                                            "path": None, "create": True})
                        break
        res["mirrors"] = self._money_mirrors(res)
        c = res["checking"]
        if c:
            c["problems"], c["can_fix"] = [], False
            state, done = self._freeze()
            if state:
                c["can_fix"] = done
                c["problems"].append("BuckMe is frozen in this save." + (
                    " The story's freeze is over, so it was switched on by an unlock-everything edit." if done else
                    " The story does this from Starting From Zero until Operation Savage Glory is finished, so it is left alone."))
        return res

    def _freeze(self):
        """(state of the BuckMe freeze unlock, 0 = not frozen; is the story finished)."""
        from .unlocks import Unlocks, BUCKME_FREEZE
        u = Unlocks(self.s)
        cat = u.catalog()
        return cat.get(BUCKME_FREEZE, (0, 0, 0))[2], cat.get(u.d["story_marker"], (0, 0, 0))[2] & 13 == 13

    def _remove_rows(self, n, rows):
        """Take main-list rows out of inventory n and renumber the registrations, as the game does when it saves."""
        gone = sorted(set(rows))
        inv, i = self._inv_raw(n), self.idx[SEC_INV]
        base = P_INV + (n, K_MAIN)
        pm = self._pathmap(i)
        buf = self.s.cur[i]

        def raws(path, count):
            out = []
            for r in range(count):
                sc = pm.get(tuple(path) + (r,))
                if sc is None:
                    raise FeatureError("inventory column is incomplete; refusing to remove rows")
                out.append(buf[sc.start:sc.end].decode())
            return out
        ops, size = [], None
        for k in (K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG):
            data, suf = _col(inv[K_MAIN], k)
            size = len(data) if size is None else size
            if len(data) != size:
                raise FeatureError("inventory columns are uneven; refusing to remove rows")
            if k == K_GUID and {data[r] for r in gone} & set(_col(inv, K_PARENTS)[0]):
                raise FeatureError("a row to remove has other items inside it")
            if k == K_ITEM and any((data[r] & M32) != MONEY for r in gone):
                raise FeatureError("only money rows can be removed")
            keep = raws(base + suf, size)
            drop = set(gone)
            ops.append(("arr", i, base + suf, size, [x for r, x in enumerate(keep) if r not in drop]))
        items, isuf = _col(inv, K_ITEMS)
        if sorted(x >> 4 for x in items if x & 15 == 1) != list(range(size)):
            raise FeatureError("inventory registrations are not complete; refusing to remove rows")
        drop, new = set(gone), []
        for x in items:
            if x & 15 == 1:
                r = x >> 4
                if r in drop:
                    continue
                x = ((r - bisect.bisect_left(gone, r)) << 4) | 1
            new.append(str(x))
        ops.append(("arr", i, P_INV + (n,) + isuf, len(items), new))
        self.apply(ops)

    def _inv_raw(self, n):
        root = self._json(SEC_INV)
        for k in P_INV:
            root = root[k]
        return root[n]

    def _free_item_slots(self, n):
        items, _ = _col(self._inv_raw(n), K_ITEMS)
        return max(0, ITEM_LIMIT - ITEM_RESERVE - len(items))

    def _append_rows(self, n, template_row, qtys, parent_row=None, slot=None, template_inv=None):
        """Append money rows copying template_row (same parent box, item, slot, flag). Returns insert ops + log."""
        inv = self._inv_raw(n)
        main = inv[K_MAIN]
        i = self.idx[SEC_INV]
        base = P_INV + (n, K_MAIN)
        cols = {}
        for k in (K_GUID, K_PARENT, K_ITEM, K_SLOT, K_QTY, K_FLAG):
            data, suf = _col(main, k)
            cols[k] = (data, base + suf)
        nrows = len(cols[K_GUID][0])
        if any(len(d) != nrows for d, _ in cols.values()):
            raise FeatureError("inventory columns are uneven; refusing to add rows")
        items, isuf = _col(inv, K_ITEMS)
        if not items:
            raise FeatureError("inventory has no item registrations")
        if template_inv is None and (template_row << 4) | 1 not in items:
            raise FeatureError("template money row is not registered")
        if len(items) + len(qtys) > ITEM_LIMIT - ITEM_RESERVE:
            raise FeatureError("not enough free inventory slots for %d new rows" % len(qtys))
        used = set(cols[K_GUID][0]) | set(_col(inv, K_PARENTS)[0])
        for sk in K_SUBLISTS:
            used |= set(_col(inv.get(sk) or {}, K_GUID)[0])
        import random
        rnd = random.SystemRandom()
        if template_inv is None:
            raw = lambda k: self._raw(i, cols[k][1] + (template_row,))
        else:   # template row lives in another inventory (e.g. a checking money row used for a new wallet row)
            tinv = self._inv_raw(template_inv)[K_MAIN]
            raw = lambda k: self._raw(i, P_INV + (template_inv, K_MAIN) + _col(tinv, k)[1] + (template_row,))
        tpl = {k: raw(k) for k in (K_PARENT, K_ITEM, K_SLOT, K_FLAG)}
        extra_ops = []
        if parent_row is not None:
            parents, psuf = _col(inv, K_PARENTS)
            pg = cols[K_GUID][0][parent_row]
            if pg in parents:
                tpl[K_PARENT] = str(parents.index(pg))
            else:
                tpl[K_PARENT] = str(len(parents))
                extra_ops.append(("ins", i, P_INV + (n,) + psuf + (len(parents) - 1,), "," + self._raw(i, cols[K_GUID][1] + (parent_row,))))
        if slot is not None:
            tpl[K_SLOT] = str(slot if slot < (1 << 31) else slot - (1 << 32)) if tpl[K_SLOT].startswith("-") else str(slot)
        add = {k: [] for k in cols}
        regs = []
        for j, q in enumerate(qtys):
            g = rnd.randrange(1 << 60, 1 << 63)
            while g in used:
                g = rnd.randrange(1 << 60, 1 << 63)
            used.add(g)
            add[K_GUID].append(str(g))
            for k in (K_PARENT, K_ITEM, K_SLOT, K_FLAG):
                add[k].append(tpl[k])
            add[K_QTY].append(str(q))
            regs.append(str(((nrows + j) << 4) | 1))
        ops = [("ins", i, cols[k][1] + (nrows - 1,), "," + ",".join(add[k])) for k in cols]
        ops.append(("ins", i, P_INV + (n,) + isuf + (len(items) - 1,), "," + ",".join(regs)))
        return ops + extra_ops

    def _stat_rows(self, group, bases):
        root = self._json(SEC_STATS)
        for k in P_STATS:
            root = root[k]
        g = root.get(group) or {}
        base, _ = _col(g, S_BASE)
        owner, _ = _col(g, S_OWNER)
        val, vpath = _col(g, S_VAL)
        return [{"row": r, "base": base[r], "owner": owner[r], "value": val[r], "path": P_STATS + (group,) + vpath + (r,)}
                for r in range(len(val)) if base[r] in bases]

    def _ledger_last(self, key):
        root = self._json(SEC_LEDGER)
        for k in P_LEDGER:
            root = root[k]
        lst = root.get(key) or []
        if not lst:
            return None
        k = max(range(len(lst)), key=lambda r: lst[r].get(L_ENTRY, -1))
        e = lst[k]
        return {"index": k, "entry": e.get(L_ENTRY), "delta": e.get(L_DELTA), "balance": e.get(L_BAL),
                "path": P_LEDGER + (key, k)}

    def _money_mirrors(self, m):
        return {"stats": self._stat_rows(MONEY_GROUP, (STAT_CHECKING, STAT_CASH_CHECKING, STAT_SAVINGS)),
                "ledger_checking": self._ledger_last(L_CHECKING), "ledger_savings": self._ledger_last(L_SAVINGS)}

    def repair_money(self):
        """Switch the BuckMe freeze off in a finished story. Money isn't touched."""
        c = self.money()["checking"]
        if not c or not c["can_fix"]:
            return []
        from .unlocks import Unlocks, BUCKME_FREEZE, CODE, K_CAT_STATES
        sec, pos, state = Unlocks(self.s).catalog()[BUCKME_FREEZE]
        path = (CODE, "$0x%08x" % sec, K_CAT_STATES, "$data", pos)
        self.apply([(self.idx[sec], path, "0", None)])
        if self._freeze()[0]:
            raise FeatureError("the freeze didn't read back as off")
        return ["BuckMe freeze: on (%d) → off" % state]

    def set_money(self, checking=None, savings=None, cash=None, over_limit=False):
        snap = dict(self.s.cur)
        try:
            return self._set_money(checking, savings, cash, over_limit)
        except Exception:
            self.s.cur.clear()
            self.s.cur.update(snap)
            self.s._tok.clear()
            raise

    def _set_money(self, checking=None, savings=None, cash=None, over_limit=False):
        """cash: {inv: amount}. over_limit: checking may go past its own boxes, in extra rows under the largest box (each up to
        that box's capacity). Extra rows a new balance doesn't need are taken out."""
        m = self.money()
        surplus = []
        si, ii, li = self.idx[SEC_STATS], self.idx[SEC_INV], self.idx[SEC_LEDGER]
        edits, log = [], []
        newtot = {}

        def fill(kind, target):
            a = m[kind]
            if a is None:
                raise FeatureError("no %s account in this save" % kind)
            if not isinstance(target, int) or target < 0:
                raise FeatureError("amounts must be whole, non-negative dollars")
            more = over_limit and kind == "checking"
            limit = max(a["max"], a["max_stacks"]) if more else a["max"]
            if target > limit:
                raise FeatureError("%s can hold at most $%s in this save%s" % (
                    kind, f"{limit:,}", " (tick 'Allow BuckMe above the game's limit' for more)" if kind == "checking" and not more else ""))
            managed = [b for b in a["boxes"] if b["cap"] is not None and (b["rows"] or b["box"] in BOX_SLOTS)]
            fixed = sum(b["qty"] for b in a["boxes"] if b not in managed)
            left = target - fixed
            if left < 0:
                raise FeatureError("%s cannot go below $%s (money in boxes this editor does not manage)" % (kind, f"{fixed:,}"))
            plan = []  # (row, old, new)
            create = []
            for b in managed:
                put = min(left, b["cap"])
                left -= put
                if b["rows"]:
                    plan.append((b["rows"][0], None, put, b))
                elif put > 0:
                    create.append((b, put))
            for b in managed:  # only the first row of a box is the game's own; fill the others only when allowed
                for r in b["rows"][1:]:
                    put = min(left, b["cap"]) if more and b["cap"] == a["stack_cap"] else 0
                    left -= put
                    if put:
                        plan.append((r, None, put, b))
                    elif kind == "checking":
                        surplus.append(r)
                    else:
                        plan.append((r, None, 0, b))
            v = self.inventories()[a["inv"]]
            for r, _, put, b in plan:
                if v["qty"][r] != put:
                    edits.append((ii, a["qty_path"] + (r,), str(put), str(v["qty"][r])))
                    log.append("%s %s row %d: %s → %s" % (kind, b["label"], r, f"{v['qty'][r]:,}", f"{put:,}"))
            tmpl = next((b["rows"][0] for b in a["boxes"] if b["rows"]), None)
            for b, put in create:
                if tmpl is None:
                    raise FeatureError("%s has no money row to copy" % kind)
                self.apply(self._append_rows(a["inv"], tmpl, [put], parent_row=b["box_row"], slot=BOX_SLOTS[b["box"]]))
                log.append("%s %s: new money row with %s" % (kind, b["label"], f"{put:,}"))
            if left > 0 and more:
                # after the native rows exist, so the rows go under the largest box and there are as few as possible
                box = next(b for b in self.money()["checking"]["boxes"] if b["cap"] == a["stack_cap"] and b["rows"])
                qtys = []
                while left > 0:
                    qtys.append(min(left, box["cap"]))
                    left -= qtys[-1]
                self.apply(self._append_rows(a["inv"], box["rows"][0], qtys))
                log.append("%s: added %d extra money rows of up to $%s under %s" % (kind, len(qtys), f"{box['cap']:,}", box["label"]))
            if left > 0:
                raise FeatureError("%s: $%s does not fit" % (kind, f"{left:,}"))
            newtot[kind] = target

        if checking is not None and m["checking"] and checking != m["checking"]["total"]:
            fill("checking", int(checking))
        if savings is not None and m["savings"] and savings != m["savings"]["total"]:
            fill("savings", int(savings))
        cash_old = {c["inv"]: c for c in m["cash"]}
        cash_new = {}
        for inv, amt in (cash or {}).items():
            c = cash_old.get(int(inv))
            if c is None:
                raise FeatureError("no cash wallet in inventory %s" % inv)
            amt = int(amt)
            if amt < 0 or amt > CASH_CAP:  # a PS5 WIPED a 999,999,999 wallet to $0 (2026-11-29)
                raise FeatureError("cash must be between $0 and $%s (the game wipes more)" % f"{CASH_CAP:,}")
            if amt != c["qty"] and c.get("create"):
                if amt > 0:
                    tmpl = next((b for b in (m["checking"] or {}).get("boxes", []) if b["rows"]), None)
                    if tmpl is None:
                        raise FeatureError("no money row to copy for a new wallet")
                    self.apply(self._append_rows(c["inv"], tmpl["rows"][0], [amt], parent_row=c["wallet_row"] + 1
                                                   if self.inventories()[c["inv"]]["item"][c["wallet_row"] + 1] == WALLET_001 else c["wallet_row"],
                                                   slot=CASH_SLOT, template_inv=m["checking"]["inv"] if m["checking"]["inv"] != c["inv"] else None))
                    log.append("cash (%s): new wallet row with %s" % (self.char_of(c["inv"]), f"{amt:,}"))
                    cash_new[c["inv"]] = amt
            elif amt != c["qty"]:
                edits.append((ii, tuple(c["path"]), str(amt), str(c["qty"])))
                log.append("cash (%s): %s → %s" % (self.char_of(c["inv"]), f"{c['qty']:,}", f"{amt:,}"))
                cash_new[c["inv"]] = amt
        if not edits and not newtot and not cash_new:   # appended rows are applied directly, so check these too
            return []
        old_chk = m["checking"]["total"] if m["checking"] else 0
        new_chk = newtot.get("checking", old_chk)
        old_sav = m["savings"]["total"] if m["savings"] else 0
        new_sav = newtot.get("savings", old_sav)
        cash_pairs = [(c["qty"], cash_new.get(c["inv"], c["qty"])) for c in m["cash"]] or [(0, 0)]
        pend = m["checking"]["pending"] if m["checking"] else 0     # the game's stats count its pending deposits too
        own = sum(min(b["qty"], b["cap"] if b["cap"] is not None else b["qty"]) for b in m["checking"]["boxes"]) if m["checking"] else 0
        was = {old_chk, old_chk + pend, own + pend}
        for st in m["mirrors"]["stats"]:
            v, new = st["value"], None
            if st["base"] == STAT_CHECKING and v in was and new_chk != old_chk:
                new = new_chk + pend
            elif st["base"] == STAT_SAVINGS and v == old_sav and new_sav != old_sav:
                new = new_sav
            elif st["base"] == STAT_CASH_CHECKING:
                for oc, nc in cash_pairs:
                    if v - oc in was and (new_chk + pend + nc) != v:
                        new = new_chk + pend + nc
                        break
            if new is not None:
                edits.append((si, st["path"], str(new), str(v)))
                log.append("stat %d (%s): %s → %s" % (st["base"], {1: "Lucia", 2: "Jason"}.get(st["owner"], st["owner"]), f"{v:,}", f"{new:,}"))
        for key, old, new in (("ledger_checking", old_chk, new_chk), ("ledger_savings", old_sav, new_sav)):
            led = m["mirrors"][key]
            if led and new != old:
                if led["balance"] != old:
                    log.append("note: %s newest entry (%s) did not match the balance, left unchanged" % (key, led["balance"]))
                    continue
                nd = led["delta"] + (new - old)
                if not -(1 << 31) <= nd < (1 << 31):
                    log.append("note: %s delta would overflow, left unchanged" % key)
                    continue
                edits.append((li, led["path"] + (L_DELTA,), str(nd), str(led["delta"])))
                edits.append((li, led["path"] + (L_BAL,), str(new), str(led["balance"])))
                log.append("%s entry #%s: balance %s → %s" % (key, led["entry"], f"{old:,}", f"{new:,}"))
        self.apply(edits)
        if surplus:   # last: the paths above use the old row numbers
            self._remove_rows(m["checking"]["inv"], surplus)
            log.append("checking: removed %d extra money rows" % len(surplus))
        after = self.money()
        for kind, want in newtot.items():
            if after[kind]["total"] != want:
                raise FeatureError("%s is $%s after the edit, expected $%s" % (kind, f"{after[kind]['total']:,}", f"{want:,}"))
        return log

    # ------------------------------------------------------------ stats
    def stats(self):
        root = self._json(SEC_STATS)
        for k in P_STATS:
            root = root[k]
        tb, _ = _col(root, T_BASE)
        tq, _ = _col(root, T_QUAL)
        to, _ = _col(root, T_OWNER)
        nm = self.names

        def nm_of(h):
            return (nm.display(h) if nm else None)
        owner_lbl = {0: "Total", 1: "Lucia", 2: "Jason"}
        rows = []
        for g, typ in STAT_GROUPS.items():
            grp = root.get(g)
            if not isinstance(grp, dict):
                continue
            base, _ = _col(grp, S_BASE)
            qual, _ = _col(grp, S_QUAL)
            own, _ = _col(grp, S_OWNER)
            val, vpath = _col(grp, S_VAL)
            if not (len(base) == len(qual) == len(own) == len(val)):
                continue
            for r in range(len(val)):
                bh = tb[base[r]] & M32 if base[r] < len(tb) else 0
                qh = tq[qual[r]] & M32 if qual[r] < len(tq) else 0
                oh = to[own[r]] & M32 if own[r] < len(to) else 0
                label = nm.triples.get("%d,%d,%d" % (bh, qh, oh)) if nm else None
                if label is None and nm:
                    lt = nm.triples.get("%d,%d,%d" % (bh, qh, to[0] & M32 if to else 0))
                    if lt:
                        label = "%s (%s)" % (lt, owner_lbl.get(own[r], nm_of(oh) or "owner %d" % own[r]))
                rows.append([g, typ, r, base[r], nm_of(bh) or "%08x" % bh, nm_of(qh) or ("" if qh == 0 else "%08x" % qh),
                             owner_lbl.get(own[r]) or nm_of(oh) or "owner %d" % own[r], val[r], label,
                             g == MONEY_GROUP and base[r] in (STAT_CHECKING, STAT_CASH_CHECKING, STAT_SAVINGS, 265)])
        return {"section": self.idx[SEC_STATS], "cols": ["group", "type", "row", "baseIdx", "base", "qual", "owner", "value", "label", "locked"],
                "rows": rows, "valpaths": {g: list(P_STATS + (g,) + _col(root.get(g) or {}, S_VAL)[1]) for g in STAT_GROUPS if isinstance(root.get(g), dict)}}

    def set_stat(self, group, row, value):
        typ = STAT_GROUPS.get(group)
        if typ is None:
            raise FeatureError("unknown stat group")
        root = self._json(SEC_STATS)
        for k in P_STATS:
            root = root[k]
        base, _ = _col(root[group], S_BASE)
        if group == MONEY_GROUP and base[row] in (STAT_CHECKING, STAT_CASH_CHECKING, STAT_SAVINGS, 265):
            raise FeatureError("money stats are kept in sync by the Money panel")
        _, vpath = _col(root[group], S_VAL)
        path = P_STATS + (group,) + vpath + (row,)
        i = self.idx[SEC_STATS]
        old = self._raw(i, path)
        if typ == "bool":
            new = "true" if str(value).strip().lower() in ("true", "1", "yes") else "false"
        elif typ == "float":
            new = "%.6f" % float(value)
        else:
            v = int(str(value).strip())
            lo, hi = INT_RANGE[typ]
            if not lo <= v <= hi:
                raise FeatureError("%s must be between %d and %d" % (typ, lo, hi))
            new = str(v)
        self.apply([(i, path, new, old)])
        return new

    def set_qty(self, path, value):
        i = self.idx[SEC_INV]
        path = tuple(path)
        if path[:len(P_INV)] != P_INV or K_QTY not in path:
            raise FeatureError("not an inventory quantity")
        inv = self.inventories()[path[len(P_INV)]]
        row = path[-1]
        if inv["item"][row] == MONEY:
            raise FeatureError("money rows are edited in the Money panel")
        v = int(str(value).strip())
        if not 0 <= v <= (1 << 31) - 1:
            raise FeatureError("quantity must be 0 … 2147483647")
        old = self._raw(i, path)
        self.apply([(i, path, str(v), old)])
        return str(v)


# ====================================================================== player / ammo (added)
SEC_PC, SEC_PHYS = 0x22A87829, 0x46F14889
P_ATTRSET = ("$0x7a47cb05", "$0x22a87829", "$0xdad204f6")
K_CHARNAME, K_ATTRS = "$0xacec22be", "$0x749dbb9e"
P_PHYS = ("$0x24d043f2", "$0x46f14889", "$0x45a134ec")
PHYS_REC = {"Lucia": "$0x149f1b42", "Jason": "$0x6e3c5198"}
CHAR_HASH = {J("lucia"): "Lucia", J("jason"): "Jason"}
LEVELS = {  # label: (physique level key, physique points key, stats qualifier, max level counted from 0)
    "Strength": ("$0x2c4379f2", "$0x6d5fdcac", "muscle", 4),
    "Cardio": ("$0x381bd0ae", "$0xbbacaf36", "cardio", 3),
    "Focus level": ("$0xd3de8c6b", "$0x168792d9", "focus", 3),
}
CAPACITY = {"Health capacity": (0, 30, "healthmax"), "Stamina capacity": (1, 31, "staminamax"),
            "Melee stamina capacity": (2, 32, "meleestaminamax"), "Focus capacity": (3, 33, "specialabilitymax")}
SKILL_SLOTS = (9, 10, 13, 15, 19, 20, 35)   # slot 14 reverted to 40 in game; dropped
SPECIAL_SLOT = 24
SLOT_AMMO = J("slotid_ammo")
AMMO_FULL = {"pistol": 100, "shotgun": 100, "marksman": 120, "rifle": 300, "sniper": 80, "revolver": 100,
             "smg": 300, "mg": 200, "minigun": 300, "sporting": 200,
             # read back from a PS5 autosave after loading 9,999 (2026-11-29):
             "special_stun": 12, "thrown_bomb": 5, "thrown_grenade": 5, "launched_rpg": 5, "speargun": 10}
AMMO_UNKNOWN_MAX = 10   # grenades/sticky/RPG/spear/stun: full load unknown; 10 = NinjaSaves "10 thrown explosives" (over-cap may be wiped, as cash was)
AMMO_SET_MAX = 9999     # "Set all ammo": Quantities is s64, so the save holds any of these; the game cut 9,999 back to
                        # the full load on load in the 2026-11-29 PS5 test (docs/05), so a higher amount is the player's test


def _player_methods():
    def _stat_index(self):
        st = self.stats()
        idx = {}
        for r in st["rows"]:
            idx.setdefault((r[0], r[4], r[5], r[6]), r)
        return st, idx

    def _stat_path(self, st, r):
        return tuple(st["valpaths"][r[0]] + [r[2]])

    def player(self):
        pc = self._json(SEC_PC)
        for k in P_ATTRSET:
            pc = pc[k]
        phys = self._json(SEC_PHYS)
        for k in P_PHYS:
            phys = phys[k]
        chars = []
        for n, e in enumerate(pc):
            nm = e.get(K_CHARNAME)
            h = int(nm["$data"] if isinstance(nm, dict) else nm, 16) if isinstance(nm, (str, dict)) else nm
            who = CHAR_HASH.get(h)
            if not who:
                continue
            attrs, apath = _col(e, K_ATTRS)
            rec = phys.get(PHYS_REC[who], {})
            f = []
            for lbl, (lk, pk, q, mx) in LEVELS.items():
                if lk in rec:
                    f.append({"key": "lvl:" + lbl, "label": lbl, "value": rec[lk] + 1, "max": mx + 1, "group": "Levels"})
            for lbl, (a, b, q) in CAPACITY.items():
                if len(attrs) > b:
                    f.append({"key": "cap:" + lbl, "label": lbl, "value": attrs[a], "max": 100, "group": "Capacities"})
            if len(attrs) == 37:   # special meter (slot 24) is rewritten by the game on save: not offered
                for s in SKILL_SLOTS:
                    f.append({"key": "skill:%d" % s, "label": "Skill %d" % (SKILL_SLOTS.index(s) + 1), "value": attrs[s], "max": 99, "group": "Skills (99 kept by the game)"})
            chars.append({"who": who, "index": n, "attrs_path": list(P_ATTRSET + (n,) + apath), "fields": f})
        return chars

    def set_player(self, changes):
        """changes: {who: {field key: value}}. Writes every copy the game keeps."""
        chars = {c["who"]: c for c in self.player()}
        st, sidx = self._stat_index()
        ipc, iph, ist = self.idx[SEC_PC], self.idx[SEC_PHYS], self.idx[SEC_STATS]
        edits, log = [], []

        def stat(base, qual, who, new, note):
            r = sidx.get(("$0x085ee24c", base, qual, who))
            if r is None:
                log.append("note: stat %s.%s (%s) not in this save, skipped" % (base, qual, who))
                return
            if r[7] != new:
                edits.append((ist, self._stat_path(st, r), str(new), str(r[7])))
                log.append("%s: stat %s.%s %s → %s" % (who, base, qual, r[7], new))

        for who, ch in changes.items():
            c = chars.get(who)
            if c is None:
                raise FeatureError("no %s in this save" % who)
            fields = {x["key"]: x for x in c["fields"]}
            apath = tuple(c["attrs_path"])
            for key, val in ch.items():
                fld = fields.get(key)
                if fld is None:
                    raise FeatureError("unknown field %s" % key)
                v = int(val)
                if not 0 <= v <= fld["max"]:
                    raise FeatureError("%s must be 0 … %d" % (fld["label"], fld["max"]))
                if v == fld["value"]:
                    continue
                if key.startswith("lvl:"):
                    lk, pk, q, mx = LEVELS[fld["label"]]
                    lv = v - 1 if v > 0 else 0
                    base = P_PHYS + (PHYS_REC[who],)
                    edits.append((iph, base + (lk,), str(lv), str(fld["value"] - 1)))
                    edits.append((iph, base + (pk,), "0", None))
                    log.append("%s: %s level %d → %d" % (who, fld["label"], fld["value"], max(v, 1)))
                    stat("currentlevel", q, who, lv, "")
                    if q in ("cardio", "focus"):
                        downs = sidx.get(("$0x085ee24c", "numleveldowns", q, who))
                        stat("numlevelups", q, who, lv + (downs[7] if downs else 0), "")
                elif key.startswith("cap:"):
                    a, b, q = CAPACITY[fld["label"]]
                    for slot in (a, b):
                        edits.append((ipc, apath + (slot,), str(v), None))
                    stat("points", q, who, v, "")
                    stat("rank", q, who, v, "")
                    log.append("%s: %s %d → %d" % (who, fld["label"], fld["value"], v))
                elif key == "special":
                    edits.append((ipc, apath + (SPECIAL_SLOT,), str(v), str(fld["value"])))
                    log.append("%s: special meter %d → %d" % (who, fld["value"], v))
                elif key.startswith("skill:"):
                    edits.append((ipc, apath + (int(key[6:]),), str(v), str(fld["value"])))
                    log.append("%s: %s %d → %d" % (who, fld["label"], fld["value"], v))
        if edits:
            self.apply(edits)
        return log

    def max_player(self, skills=True):
        ch = {}
        for c in self.player():
            ch[c["who"]] = {f["key"]: f["max"] for f in c["fields"]
                            if (skills or not f["group"].startswith("Skills")) and f["value"] < f["max"]}
        return self.set_player(ch)

    def ammo_rows(self):
        names = {J("ammo_" + t): t for t in list(AMMO_FULL) + ["launched_rpg", "launched_spear", "thrown_bomb",
                                                                 "thrown_grenade", "special_stun", "minigun"]}
        names[0x785B097B] = "speargun"
        out = []
        for v in self.inventories():
            for r, it in enumerate(v["item"]):
                if r < len(v["qty"]) and it in names and v["slot"][r] == SLOT_AMMO:
                    t = names[it]
                    out.append({"inv": v["n"], "row": r, "type": t, "qty": v["qty"][r],
                                "full": AMMO_FULL.get(t), "path": v["qty_path"] + (r,)})
        return out

    def max_ammo(self):
        edits, log = [], []
        for a in self.ammo_rows():
            target = a["full"] or AMMO_UNKNOWN_MAX
            if a["qty"] < target:
                edits.append((self.idx[SEC_INV], a["path"], str(target), str(a["qty"])))
                log.append("%s: %s %d → %d%s" % (self.char_of(a["inv"]), a["type"], a["qty"], target,
                                                 "" if a["full"] else " (full load unknown, conservative)"))
        if edits:
            self.apply(edits)
        return log

    def set_ammo(self, value, inv=None):
        """Every ammo row (or only inventory inv's) set to value, 0 … AMMO_SET_MAX, above the full load too."""
        try:
            v = int(str(value).strip())
        except ValueError:
            raise FeatureError("ammo must be a whole number") from None
        if not 0 <= v <= AMMO_SET_MAX:
            raise FeatureError("ammo must be 0 … %s" % f"{AMMO_SET_MAX:,}")
        edits, log = [], []
        for a in self.ammo_rows():
            if inv is not None and a["inv"] != int(inv):
                continue
            if a["qty"] != v:
                edits.append((self.idx[SEC_INV], a["path"], str(v), str(a["qty"])))
                log.append("%s: %s %s → %s" % (self.char_of(a["inv"]), a["type"], f"{a['qty']:,}", f"{v:,}"))
        if edits:
            self.apply(edits)
        return log

    def char_of(self, inv):
        """Which protagonist owns inventory n: by its character item, else the bank owner guess."""
        try:
            v = self.inventories()[inv]
        except IndexError:
            return "inventory %d" % inv
        return {0xC0000002: "Lucia", 0xC0000003: "Jason"}.get(v.get("id"), "inventory %d" % inv)

    for fn in (_stat_index, _stat_path, player, set_player, max_player, ammo_rows, max_ammo, set_ammo, char_of):
        setattr(Features, fn.__name__, fn)


_player_methods()
