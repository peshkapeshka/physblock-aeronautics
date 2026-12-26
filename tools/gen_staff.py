"""Данные творческого посоха физики. Запуск: python3 -I tools/gen_staff.py

Рецепта у посоха нет: как и в оригинале, он только творческий."""
import json, pathlib

root = pathlib.Path(__file__).resolve().parent.parent
ID, NAME = "physblock_aeronautics", "creative_physics_staff"

def put(path, value):
    (root / path).parent.mkdir(parents=True, exist_ok=True)
    (root / path).write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n")

put(f"data/{ID}/horizon/item/{NAME}.json", {
    "template": "minecraft:paper",
    "components": {
        "minecraft:item_name": {"translate": f"item.simulated.{NAME}"},
        "minecraft:max_stack_size": 1,
        "minecraft:rarity": "epic",
    },
})
put(f"assets/{ID}/items/{NAME}.json", {"model": {
    "type": "minecraft:special",
    "base": f"simulated:item/{NAME}/item",
    "model": {"type": f"{ID}:{NAME}"},
}})
