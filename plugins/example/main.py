"""An example: replaces a word in a text file of the game. Change it into a plugin of your own."""
import json
import re

import vcs

entry = vcs.inputs["file"]
find = vcs.inputs["find"]
replace = vcs.inputs["with"] or ""

vcs.progress(None, "Reading the texts…")
with open(vcs.convert(entry), encoding="utf-8") as f:
    texts = json.load(f)  # label: text

pattern = re.escape(find)
if vcs.inputs["whole"]:
    pattern = rf"(?<!\w){pattern}(?!\w)"
pattern = re.compile(pattern, 0 if vcs.inputs["case"] else re.IGNORECASE)
changed = {}
for number, (label, text) in enumerate(texts.items()):
    new = pattern.sub(lambda _: replace, text)
    if new != text:
        changed[label] = new
        print(f"{text}  ->  {new}")
    if number % 500 == 0:
        vcs.progress(number / len(texts), "Replacing…")

# only the changed texts: the game keeps its own words for the others
if changed:
    with open(vcs.out(entry + ".json"), "w", encoding="utf-8") as f:
        json.dump(changed, f, ensure_ascii=False, indent=2)

vcs.done(f"{len(changed)} of {len(texts)} texts changed")
