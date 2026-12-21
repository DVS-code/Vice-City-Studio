import sys, json, struct
d = open(sys.argv[1], 'rb').read()
n = struct.unpack_from('<I', d, 12)[0]
j = json.loads(d[20:20 + n])
imgs = j.get('images', []); tex = j.get('textures', [])
def tname(t):
    if t is None: return '-'
    s = tex[t['index']].get('source'); im = imgs[s] if s is not None else {}
    return im.get('uri') or im.get('name') or f'img{s}'
seen = set()
for m in j['meshes']:
    for p in m['primitives']:
        mat = j['materials'][p['material']] if 'material' in p else {}
        key = (m['name'].split('/')[0], p.get('material'))
        if key in seen: continue
        seen.add(key)
        if len(sys.argv) > 2 and sys.argv[2] not in m['name']: continue
        pbr = mat.get('pbrMetallicRoughness', {})
        print(m['name'][:60], '|', mat.get('name', '')[:40], '| base', tname(pbr.get('baseColorTexture')), pbr.get('baseColorFactor'), '| normal', tname(mat.get('normalTexture')), '| mr', tname(pbr.get('metallicRoughnessTexture')), pbr.get('roughnessFactor'), '| ext', list(mat.get('extensions', {}).keys()), mat.get('alphaMode'))
