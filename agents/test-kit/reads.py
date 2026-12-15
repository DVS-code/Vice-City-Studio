"""How often the game read given entries of a rebuilt archive, from the loader's log (vicerpf_mods.log).

  python -I reads.py <vicerpf_mods.log> <listing.jsonl> <entry path part>...

listing.jsonl: `vicerpf --exe <game exe> --names <names.txt> ls -l -r --json <mods>/rpf/levels.rpf > listing.jsonl`
(the REBUILT archive, so offsets match). Nested entries' offsets are inside their archive: this adds the
archive's own offset. Caveat: the log sees ReadFile only. Resources are read through DirectStorage, which it
does not see, so 0 reads of a model is NOT proof the game skipped it. Check frames too.
"""
import json, re, sys
log, listing, *parts = sys.argv[1:]
rows = [json.loads(l) for l in open(listing, encoding='utf8') if l.startswith('{')]
where = {r['path']: (r['offset'], r['stored']) for r in rows}
def absolute(path):
    o, n = where[path]
    parent = path.rsplit('/', 1)[0]
    while parent in where:  # an entry of a nested archive: add the archive's place
        o += where[parent][0]
        parent = parent.rsplit('/', 1)[0]
    return o, n
targets = {p: absolute(p) for p in where if any(x in p for x in parts) and not p.endswith('.rpf')}
count = {p: 0 for p in targets}
top = rows[0]['path'].split('/')[0] if rows else 'levels.rpf'
for line in open(log, encoding='utf-8', errors='ignore'):
    m = re.search(re.escape(top) + r' 0x([0-9A-Fa-f]+) \+0x([0-9A-Fa-f]+)', line)
    if m:
        o, n = int(m[1], 16), int(m[2], 16)
        for p, (to, tn) in targets.items():
            if o < to + tn and o + n > to:
                count[p] += 1
for p, c in count.items():
    print(c, p)
