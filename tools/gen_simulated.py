"""Данные блоков Simulated. Запуск: python3 -I tools/gen_simulated.py ПАПКА_SIMULATED_PROJECT"""
import importlib.util, json, pathlib, sys

here = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("gen_hot_air", here / "gen_hot_air.py")
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)
ID, put, own, recipe, turned = base.ID, base.put, base.own, base.recipe, base.turned
sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources"
# Достижения перенесённых блоков; корень зовётся иначе: `root` занят Aeronautics.
ADVANCEMENTS = ("root", "applied_kinematics", "no_pressure", "can_we_get_much_higher", "big_beam", "nearsighted", "my_eye", "thataway", "far_from_home", "you_spin_me_right_round", "unpowered_steering", "rewind_time", "opposite_attract", "get_a_grip", "got_a_grip", "steamless_engine", "that_should_do_for_now", "i_declare_thee", "what_goes_down", "must_come_up", "convoluted_circumvolutions", "the_definition_of_up", "speed_is_key")
FACES = ("down", "up", "north", "south", "west", "east")

def block(name, value, item, craft=True):
    """Состояния берут модели из jar; имя и рецепт — оригинала."""
    components = {"minecraft:item_name": {"translate": f"block.simulated.{name}"}}
    put(f"data/{ID}/horizon/block/{name}.json", value | ({"components": components} if item else {}))
    if item:
        put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": item}})
    states = json.loads((sim / f"assets/simulated/blockstates/{name}.json").read_text())
    if "variants" in states:
        states = {"variants": {",".join(p for p in k.split(",") if not p.startswith("waterlogged=")): v for k, v in states["variants"].items()}}
    else:
        # Генератор оригинала пишет одни и те же части по нескольку раз.
        states = {"multipart": [p for i, p in enumerate(states["multipart"]) if p not in states["multipart"][:i]]}
    put(f"assets/{ID}/blockstates/{name}.json", states)
    put(f"data/{ID}/loot_table/blocks/{name}.json", own(json.loads((sim / f"data/simulated/loot_table/blocks/{name}.json").read_text())))
    if craft:
        put(f"data/{ID}/recipe/{name}.json", recipe(own(json.loads((sim / f"data/simulated/recipe/{name}.json").read_text()))))

def across(b):
    """Та же коробка, повёрнутая на четверть вокруг вертикали."""
    x0, y0, z0, x1, y1, z1 = b
    return (z0, y0, x0, z1, y1, x1)

WOOD = {"hardness": 2.0, "explosion_resistance": 2.0, "sounds": "minecraft:oak_planks", "occludes": False}
plate, body = (0, 0, 0, 16, 2, 16), (0, 2, 2, 16, 16, 14)

def along_x(face, first):
    """Идёт ли ось датчика вдоль x лежащей формы (после поворота к `face`)."""
    return first if face in ("up", "down", "east", "west") else not first

block("velocity_sensor", {
    "template": "minecraft:stone", "properties": WOOD,
    "state_properties": {"facing": {"type": "enum", "values": list(FACES)}, "axis_along_first": {"type": "boolean"},
                         "powered": {"type": "enum", "values": ["0", "1", "2"]}},
    "shapes": {"properties": ["axis_along_first", "facing"], "values": {
        f"{str(first).lower()},{f}": [turned(plate, f), turned(body if along_x(f, first) else across(body), f)]
        for first in (False, True) for f in FACES}},
}, "simulated:item/velocity_sensor")

# Высотомер: формы лицом на север, остальные — поворотом вокруг вертикали.
quarter = {"north": 0, "east": 1, "south": 2, "west": 3}
def around(b, n):
    for _ in range(n):
        x0, y0, z0, x1, y1, z1 = b
        b = (16 - z1, y0, x0, 16 - z0, y1, x1)
    return [v / 16 for v in b]

sensor = {
    "floor": [(1, 2, 6, 15, 10, 10), (2, 2, 4, 14, 14, 9), (4, 4, 9, 12, 12, 13), (0, 0, 0, 16, 2, 16)],
    "ceiling": [(1, 6, 6, 15, 14, 10), (2, 2, 4, 14, 14, 9), (4, 4, 9, 12, 12, 13), (0, 14, 0, 16, 16, 16)],
    "wall": [(1, 6, 6, 15, 10, 14), (2, 2, 4, 14, 14, 9), (4, 4, 9, 12, 12, 14), (0, 0, 14, 16, 16, 16)],
}
block("altitude_sensor", {
    "template": "minecraft:stone", "properties": WOOD,
    "state_properties": {"face": {"type": "enum", "values": list(sensor)}, "facing": {"type": "enum", "values": list(quarter)},
                         "dial": {"type": "enum", "values": ["linear", "radial"]}},
    "shapes": {"properties": ["face", "facing"], "values": {
        f"{face},{f}": [around(b, n) for b in boxes] for face, boxes in sensor.items() for f, n in quarter.items()}},
}, "simulated:block/altitude_sensor/item")

block("gimbal_sensor", {
    "template": "minecraft:gold_block", "properties": {"hardness": 3.0, "explosion_resistance": 6.0, "sounds": "minecraft:gold_block", "occludes": False},
    "state_properties": {"axis": {"type": "enum", "values": ["x", "z"]}},
    "shapes": {"default": [[0, 0, 0, 1, 10 / 16, 1]]},
}, "simulated:block/gimbal_sensor/item")

# Мягкий металл Create — золотой блок.
METAL = {"hardness": 3.0, "explosion_resistance": 6.0, "sounds": "minecraft:gold_block", "requires_tool": True, "occludes": False}
SWITCH = {"type": "boolean"}
block("laser_pointer", {
    "template": "minecraft:stone", "properties": METAL,
    "state_properties": {"facing": {"type": "enum", "values": list(FACES)}, "inverted": SWITCH, "powered": SWITCH},
    "shapes": {"properties": ["facing"], "values": {f: [turned(b, f) for b in ((0, 0, 0, 16, 10, 16), (1, 10, 1, 15, 12, 15))] for f in FACES}},
}, "simulated:block/laser_pointer/item")

AIMED = {"facing": {"type": "enum", "values": list(quarter)}, "powered": SWITCH, "target": {"type": "enum", "values": ["floor", "wall", "ceiling"]}}
block("laser_sensor", {"template": "minecraft:stone", "properties": WOOD, "state_properties": AIMED}, "simulated:block/laser_sensor/item")
block("optical_sensor", {"template": "minecraft:stone", "properties": METAL, "state_properties": AIMED}, "simulated:block/optical_sensor/item")
for name in ("laser_point_lens", "laser_point_rainbow"):
    put(f"data/{ID}/tags/item/{name}.json", own(json.loads((sim / f"data/simulated/tags/item/{name}.json").read_text())))

# Диоды: латунная плита с катушкой, ломаются сразу, как повторитель.
DIODE = {"hardness": 0.0, "explosion_resistance": 0.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:stone"}
turn = {"type": "enum", "values": list(quarter)}
block("redstone_accumulator", {
    "template": "minecraft:heavy_core", "properties": DIODE,
    "state_properties": {"facing": turn, **{k: SWITCH for k in ("inverted", "powered", "powering", "side_powered")}},
    "shapes": {"default": [[0, 0, 0, 1, 2 / 16, 1], [4 / 16, 2 / 16, 4 / 16, 12 / 16, 7 / 16, 12 / 16]]},
}, "simulated:block/redstone_accumulator/item")
block("redstone_inductor", {
    "template": "minecraft:heavy_core", "properties": DIODE,
    "state_properties": {"facing": turn, "inverted": SWITCH, "powered": SWITCH},
    "shapes": {"properties": ["facing"], "values": {f: [around(b, n) for b in ((0, 0, 0, 16, 2, 16), (4, 2, 5, 12, 6, 11))] for f, n in quarter.items()}},
}, "simulated:block/redstone_inductor/item")
# Горящая шкала накопителя. Погасшую рисует модель из jar, а эта — тонкая оболочка вокруг неё: пять отдельных
# граней чуть снаружи, чтобы они не спорили с погасшими. Горит правая половина той же текстуры.
GLOW, LOW, HIGH = 0.01, 3, 7
def lit(low, high, face, u, v):
    return {"from": low, "to": high, "faces": {face: {"uv": [12 + u[0], v[0], 12 + u[1], v[1]], "texture": "#light"}}}
near, wide = 4 - GLOW, 12 + GLOW
skirt = ((0, 4), (11, 15))
put(f"assets/{ID}/models/block/accumulator_glow.json", {
    "textures": {"light": "simulated:block/redstone_accumulator/diode", "particle": "#light"},
    "elements": [
        lit([near, HIGH + GLOW, near], [wide, HIGH + GLOW, wide], "up", (0, 4), (4, 12)),
        lit([near, LOW, near], [wide, HIGH + GLOW, near], "north", *skirt),
        lit([near, LOW, wide], [wide, HIGH + GLOW, wide], "south", *skirt),
        lit([near, LOW, near], [near, HIGH + GLOW, wide], "west", *skirt),
        lit([wide, LOW, near], [wide, HIGH + GLOW, wide], "east", *skirt),
    ]})

block("directional_gearshift", {
    "template": "minecraft:stone", "properties": {"hardness": 1.5, "explosion_resistance": 6.0, "sounds": "minecraft:stone", "occludes": False, "requires_tool": True},
    "state_properties": {"facing": {"type": "enum", "values": list(FACES)}, **{k: SWITCH for k in ("axis_along_first", "left_powered", "right_powered")}},
}, "simulated:block/directional_gearshift/item")

block("analog_transmission", {
    "template": "minecraft:stone", "properties": {"hardness": 1.5, "explosion_resistance": 6.0, "sounds": "minecraft:stone", "occludes": False, "requires_tool": True},
    "state_properties": {"axis": {"type": "enum", "values": ["x", "y", "z"]}, "powered": SWITCH},
}, "simulated:block/analog_transmission/item")

# Рычаг тяги: опору, установку и отрыв даёт ванильный рычаг.
def lever_boxes(face, f):
    long = [(4, 0, 3, 12, 3, 13), (4, 0, 6, 12, 5, 10)]
    if face == "wall":
        return [turned(b, f) for b in long]
    # У стоящего вдоль x `THROTTLE_LEVER_SWAP`.
    boxes = [(3, 0, 4, 13, 3, 12), (6, 0, 4, 10, 5, 12)] if f in ("east", "west") else long
    return [turned(b, "up" if face == "floor" else "down") for b in boxes]
block("throttle_lever", {
    "template": "minecraft:lever", "properties": {"occludes": False},
    "state_properties": {"inverted": SWITCH},
    "shapes": {"properties": ["face", "facing"], "values": {f"{face},{f}": lever_boxes(face, f) for face in ("floor", "wall", "ceiling") for f in quarter}},
}, "simulated:block/throttle_lever/item")

block("navigation_table", {
    "template": "minecraft:stone", "properties": WOOD,
    "state_properties": {"facing": {"type": "enum", "values": list(FACES)}},
    "shapes": {"properties": ["facing"], "values": {f: [turned(b, f) for b in ((0, 9, 0, 16, 13, 16), (0, 0, 0, 16, 2, 16), (2, 2, 2, 14, 9, 14))] for f in FACES}},
    "default_state": {"facing": "up"},
}, "simulated:block/navigation_table/item")

NETHERITE = {"hardness": 5.0, "explosion_resistance": 1200.0, "sounds": "minecraft:netherite_block", "requires_tool": True, "occludes": False}
AIM = {"type": "enum", "values": list(FACES)}
block("swivel_bearing", {
    "template": "minecraft:stone", "properties": NETHERITE,
    "state_properties": {"facing": AIM, "assembled": SWITCH, "powered": SWITCH, "lock": {"type": "enum", "values": ["locked", "always_locked", "unlocked", "always_unlocked"]}},
    "shapes": {"properties": ["assembled", "facing"], "values": {f"{str(a).lower()},{f}": [turned((0, 0, 0, 16, 11.9 if a else 16, 16), f)] for a in (False, True) for f in FACES}},
}, "simulated:block/swivel_bearing/item")
block("swivel_bearing_link_block", {
    "template": "minecraft:stone", "properties": NETHERITE, "state_properties": {"facing": AIM},
    "shapes": {"properties": ["facing"], "values": {f: [turned((0, 12.1, 0, 16, 16, 16), f)] for f in FACES}},
}, "simulated:block/swivel_bearing/item", craft=False)

block("steering_wheel", {
    "template": "minecraft:stone", "properties": WOOD,
    "state_properties": {"facing": {"type": "enum", "values": list(quarter)}, "on_floor": SWITCH},
    "shapes": {"properties": ["facing"], "values": {f: [turned((2, 2, 0, 14, 12, 16), f)] for f in quarter}},
    "default_state": {"on_floor": "true"},
}, "simulated:block/steering_wheel/item")
# Колесо — модель оригинала из jar, меняется только текстура досок.
for wood in "oak spruce birch jungle acacia dark_oak mangrove cherry pale_oak bamboo crimson warped".split():
    put(f"assets/{ID}/models/block/steering_wheel/{wood}.json", {
        "ambientocclusion": False, "loader": "neoforge:obj", "flip_v": True, "model": "simulated:models/block/steering_wheel/wheel.obj",
        "textures": {"steering_wheel": "simulated:block/steering_wheel", "planks": f"minecraft:block/{wood}_planks", "particle": "create:block/andesite_casing"}})

block("torsion_spring", {
    "template": "minecraft:stone", "properties": {"occludes": False}, "state_properties": {"facing": AIM, "powered": SWITCH},
    "shapes": {"properties": ["facing"], "values": {f: [turned((0, 0, 0, 16, 6, 16), f), turned((2, 0, 2, 14, 16, 14), f)] for f in FACES}},
}, "simulated:item/torsion_spring")
for name in ("directional_linked_receiver", "modulating_linked_receiver"):
    block(name, {
        "template": "minecraft:stone", "properties": {"occludes": False}, "state_properties": {"facing": AIM, "powered": SWITCH},
        "shapes": {"properties": ["facing"], "values": {f: [turned((1, 0, 1, 15, 3, 15), f)] for f in FACES}},
    }, f"simulated:item/{name}")

block("redstone_magnet", {
    "template": "minecraft:stone", "properties": {"occludes": False, "sounds": "minecraft:netherite_block"}, "state_properties": {"facing": AIM, "powered": SWITCH},
}, "simulated:item/redstone_magnet")
HANDLES = [f"{n}_handle" for n in ("iron", "copper", *base.COLORS)]
for name in HANDLES:
    block(name, {
        "template": "minecraft:stone", "properties": {"occludes": False, "sounds": "minecraft:copper_block"},
        "state_properties": {"facing": AIM, "axis_along_first": SWITCH},
        "shapes": {"properties": ["axis_along_first", "facing"], "values": {
            f"{str(a).lower()},{f}": [turned((0, 0, 4, 16, 6, 12) if a else (4, 0, 0, 12, 6, 16), f)] for a in (False, True) for f in FACES}},
    }, f"simulated:item/{name}")
put(f"data/{ID}/recipe/handle_undye.json", recipe(own(json.loads((sim / "data/simulated/recipe/handle_undye.json").read_text()))))
put(f"data/{ID}/tags/block/handles.json", {"values": [f"{ID}:{n}" for n in HANDLES]})
put(f"data/{ID}/tags/item/handle_variants.json", {"values": [f"{ID}:{n}" for n in HANDLES if n != "iron_handle"]})

ENGINES = [f"{c}_portable_engine" for c in base.COLORS]
QUARTERS = ("north", "south", "west", "east")
quarters = {"north": 0, "east": 1, "south": 2, "west": 3}
for name in ENGINES:
    block(name, {
        "template": "minecraft:stone", "properties": {"occludes": False, "sounds": "minecraft:netherite_block"},
        "state_properties": {"facing": {"type": "enum", "values": list(QUARTERS)}, "lit": SWITCH, "reversed": SWITCH},
        "state_light": {"properties": ["lit"], "values": {"false": 0, "true": 6}},
        "shapes": {"properties": ["facing"], "values": {f: [around((0, 0, 0, 16, 4, 16), n), around((3, 2, 1, 13, 14, 15), n)] for f, n in quarters.items()}},
    }, f"simulated:item/{name}", craft=name == "red_portable_engine")
put(f"data/{ID}/tags/item/portable_engines.json", {"values": [f"{ID}:{n}" for n in ENGINES]})
# В оригинале это особый рецепт: любой двигатель и краска.
for c in base.COLORS:
    put(f"data/{ID}/recipe/crafting/{c}_portable_engine_dyeing.json", {"type": "minecraft:crafting_shapeless", "category": "misc", "group": "portable_engine_dyeing",
        "ingredients": [f"#{ID}:portable_engines", f"#c:dyes/{c}"], "result": {"id": f"{ID}:{c}_portable_engine", "count": 1}})
for name in ("engine_assembly", "incomplete_engine_assembly"):
    put(f"data/{ID}/horizon/item/{name}.json", {"template": "minecraft:paper", "components": {"minecraft:item_name": {"translate": f"item.simulated.{name}"}}})
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"simulated:item/{name}"}})
put(f"data/{ID}/recipe/sequenced_assembly/engine_assembly.json", recipe(own(json.loads((sim / "data/simulated/recipe/sequenced_assembly/engine_assembly.json").read_text()))))

block("spring", {
    "template": "minecraft:stone", "properties": {"occludes": False, "sounds": "minecraft:netherite_block"},
    "state_properties": {"facing": AIM, "size": {"type": "enum", "values": ["small", "medium", "large"]}},
    "shapes": {"properties": ["facing", "size"], "values": {
        f"{f},{size}": [turned((k, 0, k, 16 - k, 4, 16 - k), f)] for f in FACES for size, k in (("small", 5), ("medium", 4), ("large", 3))}},
}, "simulated:item/spring")

block("merging_glue", {
    "template": "minecraft:slime_block", "properties": {"occludes": False, "sounds": "minecraft:slime_block", "friction": 0.8, "hardness": 0.0},
    "state_properties": {"facing": AIM}, "shapes": {"properties": ["facing"], "values": {f: [turned((0, 0, 0, 16, 1, 16), f)] for f in FACES}},
    "collision_shapes": {"properties": ["facing"], "values": {f: [] for f in FACES}},
    "item": False,
}, None, craft=False)

PLATES = [f"{c}_nameplate" for c in base.COLORS]
for name in PLATES:
    block(name, {
        "template": "minecraft:oak_planks", "properties": WOOD | {"occludes": False},
        "state_properties": {"facing": {"type": "enum", "values": list(QUARTERS)}, "position": {"type": "enum", "values": ["single", "left", "right", "middle"]}},
        "shapes": {"properties": ["facing"], "values": {f: [around((0, 3, 12, 16, 13, 16), n)] for f, n in quarters.items()}},
    }, f"simulated:item/{name}", craft=name == "white_nameplate")
    put(f"data/{ID}/recipe/crafting/{name}_from_other_nameplate.json", recipe(own(json.loads((sim / f"data/simulated/recipe/crafting/{name}_from_other_nameplate.json").read_text()))))
put(f"data/{ID}/tags/item/nameplate_items.json", {"values": [f"{ID}:{n}" for n in PLATES]})

# Симметричные паруса: форма — плита 4/16 поперёк оси.
SAILS = [f"{c}_symmetric_sail" for c in base.COLORS]
flat = (0, 6, 0, 16, 10, 16)
for name in SAILS:
    components = {"minecraft:item_name": {"translate": f"block.simulated.{name}"}}
    put(f"data/{ID}/horizon/block/{name}.json", {
        "template": "minecraft:heavy_core", "properties": WOOD | {"sounds": "minecraft:scaffolding", "requires_tool": False},
        "state_properties": {"axis": {"type": "enum", "values": ["x", "y", "z"]}},
        "shapes": {"properties": ["axis"], "values": {a: [turned(flat, f)] for a, f in (("x", "east"), ("y", "up"), ("z", "south"))}},
        "components": components})
    # Своя модель предмета есть только у белого.
    model = "item" if name.startswith("white_") else "block"
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"simulated:{model}/{name}"}})
    put(f"assets/{ID}/blockstates/{name}.json", json.loads((sim / f"assets/simulated/blockstates/{name}.json").read_text()))
    put(f"data/{ID}/loot_table/blocks/{name}.json", own(json.loads((sim / f"data/simulated/loot_table/blocks/{name}.json").read_text())))
put(f"data/{ID}/recipe/white_symmetric_sail.json", recipe(own(json.loads((sim / "data/simulated/recipe/white_symmetric_sail.json").read_text()))))
# Обратный рецепт оригинал кладёт под именем паруса Create и тем подменяет рецепт рамы; здесь — отдельно.
back = json.loads((sim / "data/create/recipe/white_sail.json").read_text())
put(f"data/{ID}/recipe/sail_from_symmetric.json", recipe(own(back)))
put(f"data/{ID}/tags/block/symmetric_sails.json", {"values": [f"{ID}:{n}" for n in SAILS]})

for tool in ("axe", "pickaxe"):
    path = f"data/minecraft/tags/block/mineable/{tool}.json"
    value = json.loads((base.root / path).read_text())
    value["values"] = sorted(set(value["values"]) | {f"{ID}:velocity_sensor", f"{ID}:altitude_sensor", f"{ID}:gimbal_sensor", f"{ID}:laser_pointer", f"{ID}:laser_sensor", f"{ID}:optical_sensor", f"{ID}:directional_gearshift", f"{ID}:analog_transmission", f"{ID}:throttle_lever", f"{ID}:navigation_table", f"{ID}:steering_wheel", f"{ID}:torsion_spring", f"{ID}:directional_linked_receiver", f"{ID}:modulating_linked_receiver"} | ({f"{ID}:swivel_bearing", f"{ID}:swivel_bearing_link_block", f"{ID}:redstone_magnet", f"{ID}:spring"} | {f"{ID}:{n}" for n in HANDLES + ENGINES} if tool == "pickaxe" else set()) | ({f"{ID}:{n}" for n in SAILS + PLATES} if tool == "axe" else set()))
    put(path, value)

for name in ADVANCEMENTS:
    a = json.loads((sim / f"data/simulated/advancement/{name}.json").read_text())
    texts = {k: a["display"][k] for k in ("title", "description")}
    background = a["display"].get("background")
    a = json.loads(json.dumps(own(a)).replace(f'"{ID}:root"', f'"{ID}:simulated_root"'))
    a["display"] |= texts
    if background:
        a["display"]["background"] = background.replace("textures/", "").removesuffix(".png")
    for c in a["criteria"].values():
        # Условие «поставлен блок» в 26.x зовётся иначе; со старым игра пропускает всё достижение.
        place = c.get("conditions", {}).get("location") if isinstance(c.get("conditions"), dict) else None
        if isinstance(place, list) and place[0].get("condition") == "minecraft:block_state_property" and "properties" not in place[0]:
            c["conditions"]["location"] = {"type": "minecraft:match_block", "blocks": place[0]["block"]}
        if c["trigger"].endswith("_builtin"):
            c.clear(); c["trigger"] = "minecraft:impossible"
    put(f"data/{ID}/advancement/{'simulated_root' if name == 'root' else name}.json", a)
