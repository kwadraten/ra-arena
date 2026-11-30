#!/usr/bin/env python3
"""Exercise dense SDK 4 observations through the unmodified Lua worker.

No engine/sandbox overrides. Commands and enemy aliases change at every step,
so the worker also checks that a cached strategic plan never reuses an offer.
"""
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FAMILIES = {
    "allied": (["MTNK", "SREF", "FV", "GGI"],
               ["GACNST", "GAPOWR", "GAPOWR", "GAREFN", "GAWEAP", "GAPILE", "GAAIRC", "GATECH"],
               "ATESLA", "ENGINEER"),
    "soviet": (["HTNK", "V3", "HTK", "SHK"],
               ["NACNST", "NAPOWR", "NAPOWR", "NAREFN", "NAWEAP", "NAHAND", "NARADR", "NATECH"],
               "TESLA", "SENGINEER"),
    "yuri": (["LTNK", "TELE", "YTNK", "INIT"],
             ["YACNST", "YAPOWR", "YAPOWR", "YAREFN", "YAWEAP", "YABRCK", "NAPSIS", "YATECH"],
             "YAPSYT", "YENGINEER"),
}


def scenario(family, contacts, placement=False):
    unit_types, buildings, defense, engineer = FAMILIES[family]
    units = [dict(id=f"u{i}", type=unit_types[i % 4], health=100,
                  category="infantry" if i % 4 == 3 else "vehicle",
                  x=48 + i % 5, y=48 + i // 5) for i in range(24)]
    base = [dict(id=f"b{i}", type=t, health=100, category="building",
                 x=40 + i % 4 * 3, y=40 + i // 4 * 3) for i, t in enumerate(buildings)]
    types = ["HTNK", "E2", "V3", "FLAKT", "YURI", "SREF", "TESLA", "NACNST"]
    steps = []
    for step in range(6):
        enemies = [dict(id=f"e{step}_{i}", type=types[i % 8], health=100,
                        category="building" if i % 8 >= 6 else
                        "infantry" if i % 8 in (1, 3, 4) else "vehicle",
                        x=60 + i % 20, y=42 + i // 20 * 3) for i in range(contacts)]
        actions = []
        for i, unit in enumerate(units):
            for enemy in enemies[i % 8 * 8:i % 8 * 8 + 12]:
                actions.append(dict(kind="attack", unit=unit["id"], target=enemy["id"],
                                    x=enemy["x"], y=enemy["y"]))
            for dx, dy in ((5, 0), (-5, 0), (0, 5), (0, -5), (3, 3), (-3, -3)):
                actions.append(dict(kind="attack_move", unit=unit["id"],
                                    x=unit["x"] + dx, y=unit["y"] + dy))
        products = [(buildings[1], "building"), (buildings[3], "building"),
                    (buildings[4], "building"), (defense, "defense"),
                    (engineer, "infantry")]
        products += [(t, "infantry" if i == 3 else "vehicle") for i, t in enumerate(unit_types)]
        actions += [dict(kind="produce", type=t, category=lane) for t, lane in products]
        if placement:
            actions += [dict(kind="place", type="GAPILL", category="defense",
                             x=30+i%16, y=30+i//16) for i in range(128)]
        for i, action in enumerate(actions):
            action["id"] = f"a{step}_{i}"
        steps.append(dict(frame=16000 + step * 320, rally=[55, 55], units=units,
                          buildings=base, enemies=enemies, actions=actions,
                          economy=dict(credits=6500, powerOutput=1000, powerDrain=300),
                          terrain=[dict(x=x, y=y, kind=0) for x in range(20, 65) for y in range(20, 65)],
                          production=[dict(category="defense", type="GAPILL", progress=100,
                                           state="ready", queued=0)] if placement else [],
                          maxOrdersPerStep=128))
    return {"steps": steps}


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="iron-budget-") as directory:
        for family, count, placement in [("allied", 80, False), ("allied", 200, False),
                                        ("allied", 350, False), ("soviet", 350, False),
                                        ("yuri", 350, False), ("allied", 80, True),
                                        ("allied", 350, True)]:
            path = Path(directory) / "scenario.json"
            path.write_text(json.dumps(scenario(family, count, placement)), encoding="utf-8")
            run = subprocess.run([sys.executable, "tools/mock-lua.py", "bots/iron", str(path), "--stats"],
                                 cwd=ROOT, capture_output=True, text=True)
            match = re.search(r"instructions: peak=(\d+), total=(\d+)", run.stdout)
            if run.returncode or not match:
                raise AssertionError(f"{family}/{count}: {run.stdout}\n{run.stderr}")
            peak, total = map(int, match.groups())
            assert peak < 380000, (family, count, peak)
            results.append(dict(family=family, contacts=count, placements=128 if placement else 0,
                                peak=peak, total=total, steps=6))
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
