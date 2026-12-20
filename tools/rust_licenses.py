"""Collects the licences of the Rust crates that go into the tools and the scripts' DLL: packaging/licenses/rust-crates.txt.

  python tools/rust_licenses.py          run it again when a Cargo.lock changes
"""
import json
import os
import re
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TARGET = "x86_64-pc-windows-msvc"
TOOLS = [("backend", "gta6ts-core"), (os.path.join("third_party", "vicerpf"), "vicerpf"), ("gamelink", "vcs-gamelink")]


def crates(folder, name):
    out = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
                         cwd=os.path.join(ROOT, folder), capture_output=True, check=True).stdout
    meta = json.loads(out)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo, seen = [next(i for i, p in packages.items() if p["name"] == name)], set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return [packages[i] for i in seen]


def outside(package):
    """Whether it is a crate of someone else's that is kept in third_party (vicerpf has a licence file of its own)."""
    folder = os.path.abspath(package["manifest_path"])
    return not package["source"] and any(folder.startswith(os.path.join(ROOT, "third_party", n) + os.sep) for n in ("openvi", "sixng"))


def texts(package):
    """The licence and notice files of a crate; those of its repository for a crate in a folder of one."""
    folder = os.path.dirname(package["manifest_path"])
    while True:
        found = [f for f in sorted(os.listdir(folder)) if re.match(r"(?i)(licen[cs]e|copying|notice|copyright|unlicense|third_party_notices)", f)
                 and os.path.isfile(os.path.join(folder, f))]
        up = os.path.dirname(folder)
        if found or not ("checkouts" in up and os.path.basename(os.path.dirname(up)) != "checkouts" or outside(package) and os.path.basename(up) != "third_party"):
            break
        folder = up
    for f in found:
        with open(os.path.join(folder, f), encoding="utf-8", errors="replace") as h:
            yield "\n".join(line.rstrip() for line in h.read().strip().splitlines())


def main():
    all_of = {(p["name"], p["version"]): p for folder, name in TOOLS for p in crates(folder, name) if p["source"] or outside(p)}
    by_text, none = {}, []
    for (name, version), p in sorted(all_of.items()):
        mine = list(texts(p))
        if not mine:
            none.append(f"{name} {version}: {p['license']}; {', '.join(p['authors']) or 'authors not named'}; {p['repository'] or ''}")
        for t in mine:
            by_text.setdefault(t, []).append(f"{name} {version}")
    with open(os.path.join(ROOT, "packaging", "licenses", "rust-crates.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("Rust crates in gta6ts-core.exe, vicerpf.exe and vcs_gamelink.dll, with their licences.\n\n")
        for (name, version), p in sorted(all_of.items()):
            f.write(f"{name} {version} - {p['license'] or 'see below'} - {p['repository'] or ''}\n")
        if none:
            f.write("\nWithout a licence file of their own:\n" + "\n".join(none) + "\n")
        for t, names in by_text.items():
            f.write(f"\n{'=' * 100}\n{', '.join(names)}\n{'=' * 100}\n\n{t}\n")
    print(len(all_of), "crates,", len(none), "without a licence file")


main()
