"""Данные пусковой установки вантуза. Запуск: python3 -I tools/gen_plunger.py ПАПКА_SIMULATED_PROJECT

Общие средства — у gen_hot_air.py, его данные не переписываются; порядок запуска не важен."""
import ast, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources"
tree = ast.parse((root / "tools/gen_hot_air.py").read_text())
tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in ("loot", "put", "recipe")]
base = {"root": root, "json": json, "pathlib": pathlib}
exec(compile(tree, "gen_hot_air.py", "exec"), base)
put, recipe = base["put"], base["recipe"]
ID, NAME = "physblock_aeronautics", "plunger_launcher"

def read(path):
    """Данные оригинала, его предмет — под именем аддона."""
    return json.loads((sim / path).read_text().replace(f'"simulated:{NAME}"', f'"{ID}:{NAME}"'))

put(f"data/{ID}/horizon/item/{NAME}.json", {
    "template": "minecraft:paper", "max_stack_size": 1,
    "components": {
        "minecraft:item_name": {"translate": f"item.simulated.{NAME}"},
        "minecraft:max_damage": 200,
        "minecraft:damage": 0,
        "minecraft:enchantable": {"value": 1},
    },
})
put(f"assets/{ID}/items/{NAME}.json", {"model": {
    "type": "minecraft:special",
    "base": f"simulated:item/{NAME}/item",
    "model": {"type": f"{ID}:{NAME}"},
}})
put(f"data/{ID}/recipe/mechanical_crafting/{NAME}.json", recipe(read(f"data/simulated/recipe/mechanical_crafting/{NAME}.json")))
for path in ("data/minecraft/tags/item/enchantable/durability.json", "data/c/tags/item/enchantables.json"):
    put(path, {"values": [f"{ID}:{NAME}"]})

# «Learning the Ropes» выдаёт код (src/goals.rs), «Stuck Together» — сама игра, по предмету.
for goal in ("learning_the_ropes", "stuck_together"):
    value = read(f"data/simulated/advancement/{goal}.json")
    value["parent"] = value["parent"].replace("simulated:", f"{ID}:")
    if "builtin" in value["criteria"]["0"]["trigger"]:
        value["criteria"]["0"] = {"trigger": "minecraft:impossible"}
    put(f"data/{ID}/advancement/{goal}.json", value)
