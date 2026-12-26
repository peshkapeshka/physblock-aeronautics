#!/usr/bin/env python3
"""Свойства блоков, которых не было в файлах: цвет на карте, инструмент, лава, ток сквозь блок.

Запускать последним, после остальных gen_*.py: правит готовые data/…/horizon/block/*.json.
Всё, что не названо в файле блока, Horizon берёт у образца (`template`), а образец чаще всего камень:
без этого деревянный прибор не выпадал бы без кирки, а неполный блок проводил бы редстоун.
Источник — `SharedProperties` Create и `Sim/Aero/OffroadBlocks` (MIT).
"""
import json
from pathlib import Path

BLOCKS = Path(__file__).resolve().parent.parent / "data/physblock_aeronautics/horizon/block"
COLORS = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
MAP = dict(zip(COLORS, [8] + list(range(15, 30))))
GRAY, PODZOL = 21, 34

WOODEN = dict(hardness=2.0, explosion_resistance=2.0, sounds="minecraft:oak_planks", requires_tool=False, instrument="BASS", ignited_by_lava=True, map_color=PODZOL)
SOFT = dict(hardness=3.0, explosion_resistance=6.0, sounds="minecraft:gold_block", requires_tool=True, instrument="BELL", ignited_by_lava=False, map_color=30)
STONE = dict(hardness=1.5, explosion_resistance=6.0, sounds="minecraft:stone", requires_tool=True, instrument="BASEDRUM", ignited_by_lava=False, map_color=11)
NETHERITE = dict(hardness=5.0, explosion_resistance=1200.0, sounds="minecraft:netherite_block", requires_tool=True, instrument="HARP", ignited_by_lava=False, map_color=29)
# `BlockBehaviour.Properties.of()`: цвета на карте нет, инструмент не нужен.
PLAIN = dict(requires_tool=False, instrument="HARP", ignited_by_lava=False, map_color=0)
HEAVY = {"sounds": "minecraft:netherite_block"}
COPPER = {"sounds": "minecraft:copper_block"}

RULES = {
    "swivel_bearing": NETHERITE,
    "swivel_bearing_link_block": NETHERITE,
    "merging_glue": PLAIN | {"map_color": 1},
    "levitite": PLAIN,
    "pearlescent_levitite": PLAIN,
    "redstone_accumulator": PLAIN,
    "redstone_inductor": PLAIN,
    "contraption_diagram": PLAIN,
    "directional_gearshift": STONE | {"map_color": PODZOL},
    "analog_transmission": STONE,
    "torsion_spring": STONE,
    "directional_linked_receiver": STONE,
    "modulating_linked_receiver": STONE,
    "mounted_potato_cannon": STONE,
    "propeller_bearing": STONE | COPPER,
    "gyroscopic_propeller_bearing": STONE | COPPER,
    "docking_connector": STONE | HEAVY,
    "paired_docking_connector": STONE | HEAVY,
    "redstone_magnet": STONE | HEAVY,
    "adjustable_burner": STONE | HEAVY,
    "steam_vent": STONE | HEAVY,
    "auger_shaft": SOFT | HEAVY,
    "auger_cog": SOFT | HEAVY,
    "borehead_bearing": SOFT | HEAVY | {"map_color": GRAY},
    "rockcutting_wheel": SOFT | HEAVY | {"map_color": GRAY},
    "laser_pointer": SOFT,
    "optical_sensor": SOFT,
    "linked_typewriter": SOFT,
    "smart_propeller": SOFT,
    "spring": SOFT,
    "gimbal_sensor": SOFT | {"map_color": 40},
    "laser_sensor": WOODEN,
    "velocity_sensor": WOODEN,
    "altitude_sensor": WOODEN,
    "navigation_table": WOODEN,
    "steering_wheel": WOODEN,
    "iron_handle": STONE | COPPER,
    "copper_handle": STONE | COPPER,
}
for c in COLORS:
    RULES |= {
        f"{c}_envelope": WOODEN | {"sounds": "minecraft:white_wool", "map_color": MAP[c]},
        f"{c}_envelope_encased_shaft": WOODEN | {"sounds": "minecraft:white_wool", "map_color": MAP[c]},
        f"{c}_symmetric_sail": WOODEN | {"sounds": "minecraft:scaffolding"},
        f"{c}_nameplate": WOODEN,
        f"{c}_portable_engine": STONE | HEAVY,
        f"{c}_handle": STONE | COPPER,
    }
# `isRedstoneConductor(never)`; прочие проводят ток, только если занимают клетку целиком.
NEVER = {"directional_gearshift", "analog_transmission", "docking_connector", "paired_docking_connector", "borehead_bearing"}
# Свойства рычага берутся у самого рычага.
AS_TEMPLATE = {"throttle_lever"}
FULL = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]


def full(block):
    shapes = block.get("shapes")
    if shapes is None:
        return True
    values = [*shapes.get("values", {}).values(), *([shapes["default"]] if "default" in shapes else [])]
    return all([[float(x) for x in box] for box in v] == FULL for v in values)


def main():
    seen = set()
    for path in sorted(BLOCKS.glob("*.json")):
        name, block = path.stem, json.loads(path.read_text())
        if name in AS_TEMPLATE:
            continue
        seen.add(name)
        rule = dict(RULES[name])
        if name in NEVER or not full(block):
            rule["redstone_conductor"] = False
        block["properties"] = block.get("properties", {}) | rule
        path.write_text(json.dumps(block, indent=2, ensure_ascii=False) + "\n")
    assert not RULES.keys() - seen, RULES.keys() - seen


if __name__ == "__main__":
    main()
