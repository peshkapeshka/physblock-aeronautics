"""Данные стыковочного разъёма. Запуск: python3 -I tools/gen_docking.py ПАПКА_SIMULATED_PROJECT

Общие средства — у gen_hot_air.py, его данные не переписываются; порядок запуска не важен."""
import ast, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources"
tree = ast.parse((root / "tools/gen_hot_air.py").read_text())
tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in ("loot", "put", "recipe")]
base = {"root": root, "json": json, "pathlib": pathlib}
exec(compile(tree, "gen_hot_air.py", "exec"), base)
put, recipe = base["put"], base["recipe"]
ID, NAME = "physblock_aeronautics", "docking_connector"
PAIRED = f"paired_{NAME}"

def read(path):
    """Данные оригинала, его блоки — под именем аддона."""
    return json.loads((sim / path).read_text().replace(f'"simulated:{NAME}"', f'"{ID}:{NAME}"'))

def long(facing):
    """Куб, вытянутый на блок в сторону `facing`."""
    box = [0, 0, 0, 1, 1, 1]
    axis = {"down": 1, "up": 1, "north": 2, "south": 2, "west": 0, "east": 0}[facing]
    box[axis + 3 if facing in ("up", "south", "east") else axis] += 1 if facing in ("up", "south", "east") else -1
    return [[float(v) for v in box]]

SIDES = ("north", "east", "south", "west", "up", "down")
look = {"type": "enum", "values": list(SIDES), "default": "north"}
flag = {"type": "boolean"}
props = {"hardness": 1.5, "explosion_resistance": 6.0, "sounds": "minecraft:netherite_block", "requires_tool": True, "occludes": False}
title = {"minecraft:item_name": {"translate": f"block.simulated.{NAME}"}}
put(f"data/{ID}/horizon/block/{NAME}.json", {
    "template": "minecraft:stone",
    "properties": props,
    "state_properties": {"facing": look, "powered": flag, "extended": flag},
    "shapes": {"properties": ["facing", "extended"], "values": {
        f"{d},{e}": long(d) if e == "true" else [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] for d in SIDES for e in ("false", "true")}},
    "components": title,
})
put(f"data/{ID}/horizon/block/{PAIRED}.json", {
    "template": "minecraft:stone",
    "properties": props | {"render_shape": "INVISIBLE", "push_reaction": "IMMOVEABLE"},
    "state_properties": {"facing": look},
    "shapes": {"properties": ["facing"], "values": {d: long(d) for d in SIDES}},
    "components": title,
})
put(f"assets/{ID}/items/{NAME}.json", {"model": {"type": "minecraft:model", "model": f"simulated:block/{NAME}/item"}})
put(f"assets/{ID}/blockstates/{NAME}.json", read(f"assets/simulated/blockstates/{NAME}.json"))
put(f"assets/{ID}/blockstates/{PAIRED}.json", read(f"assets/simulated/blockstates/{PAIRED}.json"))
put(f"data/{ID}/loot_table/blocks/{NAME}.json", read(f"data/simulated/loot_table/blocks/{NAME}.json"))
put(f"data/{ID}/loot_table/blocks/{PAIRED}.json", {"type": "minecraft:block", "pools": []})
put(f"data/{ID}/recipe/mechanical_crafting/{NAME}.json", recipe(read(f"data/simulated/recipe/mechanical_crafting/{NAME}.json")))

goal = json.loads((root / f"data/{ID}/advancement/opposite_attract.json").read_text())
goal["parent"] = f"{ID}:opposite_attract"
goal["display"]["icon"]["id"] = f"{ID}:{NAME}"
for key in ("title", "description"):
    goal["display"][key]["translate"] = goal["display"][key]["translate"].replace("opposite_attract", "a_calculated_connection")
put(f"data/{ID}/advancement/a_calculated_connection.json", goal)

path = "data/minecraft/tags/block/mineable/pickaxe.json"
value = json.loads((root / path).read_text())
value["values"] = sorted(set(value["values"]) | {f"{ID}:{NAME}", f"{ID}:{PAIRED}"})
put(path, value)
