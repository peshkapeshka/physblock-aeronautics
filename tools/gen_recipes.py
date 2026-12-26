#!/usr/bin/env python3
"""Перекраска оболочек, открытие рецептов в книге и ванильные теги: то, чего не пишут остальные генераторы.

python3 -I tools/gen_recipes.py ПАПКА   (ПАПКА — исходники Simulated-Project)

Запускать последним: открываются только рецепты, которые уже лежат в data/.
"""
import json
import sys
from pathlib import Path

ID = "physblock_aeronautics"
# Эти предметы physblock держит под их исходными id.
HOST = {"simulated:physics_assembler", "simulated:rope_coupling", "simulated:rope_connector", "simulated:rope_winch"}
root = Path(__file__).resolve().parent.parent / "data" / ID
up = Path(sys.argv[1])


def ours(id_: str) -> str:
    tag, name = id_.startswith("#"), id_.lstrip("#")
    if name not in HOST and name.split(":")[0] in ("simulated", "aeronautics", "offroad"):
        name = f"{ID}:{name.split(':')[1]}"
    return "#" * tag + name


def write(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n")


dyed = 0
for src in sorted(up.glob("aeronautics/common/src/generated/resources/data/simulated/recipe/crafting/*_envelope_from_other_envelope.json")):
    r = json.loads(src.read_text())
    r["group"] = ours(r["group"])
    r["ingredients"] = [ours("#" + i["tag"]) if "tag" in i else ours(i["item"]) for i in r["ingredients"]]
    r["result"]["id"] = ours(r["result"]["id"])
    write(root / "recipe/crafting" / src.name, r)
    dyed += 1

opened = 0
for src in sorted(up.glob("*/common/src/generated/resources/data/*/advancement/recipes/**/*.json")):
    goal = json.loads(src.read_text())
    (recipe,) = goal["rewards"]["recipes"]
    path = recipe.split(":")[1]
    if recipe.split(":")[0] == "create" or not (root / f"recipe/{path}.json").exists():
        continue
    for c in goal["criteria"].values():
        if c["trigger"] == "minecraft:recipe_unlocked":
            # В 26.x поле называется recipes.
            c["conditions"] = {"recipes": f"{ID}:{path}"}
        else:
            assert c["trigger"] == "minecraft:inventory_changed", src
            for i in c["conditions"]["items"]:
                i["items"] = ours(i["items"])
    goal["rewards"]["recipes"] = [f"{ID}:{path}"]
    write(root / "advancement/recipes" / src.parts[src.parts.index("recipes") + 1] / f"{path}.json", goal)
    opened += 1
# Только новые файлы: mineable и прочие общие теги пишут генераторы блоков.
tags = up / "aeronautics/common/src/generated/resources/data"
for rel in ("minecraft/tags/block/dampens_vibrations", "minecraft/tags/item/head_armor",
            "minecraft/tags/item/freeze_immune_wearables", "c/tags/item/armors", "c/tags/item/music_discs"):
    write(root.parent / f"{rel}.json", {"values": [ours(v) for v in json.loads((tags / f"{rel}.json").read_text())["values"]]})
print(f"перекраска оболочек: {dyed}, открытие рецептов: {opened}")
