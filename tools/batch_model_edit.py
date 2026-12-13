"""Batch model edit through glTF, for in-game tests of Vice City Studio's model import.

For each entry of a list (JSON: [{"path": "<archive path of a .zdr/.zdd/.zft>", "virt": <virtual block size>}]):
extract it decoded (vicerpf cat), convert it to glTF (vicerpf convert), edit the glTF (gltf_edit.py), write the edited
vertices back into the entry (gta6ts-core model-import), and place the result in a mod folder at the entry's path.

  python batch_model_edit.py <list.json> <work folder> <mod folder> -- <gltf_edit.py options>
"""
import json, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
VICERPF = os.path.join(ROOT, "third_party", "vicerpf", "target", "release", "vicerpf.exe")
CORE = os.path.join(ROOT, "backend", "target", "release", "gta6ts-core.exe")
GAME = os.environ.get("GTA6_GAME", r"C:\Games\GTA6\GTA6")


def one(e, work, mod, edit_args):
    path, virt = e["path"], e["virt"]
    name = path.split("/")[-1]
    raw = os.path.join(work, "orig", name)
    glb_dir = os.path.join(work, "glb")
    os.makedirs(os.path.dirname(raw), exist_ok=True)
    with open(raw, "wb") as f:
        r = subprocess.run([VICERPF, "cat", os.path.join(GAME, path)], stdout=f, stderr=subprocess.PIPE)
    if r.returncode:
        return name, "cat failed: " + r.stderr.decode(errors="replace")[-300:]
    r = subprocess.run([VICERPF, "convert", os.path.join(GAME, path), "-o", glb_dir], capture_output=True)
    glb = os.path.join(glb_dir, *path.split("/")) + ".glb"
    if not os.path.exists(glb):
        return name, "convert failed: " + (r.stderr + r.stdout).decode(errors="replace")[-300:]
    edited = os.path.join(work, "edited", name + ".glb")
    os.makedirs(os.path.dirname(edited), exist_ok=True)
    r = subprocess.run([sys.executable, os.path.join(HERE, "gltf_edit.py"), glb, edited] + edit_args, capture_output=True)
    if r.returncode:
        return name, "edit failed: " + r.stderr.decode(errors="replace")[-300:]
    out = os.path.join(mod, *path.split("/"))
    r = subprocess.run([CORE, "model-import", raw, "--virt", str(virt), "--gltf", edited, "--out", out], capture_output=True)
    try:
        rep = json.loads(r.stdout)
    except ValueError:
        return name, "import: " + r.stdout.decode(errors="replace")[-300:]
    if "error" in rep:
        return name, "import: " + rep["error"]
    return name, rep["report"]


def main():
    argv = sys.argv[1:]
    edit_args = argv[argv.index("--") + 1:] if "--" in argv else []
    argv = argv[: argv.index("--")] if "--" in argv else argv
    lst, work, mod = argv[:3]
    entries = json.load(open(lst))
    results = {}
    with ThreadPoolExecutor(max_workers=8) as ex:
        for name, rep in ex.map(lambda e: one(e, work, mod, edit_args), entries):
            results[name] = rep
            ok = isinstance(rep, dict)
            print(f"{'ok  ' if ok else 'FAIL'} {name} " + (f"moved {rep['moved']} of {rep['vertices']}, order {rep['byOrder']}, uv {rep['byUv']}, followed {rep['followed']}" if ok else rep), flush=True)
    json.dump(results, open(os.path.join(work, "results.json"), "w"), indent=1)
    bad = [n for n, r in results.items() if not isinstance(r, dict)]
    print(f"{len(results) - len(bad)} written, {len(bad)} failed")


if __name__ == "__main__":
    main()
