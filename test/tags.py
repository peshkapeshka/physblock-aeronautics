"""Ссылки на теги в данных аддона, которых никто не объявляет: аддон, physblock, jar, сама игра."""
import json, pathlib, sys, zipfile
addon, base, inst = map(pathlib.Path, sys.argv[1:4])
have = set()
def note(parts):
    # data/<ns>/tags/<kind>/<path>.json
    if len(parts) > 4 and parts[0] == "data" and parts[2] == "tags":
        have.add((parts[3], parts[1] + ":" + "/".join(parts[4:])[:-5]))
for root in (addon, base):
    for f in (root / "data").rglob("tags/**/*.json"):
        note(f.relative_to(root).parts)
for j in list((inst / "jars").iterdir()):
    if zipfile.is_zipfile(j):
        for n in zipfile.ZipFile(j).namelist():
            if n.endswith(".json"): note(tuple(n.split("/")))
bad = 0
for f in (addon / "data").rglob("tags/**/*.json"):
    parts = f.relative_to(addon).parts
    for v in json.loads(f.read_text())["values"]:
        need, ident = (v.get("required", True), v["id"]) if isinstance(v, dict) else (True, v)
        if need and ident.startswith("#") and not ident.startswith("#minecraft:") and (parts[3], ident[1:]) not in have:
            print("/".join(parts), ident); bad += 1
print("неразрешённых:", bad)
