"""Данные оболочек, горелки и парового клапана. Запуск: python3 -I tools/gen_hot_air.py ПАПКА_SIMULATED_PROJECT"""
import json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
gen = pathlib.Path(sys.argv[1]) / "aeronautics/common/src/generated/resources/data/aeronautics"
COLORS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()

def loot(value):
    """Таблица добычи 1.21 → 26.x: `conditions` стало одним `condition`, имя вида — `type`."""
    if isinstance(value, list):
        return [loot(v) for v in value]
    if not isinstance(value, dict):
        return value
    out = {k: loot(v) for k, v in value.items() if k not in ("conditions", "bonus_rolls")}
    terms = [{"type": c["condition"]} | {k: v for k, v in c.items() if k != "condition"} for c in value.get("conditions", ())]
    if terms:
        out["condition"] = terms[0] if len(terms) == 1 else {"type": "minecraft:all_of", "terms": terms}
    return out

def put(path, value):
    if "/loot_table/" in path:
        value = loot(value)
    p = root / path
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n")

ID = "physblock_aeronautics"
# Блоки самого physblock остаются под исходными именами.
KEEP = {"andesite_propeller", "wooden_propeller", "physics_assembler", "rope_connector", "rope_winch", "rope_coupling", "honey_glue"}

def own(value):
    """Имена блоков, предметов и тегов оригинала — под именем аддона (`aeronautics` держит physblock)."""
    if isinstance(value, dict):
        return {k: own(v) for k, v in value.items()}
    if isinstance(value, list):
        return [own(v) for v in value]
    if isinstance(value, str):
        for space in ("aeronautics:", "simulated:"):
            head, sep, tail = value.partition(space)
            if sep and head in ("", "#") and tail not in KEEP:
                return f"{head}{ID}:{tail}"
    return value

def recipe(value):
    """С 1.21.2 ингредиент — строка `id` или `#тег`, у станков Create тоже. Жидкости (`amount`) остаются как есть."""
    if isinstance(value, list):
        return [recipe(v) for v in value]
    if isinstance(value, dict):
        if set(value) == {"item"}:
            return value["item"]
        if set(value) == {"tag"}:
            return "#" + value["tag"]
        return {k: recipe(v) for k, v in value.items()}
    return value

def box(*v):
    return [x / 16 for x in v]

def block(name, value, states):
    """`states` — состояния и модели из jar: {"axis=x": (модель, {поворот})}."""
    components = {"minecraft:item_name": {"translate": f"block.aeronautics.{name}"}} | value.get("components", {})
    put(f"data/{ID}/horizon/block/{name}.json", value | {"components": components})
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"aeronautics:item/{name}"}})
    put(f"assets/{ID}/blockstates/{name}.json",
        {"variants": {k: {"model": f"aeronautics:block/{m}"} | turn for k, (m, turn) in states.items()}})
    loot = gen / f"loot_table/blocks/{name}.json"
    put(f"data/{ID}/loot_table/blocks/{name}.json", own(json.loads(loot.read_text())))

for c in COLORS:
    # SharedProperties.wooden: оголённое дерево — прочность 2.
    base = {"hardness": 2.0, "explosion_resistance": 2.0, "sounds": "minecraft:white_wool"}
    block(f"{c}_envelope", {"template": f"minecraft:{c}_wool", "properties": base}, {"": (f"{c}_envelope", {})})
    shaft = f"{c}_envelope_encased_shaft"
    block(f"{c}_envelope_encased_shaft", {"template": "minecraft:oak_log", "properties": base | {"occludes": False}},
          {"axis=x": (shaft, {"x": 90, "y": 90}), "axis=y": (shaft, {}), "axis=z": (shaft, {"x": 90, "y": 180})})

block("adjustable_burner", {
    "template": "minecraft:heavy_core",
    "properties": {"hardness": 1.5, "explosion_resistance": 6.0, "requires_tool": True, "sounds": "minecraft:netherite_block", "occludes": False},
    "state_properties": {"powered": {"type": "boolean"}, "variant": {"type": "enum", "values": ["fire", "soulful"]}},
    "shapes": {"default": [box(0, 0, 0, 16, 8, 16), box(3, 8, 3, 13, 16, 13)]},
    "components": {"minecraft:rarity": "common"},
}, {f"variant={v}": (f"adjustable_burner/block_{v}", {}) for v in ("fire", "soulful")})
block("steam_vent", {
    "template": "minecraft:heavy_core",
    "properties": {"hardness": 1.5, "explosion_resistance": 6.0, "requires_tool": True, "sounds": "minecraft:netherite_block", "occludes": False},
    "state_properties": {"powered": {"type": "boolean"}, "variant": {"type": "enum", "values": ["gold", "iron"]},
                         "facing": {"type": "enum", "values": ["north", "south", "west", "east"]}},
    "shapes": {"default": [box(1, 0, 1, 15, 3, 15), box(3, 2, 3, 13, 16, 13)]},
    "components": {"minecraft:rarity": "common"},
}, {f"facing={f},variant={v}": (f"steam_vent/block_{v}", {"y": y} if y else {})
     for v in ("gold", "iron") for f, y in (("north", 0), ("east", 90), ("south", 180), ("west", 270))})

block("smart_propeller", {
    "template": "minecraft:copper_block",
    "properties": {"hardness": 3.0, "explosion_resistance": 6.0, "occludes": False},
    "state_properties": {"axis": {"type": "enum", "values": ["x", "z"]}, "ceiling": {"type": "boolean"}, "reversed": {"type": "boolean"}},
    "shapes": {"properties": ["ceiling"], "values": {
        "false": [box(0, 0, 0, 16, 4, 16), box(2, 4, 2, 14, 10, 14)],
        "true": [box(0, 12, 0, 16, 16, 16), box(2, 6, 2, 14, 12, 14)]}},
}, {f"axis={a},ceiling={c}": ("smart_propeller/block", ({"x": 180} if c == "true" else {}) | ({"y": 90} if a == "x" else {}))
    for a in "xz" for c in ("false", "true")})

FACINGS = {"up": {}, "down": {"x": 180}, "north": {"x": 90}, "east": {"x": 90, "y": 90}, "south": {"x": 90, "y": 180}, "west": {"x": 90, "y": 270}}
for name in ("propeller_bearing", "gyroscopic_propeller_bearing"):
    block(name, {
        "template": "minecraft:stone",
        "properties": {"hardness": 1.5, "explosion_resistance": 6.0, "occludes": False, "sounds": "minecraft:copper_block"},
        "state_properties": {"facing": {"type": "enum", "values": list(FACINGS)}, "thrust": {"type": "enum", "values": ["pull", "push"]}},
        "shapes": {"default": [box(0, 0, 0, 16, 16, 16)]},
    }, {f"facing={f}": (f"{name}/block", turn) for f, turn in FACINGS.items()})

# Пушка: формы для `facing=up`, повёрнутые к каждой стороне.
def turned(b, f):
    x0, y0, z0, x1, y1, z1 = b
    return box(*{"up": (x0, y0, z0, x1, y1, z1), "down": (x0, 16 - y1, z0, x1, 16 - y0, z1),
                 "south": (x0, z0, y0, x1, z1, y1), "north": (x0, z0, 16 - y1, x1, z1, 16 - y0),
                 "east": (y0, x0, z0, y1, x1, z1), "west": (16 - y1, x0, z0, 16 - y0, x1, z1)}[f])
base = [(0, 0, 0, 16, 8, 16), (1, 8, 1, 15, 12, 15)]
tube = [(4, 12, 4, 12, 18, 12), (4, 18, 4, 5, 28, 12), (11, 18, 4, 12, 28, 12), (5, 18, 4, 11, 28, 5), (5, 18, 11, 11, 28, 12)]
cannon = json.loads((gen.parent.parent / "assets/aeronautics/blockstates/mounted_potato_cannon.json").read_text())["variants"]
block("mounted_potato_cannon", {
    "template": "minecraft:stone",
    "properties": {"hardness": 1.5, "explosion_resistance": 6.0, "requires_tool": True, "occludes": False},
    "state_properties": {"facing": {"type": "enum", "values": list(FACINGS)}} | {k: {"type": "boolean"} for k in ("axis_along_first", "blocked", "powered")},
    "shapes": {"properties": ["blocked", "facing"], "values": {f"{b},{f}": [turned(v, f) for v in base + (tube if b == "false" else [])]
                                                               for b in ("false", "true") for f in FACINGS}},
}, {k: (v["model"].removeprefix("aeronautics:block/"), {a: v[a] for a in ("x", "y") if a in v}) for k, v in cannon.items()})

for kind in ("block/airtight", "block/envelope", "item/burner_fire", "item/envelope", "item/shaftless_envelope"):
    put(f"data/{ID}/tags/{kind}.json", own(json.loads((gen / f"tags/{kind}.json").read_text())))
wanted = {f"{c}_envelope" for c in COLORS} | {"adjustable_burner", "steam_vent", "smart_propeller", "propeller_bearing", "gyroscopic_propeller_bearing", "mounted_potato_cannon"}
for f in gen.glob("recipe/**/*.json"):
    if f.stem in wanted or f.stem.startswith("deploying_envelope_") or f.stem == "envelope_washing":
        put(f"data/{ID}/recipe/{f.relative_to(gen / 'recipe')}", recipe(own(json.loads(f.read_text()))))
def join(path, value):
    """Общий файл: строки других генераторов остаются."""
    file = root / path
    old = json.loads(file.read_text()) if file.exists() else {}
    put(path, {"values": sorted(set(old.get("values", [])) | set(value["values"]))} if "values" in value else dict(sorted((old | value).items())))

join("data/minecraft/tags/block/mineable/axe.json", {"values": [f"{ID}:smart_propeller", f"{ID}:propeller_bearing", f"{ID}:gyroscopic_propeller_bearing"] + [f"{ID}:{c}_envelope{s}" for c in COLORS for s in ("", "_encased_shaft")]})
join("data/minecraft/tags/block/mineable/pickaxe.json", {"values": [f"{ID}:adjustable_burner", f"{ID}:steam_vent", f"{ID}:smart_propeller", f"{ID}:propeller_bearing", f"{ID}:gyroscopic_propeller_bearing", f"{ID}:mounted_potato_cannon", f"{ID}:levitite", f"{ID}:pearlescent_levitite"]})

sim = pathlib.Path(sys.argv[1]) / "simulated/common/src/generated/resources/data/simulated"
for name in ("gyroscopic_mechanism", "incomplete_gyroscopic_mechanism"):
    # `incomplete` — деталь на полпути, как незаконченный точный механизм Create.
    put(f"data/{ID}/horizon/item/{name}.json", {"template": "minecraft:paper",
        "components": {"minecraft:item_name": {"translate": f"item.simulated.{name}"}}})
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"simulated:item/{name}"}})
put(f"data/{ID}/recipe/sequenced_assembly/gyroscopic_mechanism.json",
    recipe(own(json.loads((sim / "recipe/sequenced_assembly/gyroscopic_mechanism.json").read_text()))))

# Левитит. Таблицы добычи у него нет и в оригинале.
for name in ("levitite", "pearlescent_levitite"):
    put(f"data/{ID}/horizon/block/{name}.json", {"template": "minecraft:stone",
        "properties": {"hardness": 7.0, "explosion_resistance": 20.0, "light": 10, "sounds": "minecraft:amethyst_block"},
        "components": {"minecraft:item_name": {"translate": f"block.aeronautics.{name}"}}})
    put(f"assets/{ID}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"aeronautics:item/{name}"}})
    put(f"assets/{ID}/blockstates/{name}.json", {"variants": {"": {"model": f"aeronautics:block/{name}"}}})
put(f"data/{ID}/horizon/fluid/levitite_blend.json", {"sprite": "aeronautics:fluid/levitite_blend_still",
    "world": {"tick_delay": 25, "drop_off": 2, "slope_find_distance": 3, "source_conversion": False, "bucket": True}})
put(f"assets/{ID}/items/levitite_blend_bucket.json", {"model": {"type": "minecraft:model", "model": "aeronautics:item/levitite_blend_bucket"}})
put(f"data/{ID}/horizon/item/end_stone_powder.json", {"template": "minecraft:paper",
    "components": {"minecraft:item_name": {"translate": "item.aeronautics.end_stone_powder"}}})
put(f"assets/{ID}/items/end_stone_powder.json", {"model": {"type": "minecraft:model", "model": "aeronautics:item/end_stone_powder"}})
for f in list(gen.glob("tags/block/levitite*.json")) + list(gen.glob("tags/item/levitite*.json")):
    # `#c:storage_blocks/coal` объявляет NeoForge; в игре без него неизвестный тег отменяет загрузку всех ресурсов.
    text = f.read_text().replace("#c:storage_blocks/coal", "minecraft:coal_block")
    put(f"data/{ID}/{f.relative_to(gen)}", own(json.loads(text)))
for name in ("mixing/levitite_blend", "crushing/end_stone_powder"):
    put(f"data/{ID}/recipe/{name}.json", recipe(own(json.loads((gen / f"recipe/{name}.json").read_text()))))


# Лётные очки (кожаный материал брони, защита 1, прочность 15 × 11), пластинка и достижения.
res = pathlib.Path(sys.argv[1]) / "aeronautics/common/src/main/resources/data/aeronautics"
name = lambda n: {"minecraft:item_name": {"translate": f"item.aeronautics.{n}"}}
put(f"data/{ID}/horizon/item/aviators_goggles.json", {"template": "minecraft:leather_helmet", "components": name("aviators_goggles") | {
    "minecraft:max_damage": 165, "!minecraft:dyed_color": {},
    "minecraft:equippable": {"slot": "head", "equip_sound": "minecraft:item.armor.equip_leather",
        # Самой модели нет: её рисует physblock. Но без имени игра рисует над головой значок предмета.
        "asset_id": f"{ID}:aviators_goggles"}}})
put("assets/minecraft/atlases/blocks.json", {"sources": [{"type": "minecraft:single", "resource": f"aeronautics:{t}"}
    for t in ("models/armor/aviators_goggles_layer_1", "fluid/levitite_blend_still", "fluid/levitite_blend_flow")]})
put(f"data/{ID}/horizon/item/music_disc_cloud_skipper.json", {"template": "minecraft:music_disc_cat", "max_stack_size": 1, "rarity": "rare",
    "components": name("music_disc_cloud_skipper") | {"minecraft:jukebox_playable": f"{ID}:cloud_skipper"}})
for n in ("aviators_goggles", "music_disc_cloud_skipper"):
    put(f"assets/{ID}/items/{n}.json", {"model": {"type": "minecraft:model", "model": f"aeronautics:item/{n}"}})
put(f"data/{ID}/jukebox_song/cloud_skipper.json", json.loads((res / "jukebox_song/cloud_skipper.json").read_text()))
# Подсказка пластинки берёт ключ по имени мода, а не из описания песни.
join(f"assets/{ID}/lang/en_us.json", {f"jukebox_song.{ID}.cloud_skipper": "Starlotte - Cloud Skipper"})
put(f"data/{ID}/recipe/aviators_goggles.json", recipe(own(json.loads((gen / "recipe/aviators_goggles.json").read_text()))))
for f in gen.glob("advancement/*.json"):
    a = json.loads(f.read_text())
    texts = {k: a["display"][k] for k in ("title", "description")}
    background = a["display"].get("background")
    a = own(a)
    a["display"] |= texts
    if background:
        # С 1.21.5 фон — имя текстуры без `textures/` и `.png`.
        a["display"]["background"] = background.replace("textures/", "").removesuffix(".png")
    for c in a["criteria"].values():
        # Свои события оригинала выдаёт код аддона.
        if c["trigger"].endswith("_builtin"):
            c.clear(); c["trigger"] = "minecraft:impossible"
    put(f"data/{ID}/advancement/{f.name}", a)
