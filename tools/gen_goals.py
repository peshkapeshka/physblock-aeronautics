#!/usr/bin/env python3
"""Достижения, которые выдаёт код: медовый клей (src/goals.rs) и море Края (src/end_sea.rs).

python3 -I tools/gen_goals.py ПАПКА   (ПАПКА — исходники Simulated-Project)
"""
import json
import sys
from pathlib import Path

ID = "physblock_aeronautics"
root = Path(__file__).resolve().parent.parent
gen = Path(sys.argv[1]) / "simulated/common/src/generated/resources/data/simulated/advancement"

for name in ("not_gonna_sugarcoat_it", "call_of_the_void"):
    goal = json.loads((gen / f"{name}.json").read_text())
    goal["parent"] = goal["parent"].replace("simulated:", f"{ID}:")
    goal["criteria"]["0"] = {"trigger": "minecraft:impossible"}
    out = root / f"data/{ID}/advancement/{name}.json"
    out.write_text(json.dumps(goal, ensure_ascii=False, indent=2) + "\n")
    print(out.relative_to(root))
