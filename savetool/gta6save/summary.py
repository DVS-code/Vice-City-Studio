"""Read-only save summary: what a save holds at a glance, and its BuckMe history.

Fields (all checked on game-written saves, docs/14 §7): ASAV header title and time, ScriptInitialSpawn
RealWorldTimeStamp (real save time) and LastPlayerCharacter, SimpleVariables GameClock* (month is 0-based) and SpGameId,
MasterVersion build, stats totalprogressmade (story / 100%) and totalplayingtimems, the story marker, money, cheats and
challenges, and ScriptBankLedger (checking and savings history, pending deposits).
Nothing here writes to the save.
"""
from __future__ import annotations

import json
import re
from datetime import datetime, timezone

from .crypto import joaat

J = lambda s: joaat(s.encode())  # noqa: E731
K = lambda s: "$0x%08x" % J(s)  # noqa: E731
M32 = 0xFFFFFFFF
CHARACTERS = {J("player_jason"): "Jason", J("player_lucia"): "Lucia"}
L_INITIATOR, L_ITEM, L_BUSINESS = "$0xf0e40798", "$0x37f7ebed", "$0xd876c338"
HISTORY = 40


def _find(obj, key):
    """First value stored under key anywhere in obj."""
    if isinstance(obj, dict):
        if key in obj:
            return obj[key]
        for v in obj.values():
            r = _find(v, key)
            if r is not None:
                return r
    elif isinstance(obj, list):
        for v in obj:
            r = _find(v, key)
            if r is not None:
                return r
    return None


def _when(ts):
    try:
        return datetime.fromtimestamp(int(ts), timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    except (TypeError, ValueError, OverflowError, OSError):
        return None


def _hash(v):
    if isinstance(v, dict):
        v = v.get("$data")
    if isinstance(v, str):
        try:
            return int(v, 16) & M32
        except ValueError:
            return 0
    return v & M32 if isinstance(v, int) else 0


def _label(names, entry):
    """Who or what a ledger entry is: the shop, the item or the person, as BuckMe names them."""
    for k in (L_BUSINESS, L_ITEM, L_INITIATOR):
        h = _hash(entry.get(k))
        if not h:
            continue
        if h in CHARACTERS:
            return CHARACTERS[h]
        n = names.display(h) if names else None
        if n:
            n = re.sub(r"\s*\([a-z0-9_]+\)$", "", n)
            return n[:1].upper() + n[1:] if n.islower() else n
    return None


class Summary:
    def __init__(self, session, names=None):
        self.s = session
        self.names = names
        self.by_name = {b.name: b.index for b in session.doc.blocks}

    def _sec(self, name):
        i = self.by_name.get(name)
        return json.loads(self.s.cur[i]) if i is not None else None

    def _stats(self, wanted):
        """{(base, qualifier): value} for the story-wide ('Total') rows of the stats section."""
        from .features import P_STATS, STAT_GROUPS, S_BASE, S_QUAL, S_OWNER, S_VAL, T_BASE, T_QUAL, T_OWNER, SEC_STATS, _col
        idx = {b.hash: b.index for b in self.s.doc.blocks}
        root = json.loads(self.s.cur[idx[SEC_STATS]])
        for k in P_STATS:
            root = root[k]
        tb = [x & M32 for x in _col(root, T_BASE)[0]]
        tq = [x & M32 for x in _col(root, T_QUAL)[0]]
        to = [x & M32 for x in _col(root, T_OWNER)[0]]
        out = {}
        for g in STAT_GROUPS:
            grp = root.get(g)
            if not isinstance(grp, dict):
                continue
            B, Q, O, V = (_col(grp, k)[0] for k in (S_BASE, S_QUAL, S_OWNER, S_VAL))
            for r in range(min(len(B), len(Q), len(O), len(V))):
                if not (B[r] < len(tb) and Q[r] < len(tq) and O[r] < len(to)):
                    continue
                key = (tb[B[r]], tq[Q[r]])
                if key in wanted and to[O[r]] == J("story000"):
                    out.setdefault(key, V[r])
        return out

    def info(self):
        s, out = self.s, {}
        h = s.header
        if h:
            out["title"] = h.title
            out["slot"] = h.slot
            out["kind"] = "autosave" if h.title.startswith("(Autosave)") or h.slot.upper() in ("SARC0015",) else "manual"
            out["headerSaved"] = _when(h.timestamp) if h.timestamp < 1 << 40 else None
        out["build"] = s.info().get("build")
        spawn = self._sec("ScriptInitialSpawn") or {}
        out["savedAt"] = _when(_find(spawn, K("RealWorldTimeStamp")))
        out["character"] = CHARACTERS.get((_find(spawn, K("LastPlayerCharacter")) or 0) & M32)
        sv = self._sec("SimpleVariables") or {}
        y, mo, d = (_find(sv, K(x)) for x in ("GameClockYear", "GameClockMonth", "GameClockDay"))
        hh, mm = (_find(sv, K(x)) for x in ("GameClockHour", "GameClockMinute"))
        if all(isinstance(x, int) for x in (y, mo, d)):
            out["inGame"] = "%04d-%02d-%02d" % (y, mo + 1, d) + (" %02d:%02d" % (hh, mm) if isinstance(hh, int) and isinstance(mm, int) else "")
        hi, lo = _find(sv, K("SpGameIdHigh")), _find(sv, K("SpGameIdLow"))
        if isinstance(hi, int) and isinstance(lo, int):
            out["playthrough"] = "%08x-%08x" % (hi & M32, lo & M32)
        try:
            tp, story, play = J("totalprogressmade"), J("story"), J("totalplayingtimems")
            st = self._stats({(tp, 0), (tp, story), (play, 0)})
            if (tp, 0) in st:
                out["completion"] = round(float(st[(tp, 0)]), 2)
            if (tp, story) in st:
                out["story"] = round(float(st[(tp, story)]), 2)
            if (play, 0) in st:
                out["playHours"] = round(int(st[(play, 0)]) / 3_600_000, 1)
        except (KeyError, TypeError, ValueError, IndexError):
            pass
        try:
            from .unlocks import Unlocks, BUCKME_FREEZE
            u = Unlocks(s)
            cat = u.catalog()
            out["storyFinished"] = cat.get(u.d["story_marker"], (0, 0, 0))[2] & 13 == 13
            out["buckmeFrozen"] = bool(cat.get(BUCKME_FREEZE, (0, 0, 0))[2])
            stt = u.status()
            out["cheats"] = sum(1 for c in stt["cheats"] if c["unlocked"])
            out["challenges"] = sum(x["done"] for x in stt["challenges"])
            out["challengesOf"] = sum(x["of"] for x in stt["challenges"])
        except Exception:  # noqa: BLE001 - a save without the catalog still gets the rest
            pass
        try:
            from .features import Features
            m = Features(s, None).money()
            out["money"] = {"checking": m["checking"]["total"] if m["checking"] else None,
                            "savings": m["savings"]["total"] if m["savings"] else None,
                            "cash": sum(c["qty"] for c in m["cash"]),
                            "pending": m["checking"]["pending"] if m["checking"] else 0}
        except Exception:  # noqa: BLE001
            pass
        return out

    def history(self, limit=HISTORY):
        """Newest first: {'checking': [...], 'savings': [...], 'pending': [...]} with entry, change, balance, who."""
        from .features import SEC_LEDGER, P_LEDGER, L_CHECKING, L_SAVINGS, L_ENTRY, L_DELTA, L_BAL
        idx = {b.hash: b.index for b in self.s.doc.blocks}
        if SEC_LEDGER not in idx:
            return {"checking": [], "savings": [], "pending": []}
        root = json.loads(self.s.cur[idx[SEC_LEDGER]])
        for k in P_LEDGER:
            root = root.get(k) or {}
        out = {}
        for name, key in (("checking", L_CHECKING), ("savings", L_SAVINGS), ("pending", "$0x92a8e532")):
            rows = [e for e in root.get(key) or [] if isinstance(e, dict)]
            if name == "pending":                       # the queue keeps an empty placeholder entry
                rows = [e for e in rows if e.get(L_DELTA) or e.get(L_ENTRY)]
            rows.sort(key=lambda e: e.get(L_ENTRY, -1), reverse=True)
            out[name] = [{"entry": e.get(L_ENTRY), "change": e.get(L_DELTA), "balance": e.get(L_BAL),
                          "who": _label(self.names, e)} for e in rows[:limit]]
        return out


def summary(session, names=None):
    sm = Summary(session, names)
    return {"info": sm.info(), "history": sm.history()}
