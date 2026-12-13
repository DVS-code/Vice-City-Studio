"""Remodels a glTF binary (.glb) with new topology, standing in for a mesh rebuilt in Blender, for testing GTA6 Tech
Studio's new-topology writer (gta6ts-core model-replace).

  python gltf_remodel.py in.glb out.glb [--cell METRES] [--sign W,H,D]

--cell  merges the vertices of every primitive on a grid of that size (vertex clustering): a lighter, faceted mesh
        with its own vertices and triangles (none of the original counts or order survive).
--sign  adds a new box W x H x D metres to the front of the model at chest height (geometry the model never had),
        to the primitive nearest to that place.

The glTF is read as vicerpf writes it (y up; a ped faces +z there, as run 7 showed: a board placed at -z hung on
Jason's back) and written as one buffer.
"""
import argparse, json, struct

import numpy as np


def read(path):
    b = open(path, "rb").read()
    jl = struct.unpack_from("<I", b, 12)[0]
    j = json.loads(b[20:20 + jl])
    bo = 20 + jl
    return j, b[bo + 8:bo + 8 + struct.unpack_from("<I", b, bo)[0]]


def arr(j, bin_, i):
    acc = j["accessors"][i]
    v = j["bufferViews"][acc["bufferView"]]
    n = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[acc["type"]]
    dt = {5126: np.float32, 5125: np.uint32, 5123: np.uint16, 5121: np.uint8}[acc["componentType"]]
    start = v.get("byteOffset", 0) + acc.get("byteOffset", 0)
    return np.frombuffer(bin_, dtype=dt, count=acc["count"] * n, offset=start).reshape(acc["count"], n).copy()


def cluster(pos, uv, idx, cell):
    keys = np.floor(pos / cell).astype(np.int64)
    _, inv, counts = np.unique(keys, axis=0, return_inverse=True, return_counts=True)
    inv = inv.reshape(-1)
    m = counts.size
    npos = np.zeros((m, 3)); np.add.at(npos, inv, pos); npos /= counts[:, None]
    nuv = None
    if uv is not None:
        nuv = np.zeros((m, 2)); np.add.at(nuv, inv, uv); nuv /= counts[:, None]
    tris = inv[idx.reshape(-1, 3)]
    ok = (tris[:, 0] != tris[:, 1]) & (tris[:, 1] != tris[:, 2]) & (tris[:, 0] != tris[:, 2])
    tris = tris[ok]
    first = np.unique(np.sort(tris, axis=1), axis=0, return_index=True)[1]  # one of each triangle, first winding
    tris = tris[np.sort(first)]
    used = np.unique(tris)
    remap = -np.ones(m, dtype=np.int64); remap[used] = np.arange(used.size)
    return npos[used], (nuv[used] if nuv is not None else None), remap[tris]


def normals(pos, tris):
    n = np.zeros_like(pos)
    fn = np.cross(pos[tris[:, 1]] - pos[tris[:, 0]], pos[tris[:, 2]] - pos[tris[:, 0]])
    for k in range(3):
        np.add.at(n, tris[:, k], fn)
    l = np.linalg.norm(n, axis=1, keepdims=True)
    return n / np.where(l > 0, l, 1)


def box(centre, size, uv0):
    cx, cy, cz = centre; w, h, d = (s / 2 for s in size)
    faces = [((0, 0, 1), [(-w, -h, d), (w, -h, d), (w, h, d), (-w, h, d)]), ((0, 0, -1), [(w, -h, -d), (-w, -h, -d), (-w, h, -d), (w, h, -d)]),
             ((1, 0, 0), [(w, -h, d), (w, -h, -d), (w, h, -d), (w, h, d)]), ((-1, 0, 0), [(-w, -h, -d), (-w, -h, d), (-w, h, d), (-w, h, -d)]),
             ((0, 1, 0), [(-w, h, d), (w, h, d), (w, h, -d), (-w, h, -d)]), ((0, -1, 0), [(-w, -h, -d), (w, -h, -d), (w, -h, d), (-w, -h, d)])]
    P, N, U, T = [], [], [], []
    for nrm, quad in faces:
        b = len(P)
        for k, (x, y, z) in enumerate(quad):
            P.append((cx + x, cy + y, cz + z)); N.append(nrm); U.append((uv0[0] + 0.1 * (k in (1, 2)), uv0[1] + 0.1 * (k >= 2)))
        T += [(b, b + 1, b + 2), (b, b + 2, b + 3)]
    return np.array(P), np.array(N, dtype=float), np.array(U), np.array(T)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src"); ap.add_argument("dst")
    ap.add_argument("--cell", type=float, default=0.0)
    ap.add_argument("--sign", default="")
    a = ap.parse_args()
    j, bin_ = read(a.src)
    prims = []
    for m in j["meshes"]:
        for p in m["primitives"]:
            at = p["attributes"]
            if "POSITION" not in at or p.get("mode", 4) != 4:
                continue
            pos = arr(j, bin_, at["POSITION"]).astype(float)
            uv = arr(j, bin_, at["TEXCOORD_0"]).astype(float) if "TEXCOORD_0" in at else None
            idx = arr(j, bin_, p["indices"]).reshape(-1).astype(np.int64) if "indices" in p else np.arange(len(pos))
            if a.cell:
                pos, uv, tris = cluster(pos, uv, idx, a.cell)
            else:
                tris = idx.reshape(-1, 3)
            prims.append(dict(name=m.get("name", ""), pos=pos, uv=uv, tris=tris, nrm=normals(pos, tris), material=p.get("material")))
    if a.sign:
        w, h, d = (float(x) for x in a.sign.split(","))
        allp = np.concatenate([p["pos"] for p in prims])
        lo, hi = allp.min(0), allp.max(0)
        centre = ((lo[0] + hi[0]) / 2, lo[1] + 0.72 * (hi[1] - lo[1]), hi[2] + d / 2 - 0.02)
        k = int(np.argmin([np.linalg.norm(p["pos"] - centre, axis=1).min() for p in prims]))
        P, N, U, T = box(centre, (w, h, d), (0.05, 0.05))
        p = prims[k]
        base = len(p["pos"])
        p["pos"] = np.vstack([p["pos"], P]); p["nrm"] = np.vstack([p["nrm"], N])
        if p["uv"] is not None:
            p["uv"] = np.vstack([p["uv"], U])
        p["tris"] = np.vstack([p["tris"], T + base])
    # write: one mesh, one primitive each, one buffer
    out = bytearray(); views = []; accs = []; meshes = []

    def add(data, ctype, typ, target, minmax=False):
        while len(out) % 4: out.append(0)
        raw = data.tobytes(); views.append({"buffer": 0, "byteOffset": len(out), "byteLength": len(raw), "target": target}); out.extend(raw)
        acc = {"bufferView": len(views) - 1, "componentType": ctype, "count": len(data), "type": typ}
        if minmax: acc["min"] = data.min(0).tolist(); acc["max"] = data.max(0).tolist()
        accs.append(acc); return len(accs) - 1

    total_v = total_t = 0
    for p in prims:
        attrs = {"POSITION": add(p["pos"].astype(np.float32), 5126, "VEC3", 34962, True), "NORMAL": add(p["nrm"].astype(np.float32), 5126, "VEC3", 34962)}
        if p["uv"] is not None:
            attrs["TEXCOORD_0"] = add(p["uv"].astype(np.float32), 5126, "VEC2", 34962)
        prim = {"attributes": attrs, "indices": add(p["tris"].reshape(-1).astype(np.uint32), 5125, "SCALAR", 34963)}
        meshes.append({"name": p["name"], "primitives": [prim]})
        total_v += len(p["pos"]); total_t += len(p["tris"])
    jj = {"asset": {"version": "2.0", "generator": "gltf_remodel.py"}, "buffers": [{"byteLength": len(out)}], "bufferViews": views,
          "accessors": accs, "meshes": meshes, "nodes": [{"mesh": i} for i in range(len(meshes))], "scenes": [{"nodes": list(range(len(meshes)))}], "scene": 0}
    js = json.dumps(jj, separators=(",", ":")).encode(); js += b" " * (-len(js) % 4)
    out += b"\0" * (-len(out) % 4)
    blob = struct.pack("<4sII", b"glTF", 2, 28 + len(js) + len(out)) + struct.pack("<I4s", len(js), b"JSON") + js + struct.pack("<I4s", len(out), b"BIN\0") + bytes(out)
    open(a.dst, "wb").write(blob)
    print(f"{len(prims)} primitives, {total_v} vertices, {total_t} triangles -> {a.dst}")


if __name__ == "__main__":
    main()
