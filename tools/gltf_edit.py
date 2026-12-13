"""Scripted edits of a glTF binary (.glb), standing in for an edit made in Blender, for testing Vice City Studio's
glTF import (gta6ts-core model-import).

  python gltf_edit.py in.glb out.glb [--inflate METRES] [--shuffle]

--inflate  moves every vertex along its normal (a "puffed up" mesh).
--lift F:DY  raises every vertex above the height F (0 to 1, of the model's own height) by up to DY metres,
           blending in over 0.15 m (a car's roof raised, its windows stretched).
--shuffle  writes every primitive's vertices in another order and renumbers its triangles, as Blender's
           exporter does, so the importer must match vertices by UV and place instead of by order.
"""
import argparse, json, random, struct

import numpy as np


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("dst")
    ap.add_argument("--inflate", type=float, default=0.0)
    ap.add_argument("--lift", default="")
    ap.add_argument("--shuffle", action="store_true")
    a = ap.parse_args()

    b = open(a.src, "rb").read()
    jl = struct.unpack_from("<I", b, 12)[0]
    j = json.loads(b[20:20 + jl])
    bo = 20 + jl
    bin_ = bytearray(b[bo + 8:bo + 8 + struct.unpack_from("<I", b, bo)[0]])

    def arr(i):
        acc = j["accessors"][i]
        v = j["bufferViews"][acc["bufferView"]]
        ncomp = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[acc["type"]]
        dt = {5126: np.float32, 5125: np.uint32, 5123: np.uint16, 5121: np.uint8}[acc["componentType"]]
        start = v.get("byteOffset", 0) + acc.get("byteOffset", 0)
        assert "byteStride" not in v or v["byteStride"] == ncomp * np.dtype(dt).itemsize
        return np.frombuffer(bin_, dtype=dt, count=acc["count"] * ncomp, offset=start).reshape(acc["count"], ncomp).copy(), start

    def put(i, data):
        _, start = arr(i)
        raw = data.tobytes()
        bin_[start:start + len(raw)] = raw
        if j["accessors"][i]["type"] == "VEC3" and j["accessors"][i]["componentType"] == 5126 and "min" in j["accessors"][i]:
            j["accessors"][i]["min"] = data.min(0).tolist()
            j["accessors"][i]["max"] = data.max(0).tolist()

    lift = None
    if a.lift:
        frac, dy = (float(x) for x in a.lift.split(":"))
        ys = [arr(p["attributes"]["POSITION"])[0][:, 1] for m in j["meshes"] for p in m["primitives"] if "POSITION" in p["attributes"]]
        lo, hi = min(y.min() for y in ys), max(y.max() for y in ys)
        lift = (lo + frac * (hi - lo), dy)

    rng = random.Random(7)
    prims = 0
    for m in j["meshes"]:
        for p in m["primitives"]:
            at = p["attributes"]
            if "POSITION" not in at:
                continue
            pos, _ = arr(at["POSITION"])
            if a.inflate and "NORMAL" in at:
                nrm, _ = arr(at["NORMAL"])
                pos = pos + nrm * a.inflate
            if lift:
                y0, dy = lift
                pos = pos.copy()
                pos[:, 1] += dy * np.clip((pos[:, 1] - y0) / 0.15, 0.0, 1.0)
            if a.shuffle and "indices" in p:
                n = len(pos)
                perm = list(range(n))
                rng.shuffle(perm)            # new vertex k is old vertex perm[k]
                inv = np.empty(n, dtype=np.int64)
                inv[perm] = np.arange(n)
                for key, acc in at.items():
                    data = pos if key == "POSITION" else arr(acc)[0]
                    put(acc, data[perm])
                idx, _ = arr(p["indices"])
                put(p["indices"], inv[idx.astype(np.int64)].astype(idx.dtype))
            else:
                put(at["POSITION"], pos.astype(np.float32))
            prims += 1

    js = json.dumps(j, separators=(",", ":")).encode()
    js += b" " * (-len(js) % 4)
    bin_ += b"\0" * (-len(bin_) % 4)
    out = struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(js) + 8 + len(bin_))
    out += struct.pack("<I4s", len(js), b"JSON") + js + struct.pack("<I4s", len(bin_), b"BIN\0") + bytes(bin_)
    open(a.dst, "wb").write(out)
    print(f"{prims} primitives written to {a.dst}")


if __name__ == "__main__":
    main()
