"""Apply one set of edits to every slot (autosave and manual saves) in one go.

A recipe is a small dict of the editor's own actions, applied with the same code the Money, Player, Items and Unlocks tabs
use, so every rule and check they have applies here too (BuckMe limits and the freeze rule included):
  fix_buckme   switch the BuckMe freeze off where the story is finished (Fix BuckMe)
  money_max    fill BuckMe to what the save's own boxes hold, Family Savings and each wallet to the game's limits
  checking     a BuckMe amount instead (over_limit allows extra stacks, up to $999,999,999; capped to what fits)
  max_player, max_ammo
  unlocks      the Unlocks tab's options (cheats, story_flag, challenges, clothes, inferred, tattoos, wardrobe_all,
               tattoos_all, shop_clothes); shop_all isn't offered for batches
"""
from __future__ import annotations

from .features import Features, CASH_CAP, OVER_LIMIT_MAX
from .unlocks import Unlocks

UNLOCK_KEYS = {"cheats", "story_flag", "challenges", "clothes", "inferred", "tattoos", "wardrobe_all", "tattoos_all",
               "shop_clothes"}
KEYS = {"fix_buckme", "money_max", "checking", "over_limit", "max_player", "max_ammo", "unlocks"}


class BatchError(ValueError):
    pass


def clean(recipe):
    """Only known options with the right types. Raises on an empty or bad recipe."""
    if not isinstance(recipe, dict):
        raise BatchError("bad recipe")
    out = {k: bool(recipe.get(k)) for k in ("fix_buckme", "money_max", "over_limit", "max_player", "max_ammo")}
    c = recipe.get("checking")
    if c not in (None, ""):
        try:
            c = int(c)
        except (TypeError, ValueError):
            raise BatchError("BuckMe amount must be whole dollars") from None
        if not 0 <= c <= OVER_LIMIT_MAX:
            raise BatchError("BuckMe amount must be $0 … $%s" % f"{OVER_LIMIT_MAX:,}")
        out["checking"] = c
    else:
        out["checking"] = None
    u = recipe.get("unlocks") or {}
    if not isinstance(u, dict):
        raise BatchError("bad unlock options")
    un = {k: v for k, v in u.items() if k in UNLOCK_KEYS}
    for k in ("clothes", "tattoos", "wardrobe_all", "tattoos_all"):
        if k in un:
            un[k] = [x for x in (un[k] or []) if x in ("L", "J")]
    out["unlocks"] = {k: v for k, v in un.items() if v}
    if not (any(out[k] for k in ("fix_buckme", "money_max", "max_player", "max_ammo")) or out["checking"] is not None
            or out["unlocks"]):
        raise BatchError("Pick at least one thing to apply.")
    return out


def apply_recipe(session, recipe):
    """Apply a cleaned recipe to one open save. -> log lines. All or nothing for this save."""
    r = clean(recipe)
    snap = dict(session.cur)
    log = []
    try:
        f = Features(session, None)
        if r["fix_buckme"]:
            done = f.repair_money()
            log += done or ["BuckMe isn't frozen here (or the story still freezes it): left as it is"]
        if r["money_max"] or r["checking"] is not None:
            m = f.money()
            kw = {"cash": {}, "over_limit": r["over_limit"]}
            if m["checking"]:
                c = m["checking"]
                limit = max(c["max"], c["max_stacks"]) if r["over_limit"] else c["max"]
                want = r["checking"] if r["checking"] is not None else c["max"]
                if want > limit:
                    log.append("BuckMe: $%s asked, this save holds at most $%s, so it gets that" % (f"{want:,}", f"{limit:,}"))
                    want = limit
                kw["checking"] = want
            if r["money_max"]:
                if m["savings"]:
                    kw["savings"] = m["savings"]["max"]
                for w in m["cash"]:
                    kw["cash"][w["inv"]] = CASH_CAP
            log += f.set_money(**kw) or ["Money: already at those amounts"]
        if r["max_player"]:
            log += f.max_player(skills=True) or ["Player: already at maximum"]
        if r["max_ammo"]:
            log += f.max_ammo() or ["Ammo: already full"]
        if r["unlocks"]:
            log += Unlocks(session).apply(r["unlocks"])
    except Exception:
        session.cur.clear()
        session.cur.update(snap)
        session._tok.clear()
        raise
    return log
