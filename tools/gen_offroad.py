"""Данные блоков Offroad. Запуск: python3 -I tools/gen_offroad.py ПАПКА_SIMULATED_PROJECT

Берёт общие средства у gen_hot_air.py, но его данные не переписывает; порядок запуска не важен."""
import ast, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
off = pathlib.Path(sys.argv[1]) / "offroad/common/src/generated/resources"
# Из общего генератора — только функции: сам он при запуске пишет данные Aeronautics.
tree = ast.parse((root / "tools/gen_hot_air.py").read_text())
tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in ("loot", "put", "recipe")]
base = {"root": root, "json": json, "pathlib": pathlib, "ID": "physblock_aeronautics"}
exec(compile(tree, "gen_hot_air.py", "exec"), base)
ID, put, recipe = base["ID"], base["put"], base["recipe"]
NAMES = ("borehead_bearing", "rockcutting_wheel")

def read(path):
    """Данные оригинала, его блоки — под именем аддона."""
    text = (off / path).read_text()
    for n in NAMES:
        text = text.replace(f'"offroad:{n}"', f'"{ID}:{n}"')
    return json.loads(text)

for name in NAMES:
    put(f"data/{ID}/horizon/block/{name}.json", {
        "template": "minecraft:gold_block",
        "properties": {"hardness": 3.0, "explosion_resistance": 6.0, "sounds": "minecraft:netherite_block", "requires_tool": True, "occludes": False},
        "state_properties": {"facing": {"type": "enum", "values": ["down", "up", "north", "south", "west", "east"]}, "axis_along_first": {"type": "boolean"}},
        "shapes": {"default": [[0, 0, 0, 1, 1, 1]]},
        "components": {"minecraft:item_name": {"translate": f"block.offroad.{name}"}},
    })
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"offroad:block/{name}/item"}})
    put(f"assets/{ID}/blockstates/{name}.json", read(f"assets/offroad/blockstates/{name}.json"))
    put(f"data/{ID}/loot_table/blocks/{name}.json", read(f"data/offroad/loot_table/blocks/{name}.json"))
    put(f"data/{ID}/recipe/{name}.json", recipe(read(f"data/offroad/recipe/{name}.json")))

# Руды голова узнаёт по `c:ores` сама: ссылка на неизвестный тег рвёт загрузку всех ресурсов.
for tag in ("borehead_effective", "borehead_super_effective"):
    values = read(f"data/offroad/tags/block/{tag}.json")["values"]
    put(f"data/{ID}/tags/block/{tag}.json", {"values": [v for v in values if v != "#c:ores"]})

path = "data/minecraft/tags/block/mineable/pickaxe.json"
value = json.loads((root / path).read_text())
value["values"] = sorted(set(value["values"]) | {f"{ID}:{n}" for n in NAMES})
put(path, value)
