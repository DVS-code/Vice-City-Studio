# Save Garage - Copyright (C) 2026 NotHGM - GNU GPL v3 with the additional terms in NOTICE; see LICENSE.
# Copied into gta6save.sg from Save Garage 1.56.2 (through After Hours Save Lab's source) by tools/vendor_sg.py:
# the only change is that imports of the other engine modules are package-relative.
"""Apply again: the Completion lines a save already reads as done where the same pick would still change the save
(Save Garage feature module, GET /api/completion/reapply). Nothing here writes a save.

WHY
  A save completed by an older Save Garage misses what later versions write for the same pick: the hoop map categories
  (pull request #96), the activity menu unlocks (#97) and the stunt county counters (#101), for example. The line's
  counter already reads full, so the page showed it as Done, with nothing to click to write the rest.

HOW IT DECIDES
  Not from the counter. For every checklist line that reads done (done, or 100 percent) and that the page can pick,
  the pick the page sends for that line (choice()) goes through the part's own apply on the save as it is, alone. The
  line is offered again only when that changes bytes; 'changes' is the number of log entries that apply wrote. The
  100% figure (checklist.apply, which savedit.apply runs after any Completion part) is left out of the check: a figure
  an older version stored a little differently would otherwise mark every line. A pick the part refuses (a layout it
  doesn't know, for example) is left out: the page's own pick would be refused the same way.

  The stunts line has no part of its own: its pick is the stat edits of savedit.stunt_edits for every stunt type
  already fully done, plus those types' map categories (savedit.STUNT_DISCOVERY, discovery.apply with allow_stunt),
  as the page sends them ('stuntDiscovery'). It counts as a change when either would change the save.

  The race challenges, once every challenge reads gold in the stats, are picked at 'full' (with unverified_ok, as the
  page sends an inferred line's 'full'): that only raises the medal the map reads, which Raise to gold before 1.51.0
  and the counter pick never wrote (issue #117). The shooting ranges' 'full' (a verified line) writes each course's
  own medals in every range pool the game has made (SHOOTING RANGE RECORDS), so a save played on since, with more
  pools, is offered it again.

  Left out: lines with no pick on the page (the story, the experiments: Bret's decks, the scan targets, Kenton's sets,
  the flamingos and playlists, optional tasks and gang operations) and a medal line below gold, which the page
  already offers as "Raise to gold".

WHAT IT RETURNS
  check(b) -> {line key: {'part': the Completion part (or 'stunts'), 'choice': the pick, 'changes': n}} for each line
  that applying again would change. Applying a pick and checking again offers it no more: every part's apply is
  idempotent (tests/test_reapply.py).
"""
from . import compendium
from . import discovery
from . import challenges
from . import gyms
from . import activities
from . import robberies
from . import fencing
from . import activities2
from . import hoops
from . import vehicles_compendium
from . import collectibles2 as collectibles
from . import checklist
from . import money
from . import savedit

FEATURE = 'reapply'

# each checklist line the page picks, as the page picks it (ui/app.js LINE_PICK and FEAT_ALL): (part, choice)
PICKS = {
    'bankjobs': ('robberies', {'lines': ['bankjobs'], 'vaults': 'large'}),
    'paydayloans': ('robberies', {'lines': ['paydayloans'], 'vaults': 'large'}),
    'smashngrabs': ('robberies', {'lines': ['smashngrabs'], 'vaults': 'large'}),
    'stickups': ('robberies', {'lines': ['stickups'], 'vaults': 'large'}),
    'vaults': ('robberies', {'lines': ['vaults'], 'vaults': 'large'}),
    'narcotics': ('fencing', {'lines': ['narcotics'], 'character': 'lucia'}),
    'jewelry': ('fencing', {'lines': ['jewelry'], 'character': 'lucia'}),
    'markedbills': ('fencing', {'lines': ['markedbills'], 'character': 'lucia'}),
    'vehiclesfenced': ('fencing', {'lines': ['vehicles'], 'character': 'lucia'}),
    'cardsets': ('collectibles', {'categories': ['cards'], 'card_items': 'skip', 'watch_items': 'skip'}),
    'magazines': ('collectibles', {'categories': ['magazines'], 'card_items': 'skip', 'watch_items': 'skip'}),
    'styles': ('collectibles', {'categories': ['watches'], 'card_items': 'skip', 'watch_items': 'skip'}),
    'meditation': ('activities', {'spots': 'all', 'character': 'lucia'}),
    'hoops': ('hoops', {'hoops': 'all', 'scored': True, 'county_counters': 'update'}),
    'vehicles': ('vehicles', {'count': 'min'}),
    'challenges': ('challenges', {'categories': 'all'}),
    'animals': ('compendium', {'groups': ['animals']}),
    'weapons': ('compendium', {'groups': ['weapons']}),
}
# 1.52.0 (issue #117): the race challenges are an 'inferred' line, so the page's pick for them is the counter, which never
# raises the map's medal ints; once every challenge is gold in the stats, Apply again picks 'full' for them
MEDAL_INT_LINES = ('racechallenges',)
ACTIVITY_LINES = ('races', 'racechallenges', 'shootingranges', 'videogames', 'pool', 'minigolf', 'drones')
APPLY = {'compendium': compendium.apply, 'discovery': discovery.apply, 'challenges': challenges.apply, 'gyms': gyms.apply,
         'activities': activities.apply, 'robberies': robberies.apply, 'fencing': fencing.apply,
         'activities2': activities2.apply, 'hoops': hoops.apply, 'vehicles': vehicles_compendium.apply,
         'collectibles': collectibles.apply}


def _can_raise(line):
    """The page's canRaise: a medal line that reads done with courses below gold (offered as "Raise to gold")."""
    old_silver = (line.get('medals') or {}).get('silver', 0) > 0 and line.get('counter', 0) > line.get('done', 0)
    return (line.get('belowGold') or 0) > 0 and line.get('counter', 0) >= line.get('of', 0) \
        and (line.get('confidence') == 'verified' or old_silver)


def activity_choice(line):
    """The page's pick for one activity line (actPick): 'full' on a verified, tested or experimental line (the
    experimental ones with unverified_ok, as the page sends them), else the counter."""
    conf = line.get('confidence')
    full = conf in ('verified', 'tested', 'experimental')
    return {'lines': [line['key']], 'level': {line['key']: 'full' if full else 'counter'}, 'unverified_ok': conf == 'experimental'}


def choice(key, act_lines=None):
    """(part, pick) for a checklist line the page picks, or None. act_lines: activities2.read()['lines']."""
    if key in PICKS:
        part, c = PICKS[key]
        return part, dict(c)
    if key in ACTIVITY_LINES:
        line = next((x for x in act_lines or [] if x.get('key') == key), None)
        if line is None or _can_raise(line):
            return None
        if key in MEDAL_INT_LINES and line.get('belowGold') == 0 and (line.get('counter') or 0) >= (line.get('of') or 0):
            # every challenge at gold in the stats: 'full' then writes only what the stats don't hold, the medal the map
            # reads (activities2.RACE_MEDAL_INT), on a save an older version, or the game since, left it on silver
            return 'activities2', {'lines': [key], 'level': {key: 'full'}, 'unverified_ok': True}
        return 'activities2', activity_choice(line)
    return None


def _changes(b, part, pick):
    """How many log entries the part's apply writes on b, 0 when it changes nothing or refuses."""
    try:
        nb, log = APPLY[part](b, pick)
    except (money.SaveError, KeyError, ValueError, TypeError, IndexError):    # refused: the page's pick would be too
        return 0
    return (len(log) or 1) if nb != b else 0


def stunts_choice(b, stunts=None):
    """The stunt types fully done in this save, the page's pick for the stunts line, and how much applying it again
    changes: ([group ids], changes). stunts: savedit.stunts() of this save, if read already."""
    sec = savedit.section(b, money.SEC_STAT)
    groups = (stunts or savedit.stunts(sec))['groups']
    ids = [g['id'] for g in groups if g['count'] and g['done'] >= g['count']]
    if not ids:
        return [], 0
    n = len(savedit.stunt_edits(sec, ids))
    cats = [savedit.STUNT_DISCOVERY[i] for g in ids for i in savedit.STUNT_DISCOVERY_IDS.get(g, ())]
    n += _changes(b, 'discovery', {'categories': cats, 'allow_stunt': True})
    return ids, n


def check(b, parts=None):
    """{line key: {'part', 'choice', 'changes'}}: the done checklist lines a pick would still change (see the module
    docstring). parts: what /api/completion read for this save ('checklist', 'activities2', 'stunts'), if at hand."""
    parts = parts or {}
    ck = parts.get('checklist') or checklist.read(b, items=False)
    act = parts.get('activities2')
    out = {}
    for line in ck.get('lines') or []:
        key = line.get('key')
        if not (line.get('done') or (line.get('percent') or 0) >= 100):
            continue
        if key == 'stunts':
            ids, n = stunts_choice(b, parts.get('stunts'))
            if n:
                out[key] = {'part': 'stunts', 'choice': {'groups': ids}, 'changes': n}
            continue
        if key in ACTIVITY_LINES and act is None:
            try:
                act = activities2.read(b)
            except Exception:                      # a save whose activities can't be read: the page can't pick them either
                act = {'lines': []}
        c = choice(key, (act or {}).get('lines'))
        if not c:
            continue
        n = _changes(b, *c)
        if n:
            out[key] = {'part': c[0], 'choice': c[1], 'changes': n}
    return out
