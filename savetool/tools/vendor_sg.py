"""Copy Save Garage's save engine (1.56.2, through After Hours Save Lab's source) into gta6save/sg/.

The modules are copied as they are, with one change: their imports of each other are made package-relative
("import money" -> "from . import money"), so they live inside gta6save as gta6save.sg. Nothing else in them changes.
Only the modules the save edits need are copied (everything savedit.apply, teleport and reapply import, at the top or
inside a function); the app server, updater, sign-in, cloud, PS5-network and installer modules are left out.

Source: research/external/after-hours-save-lab/engine (a read-only copy). Save Garage by NotHGM, GPL-3.0 with the
additional terms in its NOTICE (gta6save/data/SAVE-GARAGE-NOTICE.txt); After Hours Save Lab is an unofficial modified
version of it under the same licence.
Run from the gta6-save-tool folder: python tools/vendor_sg.py
"""
from __future__ import annotations

import ast
import os
import re
import shutil

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(os.path.dirname(HERE), "research", "external", "after-hours-save-lab", "engine")
OUT = os.path.join(HERE, "gta6save", "sg")
ROOTS = ("savedit", "teleport", "reapply", "trophydata")
LEFT_OUT = {"app", "bootstrap", "desktop_window", "drafts", "encsave", "garlic", "installtoken", "localworker",
            "models3d", "relayworker", "slotreuse", "updater", "winfirewall", "main", "platforms", "xboxsave",
            "cloudcheck", "poolrouting", "ed25519", "savetimes"}
NOTE = ("# Copied into gta6save.sg from Save Garage 1.56.2 (through After Hours Save Lab's source) by tools/vendor_sg.py:\n"
        "# the only change is that imports of the other engine modules are package-relative.\n")


def _imports(path, mods):
    t = ast.parse(open(path, encoding="utf-8").read())
    out = set()
    for n in ast.walk(t):
        if isinstance(n, ast.Import):
            out |= {a.name for a in n.names if a.name in mods}
        elif isinstance(n, ast.ImportFrom) and n.level == 0 and n.module in mods:
            out.add(n.module)
    return out


def closure(mods):
    seen, todo = set(), list(ROOTS)
    while todo:
        m = todo.pop()
        if m in seen:
            continue
        if m in LEFT_OUT:
            raise SystemExit("%s is needed but left out" % m)
        seen.add(m)
        todo += _imports(os.path.join(SRC, m + ".py"), mods)
    return seen


def rewrite(text, mods):
    lines = text.split("\n")
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)import ([\w ,]+?)(\s*(#.*)?)$", line)
        if m:
            names = [x.strip() for x in m.group(2).split(",")]
            ours = [x for x in names if x.split(" as ")[0].strip() in mods]
            if ours:
                if len(ours) != len(names):
                    raise SystemExit("mixed import line: %r" % line)
                lines[i] = "%sfrom . import %s%s" % (m.group(1), ", ".join(names), m.group(3))
            continue
        m = re.match(r"^(\s*)from (\w+) import (.*)$", line)
        if m and m.group(2) in mods:
            lines[i] = "%sfrom .%s import %s" % (m.group(1), m.group(2), m.group(3))
    return "\n".join(lines)


def main():
    mods = {f[:-3] for f in os.listdir(SRC) if f.endswith(".py")}
    need = closure(mods)
    if os.path.isdir(OUT):
        shutil.rmtree(OUT)
    os.makedirs(OUT)
    for m in sorted(need):
        with open(os.path.join(SRC, m + ".py"), encoding="utf-8", newline="") as f:
            text = f.read()
        new = rewrite(text, mods)
        t = ast.parse(new)
        for n in ast.walk(t):                       # nothing may still import an engine module by its bare name
            if isinstance(n, ast.Import) and any(a.name in mods for a in n.names) or \
                    isinstance(n, ast.ImportFrom) and n.level == 0 and n.module in mods:
                raise SystemExit("%s:%d still imports an engine module absolutely" % (m, n.lineno))
        head = ""
        if new.startswith("# Save Garage"):         # keep their copyright line first
            first, _, rest = new.partition("\n")
            head, new = first + "\n", rest
        with open(os.path.join(OUT, m + ".py"), "w", encoding="utf-8", newline="") as f:
            f.write(head + NOTE + new)
    with open(os.path.join(OUT, "__init__.py"), "w", encoding="utf-8", newline="\n") as f:
        f.write('"""Save Garage\'s save engine (1.56.2), copied by tools/vendor_sg.py. Save Garage by NotHGM\n'
                '(https://github.com/NotHGM/save-garage), GPL-3.0 with the additional terms in its NOTICE\n'
                '(gta6save/data/SAVE-GARAGE-NOTICE.txt). Used through gta6save.sgbridge."""\n')
    size = sum(os.path.getsize(os.path.join(OUT, m + ".py")) for m in need)
    print("wrote %d modules (%d KB) to %s" % (len(need), size // 1024, OUT))


if __name__ == "__main__":
    main()
