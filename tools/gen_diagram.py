"""Данные схемы конструкции. Запуск: python3 -I tools/gen_diagram.py ПАПКА_SIMULATED_PROJECT

Общие средства — у gen_hot_air.py, его данные не переписываются; порядок запуска не важен."""
import ast, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources"
tree = ast.parse((root / "tools/gen_hot_air.py").read_text())
tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in ("loot", "put")]
base = {"root": root, "json": json, "pathlib": pathlib}
exec(compile(tree, "gen_hot_air.py", "exec"), base)
put = base["put"]
ID, NAME = "physblock_aeronautics", "contraption_diagram"

def read(path):
    """Данные оригинала, сама схема — под именем аддона."""
    return json.loads((sim / path).read_text().replace(f'"simulated:{NAME}"', f'"{ID}:{NAME}"'))

SIDES = ("down", "up", "north", "south", "west", "east")
TURNS = ("north", "south", "west", "east")
LOOK = {1: "small", 2: "medium", 3: "large"}
# Клетка схемы n × n: ряд `r` вправо, ряд `u` вверх, номер `r + u·n`.
PARTS = {("s1" if n == 1 else f"s{n}_{r + u * n}"): (n, r, u) for n in LOOK for u in range(n) for r in range(n)}

def plate(facing):
    thin = 1 / 16
    box = {"up": [0, 0, 0, 1, thin, 1], "down": [0, 1 - thin, 0, 1, 1, 1], "south": [0, 0, 0, 1, 1, thin],
           "north": [0, 0, 1 - thin, 1, 1, 1], "east": [0, 0, 0, thin, 1, 1], "west": [1 - thin, 0, 0, 1, 1, 1]}[facing]
    return [[float(v) for v in box]]

put(f"data/{ID}/horizon/block/{NAME}.json", {
    "template": "minecraft:white_wool",
    "properties": {"hardness": 0.0, "explosion_resistance": 0.0, "sounds": "minecraft:oak_planks", "occludes": False, "push_reaction": "DESTROY"},
    "state_properties": {
        "facing": {"type": "enum", "values": list(SIDES), "default": "north"},
        "turn": {"type": "enum", "values": list(TURNS), "default": "north"},
        "part": {"type": "enum", "values": list(PARTS), "default": "s1"},
    },
    "shapes": {"properties": ["facing"], "values": {d: plate(d) for d in SIDES}},
    "collision_shapes": {"properties": ["facing"], "values": {d: [] for d in SIDES}},
    "components": {"minecraft:item_name": {"translate": f"item.simulated.{NAME}"}},
})

def model(n, r, u):
    """Плита на полу: верх рисунка к югу, право к западу. Лист — левая половина текстуры, доски — правая."""
    left, right, top, low = 8 * r / n, 8 * (r + 1) / n, 16 * (n - 1 - u) / n, 16 * (n - u) / n
    x = n - 1 - r
    back = {"uv": [16 - left, top, 16 - left - 8 / n, low]} if n == 3 else {
        "uv": [16 - 8 * (u + 1) / n, 16 * (n - 1 - x) / n, 16 - 8 * u / n, 16 * (n - x) / n], "rotation": 90}
    faces = {"up": {"uv": [left, top, right, low], "rotation": 180}, "down": back | {"cullface": "down"}}
    if u == n - 1:
        faces["south"] = {"uv": [left, 0, right, 1 / n], "rotation": 180}
    if u == 0:
        faces["north"] = {"uv": [left, 16 - 1 / n, right, 16]}
    if r == n - 1:
        faces["west"] = {"uv": [8 - 0.5 / n, top, 8, low], "rotation": 90}
    if r == 0:
        faces["east"] = {"uv": [0, top, 0.5 / n, low], "rotation": 270}
    for f in faces.values():
        f["uv"] = [round(v, 4) for v in f["uv"]]
        f["texture"] = "#0"
    texture = f"simulated:entity/diagram_{LOOK[n]}"
    return {"textures": {"0": texture, "particle": texture}, "elements": [{"from": [0, 0, 0], "to": [16, 1, 16], "faces": faces}]}

for part, at in PARTS.items():
    put(f"assets/{ID}/models/block/{NAME}/{part}.json", model(*at))

def turned(part, x, y):
    return {"model": f"{ID}:block/{NAME}/{part}"} | ({"x": x} if x else {}) | ({"y": y} if y else {})

variants = {}
for part in PARTS:
    for i, side in enumerate(("south", "west", "north", "east")):
        variants[f"facing=up,part={part},turn={side}"] = turned(part, 0, 90 * i)
        variants[f"facing=down,part={part},turn={side}"] = turned(part, 180, 90 * i)
    for i, side in enumerate(("north", "east", "south", "west")):
        variants[f"facing={side},part={part}"] = turned(part, 90, 90 * i)
put(f"assets/{ID}/blockstates/{NAME}.json", {"variants": variants})
put(f"assets/{ID}/items/{NAME}.json", {"model": {"type": "minecraft:model", "model": f"simulated:item/{NAME}"}})

# Большая схема бросает один предмет из кода: блоков у неё несколько.
put(f"data/{ID}/loot_table/blocks/{NAME}.json", {"type": "minecraft:block", "pools": [{
    "rolls": 1,
    "entries": [{"type": "minecraft:item", "name": f"{ID}:{NAME}"}],
    "condition": {"type": "minecraft:match_block", "blocks": f"{ID}:{NAME}", "state": {"part": "s1"}},
}]})

recipe = read(f"data/simulated/recipe/{NAME}.json")
recipe["ingredients"] = [v["item"] for v in recipe["ingredients"]]
put(f"data/{ID}/recipe/{NAME}.json", recipe)

# Предшественника (медовый клей) держит physblock, поэтому ветка растёт от общего предка.
goal = read("data/simulated/advancement/measure_once_build_twice.json")
goal["parent"] = f"{ID}:applied_kinematics"
goal["criteria"]["0"] = {"trigger": "minecraft:impossible"}
put(f"data/{ID}/advancement/measure_once_build_twice.json", goal)

NAMES = {
    "en_us": ("Gravity", "Lift", "Drag", "Levitation", "Propulsion", "Balloon lift", "Magnetic force"),
    "ru_ru": ("Тяжесть", "Подъёмная сила", "Сопротивление", "Левитация", "Тяга", "Подъём шара", "Магнетизм"),
}
KEYS = ("gravity", "lift", "drag", "levitation", "propulsion", "balloon_lift", "magnetic_force")
for lang, names in NAMES.items():
    path = root / f"assets/{ID}/lang/{lang}.json"
    value = json.loads(path.read_text()) if path.exists() else {}
    value |= {f"force_group.{ID}.{k}": v for k, v in zip(KEYS, names)}
    put(f"assets/{ID}/lang/{lang}.json", dict(sorted(value.items())))
