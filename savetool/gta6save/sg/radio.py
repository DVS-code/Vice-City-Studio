# Save Garage - Copyright (C) 2026 NotHGM - GNU GPL v3 with the additional terms in NOTICE; see LICENSE.
# Copied into gta6save.sg from Save Garage 1.56.2 (through After Hours Save Lab's source) by tools/vendor_sg.py:
# the only change is that imports of the other engine modules are package-relative.
"""Radio track unlocks (Save Garage feature module, the World tab; board card gta-main-55): turn on the story-gated
radio tracks a save already lists as locked. Experimental, not tested on a PS5.

WHERE IT LIVES (ScriptSaveBlock 24d043f2 / ScriptRadioFlow 1ed95b5e / 45a134ec)
  UnlockedRadioTrackListSaveData bc15b440: [{StationId 3a1b32bb, TrackId 30712217 (both {"$data":"0x%08x"}),
  Unlocked fc48fc80 (true / false)}]. 9 rows early in the story, up to 128 late on. Most tracks are listed under two
  stations. UnlockedRadioStationSaveData 9628c93b (The Vault Radio, late in the story) is never written here.
  Ordinary songs have no row: their playlists live in the audio data, so only these story-gated tracks can be turned
  on, and only the ones the save lists.

WHAT THE GAME DOES (the owner's playthrough, backups 20261124 SARC0000 -> SARC0005, game-written)
  Rows are only ever appended; earlier rows keep their place. Unlocked changes in place both ways: c2faf71c/d3413af0
  went from false to true (SARC0004 -> SARC0005), and VCRR's talk episodes (station a7e557a1; their TrackIds are
  joaat('rad_talk_eaf_NNN')) go from true back to false after they air. Across 152 saves, VCRR holds 1,328 of the
  1,474 rows at false; the other stations hold a few each (Flash FM, Vice City FM, V-Rock and others).

WHAT IT WRITES ('unlock': 'music' or 'all')
  'music': every row at false whose station isn't VCRR gets true, in place; 'all': VCRR's talk episodes too (the game
  locks them again after they air, so they may simply be locked again). Only the word false of those rows changes to
  true; the rows, their order and every other byte of the section stay as they are. The read-back checks that the list
  is the old one with exactly those rows changed, and that every other section is unchanged. A second run changes
  nothing.

RISK: experimental, not tested on a PS5. The write is the game's own (a row flipped in place); the game's radio script
may lock a track again on load, and a story-gated track may play before its story moment.
"""
import json

from . import featurelib as fl
from . import heistprep

FEATURE = 'radio'
SEC = 0x1ed95b5e                                   # ScriptRadioFlow
SCRIPT, INNER = '$0x24d043f2', '$0x45a134ec'
K_TRACKS = '$0xbc15b440'                           # UnlockedRadioTrackListSaveData
K_STATION, K_TRACK, K_ON = '$0x3a1b32bb', '$0x30712217', '$0xfc48fc80'
VCRR = 0xa7e557a1
# station names from the game text (RADIO_*) and the hash database's station keys
STATIONS = {0x48548c26: 'Media Player', 0x89290e4e: 'Flash FM', 0xa7e557a1: 'VCRR', 0xc93a6878: 'V-Rock',
            0xf7aa5da0: 'Vice City FM', 0xbd4f1e73: 'Honey FM', 0xa9a65866: 'Cocoteo FM', 0x5869fb39: 'The Chamber 106.6',
            0xcbecb4f9: 'Stockyard FM', 0xef31c3e4: 'Kaleidoscope FM', 0xf3992334: 'AfroBank FM', 0xbd3ee99f: 'Gloriana Blues Radio',
            0x6c585bec: 'Emotion 98.3', 0x52d5c2c4: 'Symphony FM', 0x1e46dd6f: 'Radio La Ola', 0xf2082835: 'Back Country Radio',
            0xcbc02b72: 'Dirty South Classics', 0x914c61b6: 'The Vault Radio'}


def _rows(t):
    """(list start, [(station, track, unlocked, (value start, value end) of Unlocked)])."""
    inner_s, _ = fl.walk(t, SCRIPT, fl.key(SEC), INNER)
    lst, _ = fl.member(t, inner_s, K_TRACKS)
    out = []
    for s, e in fl.elements(t, lst):
        m = fl.members(t, s)
        if sorted(k for k, _, _ in m) != sorted((K_STATION, K_TRACK, K_ON)):
            raise fl.FeatureError('layout_changed')
        v = {}
        for k, vs, ve in m:
            if k == K_ON:
                tok = t[vs:ve]
                if tok not in (b'true', b'false'):
                    raise fl.FeatureError('layout_changed')
                v[k] = (tok == b'true', (vs, ve))
            else:
                v[k] = heistprep._id(t, vs)
        out.append((v[K_STATION], v[K_TRACK], v[K_ON][0], v[K_ON][1]))
    return lst, out


def read(b):
    """The radio track rows of this save (GET /api/world's 'radio'): per station its rows and how many are locked."""
    try:
        _, rows = _rows(fl.Save(b).text(SEC))
    except (fl.money.SaveError, ValueError, KeyError, IndexError):
        return {'feature': FEATURE, 'stations': [], 'problem': 'layout_changed', 'risk': 'experimental'}
    by = {}
    for st, _, on, _ in rows:
        x = by.setdefault(st, {'id': fl.hexid(st), 'name': STATIONS.get(st), 'rows': 0, 'locked': 0, 'talk': st == VCRR})
        x['rows'] += 1
        x['locked'] += not on
    stations = sorted(by.values(), key=lambda x: (x['talk'], x['name'] is None, x['name'] or '', x['id']))
    music = sum(x['locked'] for x in stations if not x['talk'])
    talk = sum(x['locked'] for x in stations if x['talk'])
    return {'feature': FEATURE, 'stations': stations, 'rows': len(rows), 'lockedMusic': music, 'lockedTalk': talk,
            'risk': 'experimental'}


def apply(b, choice):
    """choice: {'unlock': 'music' | 'all'}. -> (new bytes, log). Refusals: bad_request, layout_changed, verify_failed."""
    if not isinstance(choice, dict) or set(choice) - {'unlock'} or choice.get('unlock') not in ('music', 'all', None):
        raise fl.FeatureError('bad_request')
    if not choice.get('unlock'):
        return b, []
    talk = choice['unlock'] == 'all'
    s = fl.Save(b)
    before = s.text(SEC)
    _, rows = _rows(before)
    pick = [i for i, (st, _, on, _) in enumerate(rows) if not on and (talk or st != VCRR)]
    if not pick:
        return b, []
    t = before
    for i in reversed(pick):                       # from the end, so the earlier spans hold
        vs, ve = rows[i][3]
        t = t[:vs] + b'true' + t[ve:]
    _, rows2 = _rows(t)
    want = [(st, tr, on or i in set(pick)) for i, (st, tr, on, _) in enumerate(rows)]
    if [(st, tr, on) for st, tr, on, _ in rows2] != want or len(t) != len(before) - len(pick):
        raise fl.FeatureError('verify_failed')
    d0, d1 = json.loads(before), json.loads(t)
    for r in d1[SCRIPT][fl.key(SEC)][INNER][K_TRACKS]:
        r[K_ON] = None
    for r in d0[SCRIPT][fl.key(SEC)][INNER][K_TRACKS]:
        r[K_ON] = None
    if d0 != d1:
        raise fl.FeatureError('verify_failed')
    s.set_text(SEC, t)
    out = s.build()
    heistprep._others_unchanged(b, out, SEC, t)
    n_talk = sum(1 for i in pick if rows[i][0] == VCRR)
    log = [{'what': 'radio', 'label': 'Locked radio tracks', 'from': len([r for r in rows if not r[2]]),
            'to': len([r for r in rows2 if not r[2]]), 'unlocked': len(pick) - n_talk, 'talk': n_talk}]
    return out, log
