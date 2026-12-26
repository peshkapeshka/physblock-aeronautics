"""Данные пишущей машинки связи. Запуск: python3 -I tools/gen_typewriter.py ПАПКА_SIMULATED_PROJECT

Общие средства — у gen_hot_air.py, его данные не переписываются; порядок запуска не важен."""
import ast, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources"
tree = ast.parse((root / "tools/gen_hot_air.py").read_text())
tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in ("loot", "put", "recipe")]
base = {"root": root, "json": json, "pathlib": pathlib}
exec(compile(tree, "gen_hot_air.py", "exec"), base)
put, recipe = base["put"], base["recipe"]
ID, NAME = "physblock_aeronautics", "linked_typewriter"
GOAL = "i_paid_for_the_whole_typewriter"

def read(path):
    """Данные оригинала, его блок — под именем аддона."""
    return json.loads((sim / path).read_text().replace(f'"simulated:{NAME}"', f'"{ID}:{NAME}"'))

def turned(box, times):
    """Коробка в 1/16 блока, повёрнутая на 90° по часовой стрелке `times` раз."""
    x0, y0, z0, x1, y1, z1 = box
    for _ in range(times):
        x0, z0, x1, z1 = 16 - z1, x0, 16 - z0, x1
    return [v / 16 for v in (x0, y0, z0, x1, y1, z1)]

SIDES = ("north", "east", "south", "west")
put(f"data/{ID}/horizon/block/{NAME}.json", {
    "template": "minecraft:stone",
    # `SharedProperties.softMetal` — золотой блок.
    "properties": {"hardness": 3.0, "explosion_resistance": 6.0, "sounds": "minecraft:gold_block", "requires_tool": True, "occludes": False},
    "state_properties": {"facing": {"type": "enum", "values": list(SIDES)}, "powered": {"type": "boolean"}},
    "shapes": {"properties": ["facing"], "values": {
        d: [turned([0, 0, 0, 16, 3, 7], k), turned([0, 0, 7, 16, 7, 16], k)] for k, d in enumerate(SIDES)}},
    "components": {"minecraft:item_name": {"translate": f"block.simulated.{NAME}"}},
})
put(f"assets/{ID}/items/{NAME}.json", {"model": {"type": "minecraft:model", "model": f"simulated:block/{NAME}/item"}})
put(f"assets/{ID}/blockstates/{NAME}.json", read(f"assets/simulated/blockstates/{NAME}.json"))

# Клавиши и имя переживают поломку: у оригинала их кладёт в добычу сама машинка.
drop = {"type": "minecraft:item", "name": f"{ID}:{NAME}", "modifier": {
    "type": "minecraft:copy_components", "source": "block_entity",
    "include": ["minecraft:block_entity_data", "minecraft:custom_name", "minecraft:custom_data"]}}
put(f"data/{ID}/loot_table/blocks/{NAME}.json", {
    "type": "minecraft:block",
    "pools": [{"entries": [drop], "rolls": 1.0, "condition": {"type": "minecraft:survives_explosion"}}],
    "random_sequence": f"simulated:blocks/{NAME}",
})
put(f"data/{ID}/recipe/mechanical_crafting/{NAME}.json", recipe(read(f"data/simulated/recipe/mechanical_crafting/{NAME}.json")))

goal = json.loads((root / f"data/{ID}/advancement/opposite_attract.json").read_text())
goal["parent"] = f"{ID}:get_a_grip"
goal["display"].pop("announce_to_chat", None)
goal["display"] |= {"frame": "goal", "hidden": True}
goal["display"]["icon"]["id"] = f"{ID}:{NAME}"
for key in ("title", "description"):
    goal["display"][key]["translate"] = goal["display"][key]["translate"].replace("opposite_attract", GOAL)
put(f"data/{ID}/advancement/{GOAL}.json", goal)

for tool in ("axe", "pickaxe"):
    path = f"data/minecraft/tags/block/mineable/{tool}.json"
    value = json.loads((root / path).read_text())
    value["values"] = sorted(set(value["values"]) | {f"{ID}:{NAME}"})
    put(path, value)
