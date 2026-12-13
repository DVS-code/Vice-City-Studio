"""The Progress page: 100% completion, cheats, the map, story fixes, consumables and where the player loads in.

Every read and write here is Save Garage's own engine (gta6save/sg, copied unchanged but for its imports by
tools/vendor_sg.py), called the way its own page calls it: a write is one savedit.apply(save, edits) on the save as it is
now, which runs the parts in Save Garage's order and, after any Completion part, works the 100% figure out again as the
game does. This module only carries the save in and out:
  * in: the session's JSAV body as it stands (session.build_body: the original with every edit made so far);
  * out: the new body is read back with our own parser, must have the same sections in the same order, and only the
    sections whose text changed are taken into the session (each one must parse as JSON).
So an edit here sits on top of the other pages' edits, and Revert undoes it like any other edit.

What is offered, and how far it has been tested (Save Garage's notes, NOT re-tested by us):
  * 100% checklist lines: the pick Save Garage's page sends for each line (sg.reapply.choice), the stunts as its stunt
    edits. A save completed with Save Garage read 100.0% on a PS5. Lines Save Garage can't complete (the story, optional
    tasks, gang operations, Kenton, WAiNK, underwater, flamingos and playlists, Bret's decks) are shown, not offered.
  * Cheats: all 62 story cheats unlocked (61 from EizoVoid's GTA-VI-61-CheatCodes-Unlocker plus Super Jump), and the
    story marker that lets them be used before the ending. EizoVoid tested the unlock on a PS5.
  * The map: every map region Save Garage knows revealed. PS5-tested there.
  * Story fixes: Raul won't call Lucia (Chapter 4; tested in game by players) and Monty's intel (experimental).
  * Consumables: each character's carried consumables filled to the most the game lets them carry. Lucia's Adrenaline
    and Zombix were tested on a PS5; the rest not yet.
  * Load-in position: one of the places where the game itself loaded a player in, or a street spot the game recorded.
    Experimental. Points picked freely on a map aren't offered (that needs Save Garage's ground-height grid).
Save Garage by NotHGM (https://github.com/NotHGM/save-garage), GPL-3.0 with the additional terms in its NOTICE.
"""
from __future__ import annotations

import json

from . import jsav

_SG = None


def _sg():
    """Save Garage's engine, imported on first use (it is large)."""
    global _SG
    if _SG is None:
        from .sg import (challenges, checklist, consumables, featurelib, fog, heistprep, money, reapply, savedit,
                         storyfixes, teleport, teleportdata, activities2)
        _SG = {"challenges": challenges, "checklist": checklist, "consumables": consumables, "fl": featurelib,
               "fog": fog, "heistprep": heistprep, "money": money, "reapply": reapply, "savedit": savedit,
               "storyfixes": storyfixes, "teleport": teleport, "teleportdata": teleportdata, "activities2": activities2}
    return _SG


class ProgressError(ValueError):
    pass


# Save Garage's refusal codes, said for a player
MESSAGES = {
    "layout_changed": "This part of the save isn't laid out the way the tool knows, so nothing was changed.",
    "verify_failed": "The change didn't read back exactly as planned, so nothing was changed.",
    "item_limit": "The inventory is too full to add these, so nothing was changed.",
    "inventory_damaged": "This character's inventory already breaks a rule the game keeps (an item listed twice, for "
                         "example), so it was left alone.",
    "consumables_layout": "This character's pockets aren't laid out the way the tool knows, so nothing was changed.",
    "cheats_layout": "The cheats in this save aren't laid out the way the tool knows, so nothing was changed.",
    "unlock_layout": "The unlock lists in this save aren't laid out the way the tool knows, so nothing was changed.",
    "fix_not_applicable": "This save isn't stuck at that point, so the fix isn't needed.",
    "intel_not_now": "Monty's intel can't be added at this point of the story.",
    "teleport_no_player": "This save holds no player position to move.",
    "teleport_character": "This save's player position isn't one the tool can move.",
    "fog_version": "This save's map data is a version the tool doesn't know.",
    "fog_entry": "This save's map data holds an entry the tool doesn't know.",
    "guid_overflow": "The inventory has no room for new items.",
    "weapons_lost": "The change would have lost a weapon, so nothing was changed.",
    "protected_stat": "That counter can't be changed here.",
    "unverified": "That part isn't proven yet, so it wasn't changed.",
    "not_jsav": "This isn't a game save the tool can read.",
}


def _message(e):
    code = str(e) or e.__class__.__name__
    msg = MESSAGES.get(code)
    if msg is None:
        msg = "The change was refused (%s), so nothing was changed." % code
    detail = getattr(e, "detail", None)
    if detail and isinstance(detail, str) and " " in detail:       # a sentence, not another code
        msg += " " + detail
    return msg


def _body(session):
    return session.build_body()[0]


def _take(session, new_body):
    """Put the sections of new_body that differ into the session. -> names of the changed sections."""
    doc = jsav.parse(new_body)
    old = session.doc.blocks
    if len(doc.blocks) != len(old) or any(a.hash != b.hash or a.group != b.group for a, b in zip(doc.blocks, old)):
        raise ProgressError("The change didn't keep the save's sections as they were, so nothing was changed.")
    new = {}
    for blk in doc.blocks:
        raw = doc.block_bytes(blk)
        if raw != session.cur[blk.index]:
            json.loads(raw)
            new[blk.index] = raw
    for i, raw in new.items():
        session.cur[i] = raw
        session._tok.pop(i, None)
    return [old[i].name for i in sorted(new)]


def _fmt(v):
    if isinstance(v, float):
        return ("%.2f" % v).rstrip("0").rstrip(".")
    if isinstance(v, (list, tuple)):
        return ", ".join(_fmt(x) for x in v)
    return str(v)


def _log_lines(log):
    out = []
    for x in log or []:
        if not isinstance(x, dict):
            out.append(str(x))
            continue
        label = x.get("label") or x.get("step") or x.get("what") or "Changed"
        if "from" in x and "to" in x and x.get("from") != "" and not isinstance(x.get("to"), (dict, list)):
            out.append("%s: %s → %s" % (label, _fmt(x["from"]), _fmt(x["to"])))
        else:
            out.append(str(label))
    return out


def _summarise(lines, most=60):
    """Repeated lines once, with how many times; at most `most` lines."""
    seen = {}
    for x in lines:
        seen[x] = seen.get(x, 0) + 1
    out = [x if n == 1 else "%s (x%d)" % (x, n) for x, n in seen.items()]
    if len(out) > most:
        out = out[:most] + ["...and %d more (every change is listed under Changes)." % (len(out) - most)]
    return out


def _apply(session, edits, most=60):
    """savedit.apply on the session's save as it is now. -> log lines (at most `most`)."""
    sg = _sg()
    b = _body(session)
    try:
        nb, log = sg["savedit"].apply(b, edits)
    except sg["money"].SaveError as e:
        raise ProgressError(_message(e)) from e
    except (KeyError, ValueError, TypeError, IndexError) as e:
        raise ProgressError("The change was refused, so nothing was changed.") from e
    if nb == b:
        return ["Nothing to change: the save already has this."]
    _take(session, nb)
    lines = _summarise(_log_lines(log), most)
    return lines or ["Done."]


# ---------------------------------------------------------------- reading
def _part(fn):
    try:
        return fn(), None
    except Exception as e:  # noqa: BLE001 - one part a save can't show leaves the rest working
        return None, _message(e) if hasattr(e, "args") else "This part can't be read from this save."


def _line_pick(sg, key, act_lines):
    if key == "stunts":
        return ("stunts", None)
    return sg["reapply"].choice(key, act_lines)


def status(session):
    sg = _sg()
    b = _body(session)
    out = {}
    act, act_err = _part(lambda: sg["activities2"].read(b))
    act_lines = (act or {}).get("lines") or []
    conf = {x.get("key"): x.get("confidence") for x in act_lines}
    ck, err = _part(lambda: sg["checklist"].read(b, items=False))
    if ck:
        lines = []
        for ln in ck["lines"]:
            pick = None if ln.get("done") else _line_pick(sg, ln["key"], act_lines)
            c = conf.get(ln["key"])
            lines.append({"key": ln["key"], "label": ln["label"], "section": ln.get("section"),
                          "value": ln.get("value", ln.get("counter")), "of": ln.get("of"),
                          "percent": ln.get("percent"), "done": bool(ln.get("done")), "offered": pick is not None,
                          "experimental": c in ("experimental", "inferred"), "partial": ln.get("grade") == "partial"})
        ov = ck.get("overall") or {}
        out["checklist"] = {"overall": ov.get("stored"), "lines": lines}
    else:
        out["checklist"] = {"problem": err}
    ch, err = _part(lambda: sg["challenges"].read_cheats(b))
    if ch and not ch.get("problem"):
        out["cheats"] = {"unlocked": ch.get("unlocked"), "of": len(ch.get("cheats") or []),
                         "storyFlag": bool((ch.get("storyFlag") or {}).get("set")),
                         "cheats": [{"name": c.get("name"), "buttons": c.get("buttons"), "effect": c.get("effect"),
                                     "condition": c.get("condition"), "unlocked": bool(c.get("unlocked"))}
                                    for c in ch.get("cheats") or []]}
    else:
        out["cheats"] = {"problem": err or _message(Exception(ch.get("problem")))}
    fg, err = _part(lambda: sg["fog"].read(b))
    if fg:
        named = fg.get("namedRegions") or []
        out["map"] = {"regions": len(named), "revealed": sum(1 for r in named if r.get("revealed")),
                      "missing": fg.get("missing"), "mapTotal": fg.get("mapTotal"), "known": fg.get("known")}
    else:
        out["map"] = {"problem": err}
    fixes = []
    sf, err = _part(lambda: sg["storyfixes"].read(b))
    for f in (sf or {}).get("fixes") or []:
        fixes.append({"key": "story:" + f["key"], "name": f["name"], "state": f["state"], "canFix": bool(f["canFix"]),
                      "about": "Raul never calls after Heavy Lifting, so Meet Raul for Making Gainz never appears. "
                               "After loading, switch to Lucia and walk around for 2-3 minutes."
                      if f["key"] == "raulCall" else ""})
    hp, _ = _part(lambda: sg["heistprep"].read(b))
    intel = (hp or {}).get("intel") or next((h.get("intel") for h in (hp or {}).get("heists") or [] if h.get("intel")),
                                            None)
    if intel is not None:
        can = bool(intel.get("canAdd"))
        fixes.append({"key": "heist:intel", "name": "Monty's intel (The Missing Link)", "canFix": can,
                      "state": "have" if intel.get("have") else "stuck" if can else
                      {"has_intel": "have", "heist_done": "done"}.get(intel.get("why"), "not_reached"),
                      "about": "Records the intel Monty gives in The Missing Link, for a save where the interrogation "
                               "left it out, before The Cartel Heist's finale. Experimental."})
    out["fixes"] = fixes
    cs, err = _part(lambda: sg["consumables"].read(b))
    if cs:
        out["consumables"] = [{"who": c["key"], "name": c["name"], "problem": c["problem"] and _message(
            Exception(c["problem"])), "items": [{"label": x["label"], "value": x["value"], "max": x["max"],
                                                  "state": x["state"]} for x in c["consumables"]]}
                              for c in cs["characters"]]
    else:
        out["consumables"] = []
    out["teleport"] = _teleport_status(sg, b)
    return out


def _teleport_status(sg, b):
    tp, td = sg["teleport"], sg["teleportdata"]
    spots = [{"id": x[0], "area": x[1], "label": tp.label(x), "kind": x[4]} for x in td.SPOTS]
    out = {"spots": spots, "areas": list(td.AREA_ORDER)}
    try:
        st = tp._state(sg["fl"].Save(b))
    except Exception as e:  # noqa: BLE001
        out["problem"] = _message(e)
        return out
    x, y, z = st["spawn"]
    spot, dist = tp.nearest(x, y)
    out.update(character=st["character"].title(), position=[round(x, 1), round(y, 1), round(z, 1)],
               area=td.area_of(x, y), nearest=tp.label(spot), distance=round(dist))
    return out


# ---------------------------------------------------------------- writing
def _merge(a, b):
    """Two picks for one Completion part, as one: lists joined (no repeats), dicts merged, booleans or'ed."""
    out = dict(a)
    for k, v in b.items():
        if k not in out:
            out[k] = v
        elif isinstance(v, list) and isinstance(out[k], list):
            out[k] = out[k] + [x for x in v if x not in out[k]]
        elif isinstance(v, dict) and isinstance(out[k], dict):
            out[k] = {**out[k], **v}
        elif isinstance(v, bool) and isinstance(out[k], bool):
            out[k] = out[k] or v
        elif out[k] != v:
            raise ProgressError("Those lines can't be completed together; complete them one at a time.")
    return out


def complete(session, keys):
    """Complete these 100% checklist lines, each the way Save Garage's page does. -> log lines."""
    sg = _sg()
    keys = [k for k in (keys or []) if isinstance(k, str)]
    if not keys:
        raise ProgressError("Pick at least one line.")
    b = _body(session)
    act_lines = (sg["activities2"].read(b) or {}).get("lines") or []
    lines = {x["key"]: x for x in sg["checklist"].read(b, items=False)["lines"]}
    comp, stats, skipped = {}, [], []
    for k in keys:
        if k not in lines:
            raise ProgressError("That line isn't on the 100% checklist.")
        if lines[k].get("done"):
            skipped.append("%s: already done." % lines[k]["label"])
            continue
        pick = _line_pick(sg, k, act_lines)
        if pick is None:
            raise ProgressError("%s can't be completed by the tool: play it in the game." % lines[k]["label"])
        part, choice = pick
        if part == "stunts":
            sv = sg["savedit"]
            ids = [g[0] for g in sv.STUNT_GROUPS]
            stats = sv.stunt_edits(sv.section(b, sg["money"].SEC_STAT), ids)
            comp["stuntDiscovery"] = ids
            continue
        comp[part] = _merge(comp[part], choice) if part in comp else choice
    if not comp and not stats:
        return skipped or ["Nothing to change."]
    edits = {"completion": comp}
    if stats:
        edits["stats"] = stats
    return skipped + _apply(session, edits, most=15)


def cheats(session, early=False):
    """Unlock all 62 story cheats; early: also the marker that lets them be used before the story ends."""
    return _apply(session, {"completion": {"cheats": {"cheats": "all", "story_flag": bool(early)}}})


def reveal_map(session):
    return _apply(session, {"world": {"fog": "known"}})


def fix(session, key):
    if key == "story:raulCall":
        return _apply(session, {"completion": {"storyFixes": {"raulCall": True}}})
    if key == "heist:intel":
        return _apply(session, {"completion": {"heistPrep": {"intel": True}}})
    raise ProgressError("Unknown fix.")


def fill_consumables(session, who):
    if who not in ("lucia", "jason", "both"):
        raise ProgressError("Pick Lucia, Jason or both.")
    choice = {"lucia": "all", "jason": "all"} if who == "both" else {who: "all"}
    return _apply(session, {"consumables": choice})


def teleport(session, spot):
    sg = _sg()
    if not isinstance(spot, str) or spot not in sg["teleport"].SPOTS:
        raise ProgressError("Pick a place from the list.")
    return _apply(session, {"world": {"teleport": {"spot": spot}}})
