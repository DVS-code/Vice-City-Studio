# Writes src/recipes.bin: which of the game's recipes (trim, lamps, colours) each vehicle has, for vehicle.spawn.
#   vicerpf vehicles <game> -o vehicles.json        (the app's work folder has one too)
#   python -I make_recipes.py vehicles.json names.txt
# names.txt: a name of a model on each line (data/names.txt has most of them). The file: for each vehicle, sorted, the name64 of
# its model (u64), where its recipes start and how many there are (u16 each); before that the count of vehicles (u32), after it the recipes (u32).
import json, re, struct, sys, pathlib

M = (1 << 64) - 1

def joaat(s):
    h = 0
    for c in s.lower().encode():
        h = (h + c) & 0xffffffff
        h = (h + (h << 10)) & 0xffffffff
        h ^= h >> 6
    h = (h + (h << 3)) & 0xffffffff
    h ^= h >> 11
    return (h + (h << 15)) & 0xffffffff

def name64(name):
    d = name.lower().encode()
    c1, c2 = 0x87c37b91114253d5, 0x4cf5ad432745937f
    rot = lambda x, r: ((x << r) | (x >> (64 - r))) & M
    mix1 = lambda k: rot(k * c1 & M, 31) * c2 & M
    mix2 = lambda k: rot(k * c2 & M, 33) * c1 & M
    h1 = h2 = 0
    n = len(d) // 16
    for i in range(n):
        a, b = struct.unpack_from('<QQ', d, 16 * i)
        h1 = (rot(h1 ^ mix1(a), 27) + h2) * 5 + 0x52dce729 & M
        h2 = (rot(h2 ^ mix2(b), 31) + h1) * 5 + 0x38495ab5 & M
    t = d[16 * n:]
    if len(t) > 8:
        h2 ^= mix2(int.from_bytes(t[8:], 'little'))
    if t:
        h1 ^= mix1(int.from_bytes(t[:8], 'little'))
    h1 ^= len(d)
    h2 ^= len(d)
    h1 = h1 + h2 & M
    h2 = h2 + h1 & M
    def f(k):
        k ^= k >> 33
        k = k * 0xff51afd7ed558ccd & M
        k ^= k >> 33
        k = k * 0xc4ceb9fe1a85ec53 & M
        return k ^ k >> 33
    return f(h1) + f(h2) & M

of = {}
for recipe, vehicle, _ in json.load(open(sys.argv[1], encoding='utf-8'))['recipes']:
    of.setdefault(int(vehicle, 16), []).append(int(recipe, 16))
names = {}
for line in open(sys.argv[2], encoding='utf-8', errors='replace'):
    for word in re.findall(r'[A-Za-z0-9_]+', line):
        if joaat(word) in of:
            names.setdefault(joaat(word), word.lower())
rows, recipes = [], []
for key, vehicle in sorted((name64(n), v) for v, n in names.items()):
    rows.append(struct.pack('<QHH', key, len(recipes), len(of[vehicle])))
    recipes += of[vehicle]
out = pathlib.Path(__file__).parent / 'src' / 'recipes.bin'
out.write_bytes(struct.pack('<I', len(rows)) + b''.join(rows) + struct.pack(f'<{len(recipes)}I', *recipes))
print(f'{len(rows)} of {len(of)} vehicles, {len(recipes)} recipes, {out.stat().st_size} bytes; a check: name64("zion2") = {name64("zion2"):016x}')
