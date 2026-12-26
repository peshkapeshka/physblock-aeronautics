"""Данные шнека. Запуск: python3 -I tools/gen_auger.py ПАПКА_SIMULATED_PROJECT

Берёт общие средства у gen_hot_air.py, но его данные не переписывает; порядок запуска не важен."""
import ast, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources"
# Из общего генератора — только функции: сам он при запуске пишет данные Aeronautics.
tree = ast.parse((root / "tools/gen_hot_air.py").read_text())
tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in ("loot", "put", "recipe")]
base = {"root": root, "json": json, "pathlib": pathlib, "ID": "physblock_aeronautics"}
exec(compile(tree, "gen_hot_air.py", "exec"), base)
ID, put, recipe = base["ID"], base["put"], base["recipe"]
NAMES = ("auger_shaft", "auger_cog")

def read(path):
    """Данные оригинала, его блоки — под именем аддона."""
    text = (sim / path).read_text()
    for n in NAMES:
        text = text.replace(f'"simulated:{n}"', f'"{ID}:{n}"')
    return json.loads(text)

def box(axis, x0, y0, z0, x1, y1, z1):
    """Коробка, заданная вдоль Y, — вдоль оси."""
    lo, hi = [v / 16 for v in (x0, y0, z0)], [v / 16 for v in (x1, y1, z1)]
    turn = {"x": lambda v: [v[1], v[0], v[2]], "y": lambda v: v, "z": lambda v: [v[0], v[2], v[1]]}[axis]
    return turn(lo) + turn(hi)

FULL = [[0, 0, 0, 1, 1, 1]]
shapes = {}
for axis in "xyz":
    pole = box(axis, 1, 0, 1, 15, 16, 15)
    for section in ("front", "middle", "end", "single"):
        plate = {"front": [box(axis, 0, 0, 0, 16, 2, 16)], "end": [box(axis, 0, 14, 0, 16, 16, 16)]}.get(section, [])
        shapes[f"{axis},{section},true"] = FULL
        shapes[f"{axis},{section},false"] = FULL if section == "single" else [pole] + plate

flag = {"type": "boolean"}
for name in NAMES:
    put(f"data/{ID}/horizon/block/{name}.json", {
        "template": "minecraft:gold_block",
        "properties": {"hardness": 3.0, "explosion_resistance": 6.0, "sounds": "minecraft:netherite_block", "requires_tool": True, "occludes": False},
        "state_properties": {
            "axis": {"type": "enum", "values": ["x", "y", "z"], "default": "y"},
            "section": {"type": "enum", "values": ["front", "middle", "end", "single"], "default": "single"},
            "encased": flag, "north": flag, "east": flag, "south": flag, "west": flag, "up": flag, "down": flag,
        },
        "shapes": {"properties": ["axis", "section", "encased"], "values": shapes},
        "components": {"minecraft:item_name": {"translate": f"block.simulated.{name}"}},
    })
    model = json.loads((sim / f"assets/simulated/models/item/{name}.json").read_text())["parent"]
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": model}})
    put(f"assets/{ID}/blockstates/{name}.json", read(f"assets/simulated/blockstates/{name}.json"))
    put(f"data/{ID}/loot_table/blocks/{name}.json", read(f"data/simulated/loot_table/blocks/{name}.json"))
for name in ("auger_shaft", "auger_shaft_from_auger_cogwheel", "auger_cog_from_auger_shaft"):
    put(f"data/{ID}/recipe/{name}.json", recipe(read(f"data/simulated/recipe/{name}.json")))

path = "data/minecraft/tags/block/mineable/pickaxe.json"
value = json.loads((root / path).read_text())
value["values"] = sorted(set(value["values"]) | {f"{ID}:{n}" for n in NAMES})
put(path, value)
