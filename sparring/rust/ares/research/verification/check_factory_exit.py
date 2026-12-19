#!/usr/bin/env python3
"""Quick synthetic regression check for Ares factory-exit protection.

Run from the RA Arena repository root:

    python -B sparring/rust/ares/research/verification/check_factory_exit.py
    python -B sparring/rust/ares/research/verification/check_factory_exit.py --bot PATH

The script starts the local ares-bot.exe on JSON bot observations only (no
engine, map, or retail files). A synthetic NAWEAP uses a 5x3 foundation. The
checks are:

1. rules + art loaded (WeaponsFactory=yes): tanks inside the foundation or on
   its last cell receive no route order; a tank just outside east still does.
2. no rules or art loaded (fallback profile): the same protection still holds,
   and units outside the foundation still receive orders.
3. --ablate factory-exit with a tank fixed inside the foundation: the repeated
   order circuit breaker stops issuing identical-position march orders after
   at most three consecutive commands, and orders resume after the tank moves.

Exit status is 0 only when every check passes. The script writes only to a
temporary directory and reports a compact JSON summary.
"""
import argparse
import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[5]
DEFAULT_BOT = ROOT / "runtime/ares/target/fast/ares-bot.exe"
MOVE_KINDS = {
    "move", "attack_move", "march", "attack_march",
    "march_path", "attack_march_path", "move_target", "attack_move_target",
}
STALL_LIMIT = 3

# Minimal synthetic rules. No retail data: only enough type registrations and
# fields for a land vehicle factory, its 5x3 art foundation, tanks, and a few
# unrelated placeholders required by the parser.
RULES = """[General]
BaseUnit=RIG
[VehicleTypes]
12=HTNK
13=HTK
14=RIG
[RIG]
Cost=3000
DeploysInto=GACNST
[HTK]
Speed=8
Cost=500
Strength=180
Armor=light
Primary=Gun
Secondary=Flak
[HTNK]
Speed=6
Cost=900
Strength=400
Armor=heavy
Primary=Gun
[BuildingTypes]
10=NACNST
11=GACNST
12=NASAM
13=NAWEAP
14=NAREFN
15=POST
[POST]
Cost=500
Strength=400
Primary=Gun
[NASAM]
Cost=900
Strength=400
Primary=Flak
[NAWEAP]
Cost=2000
Strength=1000
Factory=UnitType
WeaponsFactory=yes
[NAREFN]
DockUnload=yes
NumberOfDocks=1
Cost=2000
Strength=800
[NACNST]
ConstructionYard=yes
Armor=wood
Strength=1000
Cost=3000
[GACNST]
ConstructionYard=yes
Armor=wood
Strength=1000
Cost=3000
[InfantryTypes]
1=E2
[E2]
Speed=4
Cost=100
Strength=125
Primary=Gun
[AircraftTypes]
1=ORCA
[ORCA]
Speed=14
Cost=1000
Strength=200
Primary=Gun
[Gun]
Damage=50
Range=6
ROF=40
Warhead=WH
[WH]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
"""

ART = "[NAWEAP]\nFoundation=5x3\n"

# Relax only the assay/gate thresholds so a small synthetic observation yields
# real Advance orders instead of falling back to a quiet rally.
GATES = [
    ("operations.caution_pct", "100"),
    ("operations.requirement_pct", "100"),
    ("operations.minimum_units", "0"),
    ("operations.home_reserve_pct", "0"),
    ("fronts.gate_risk_pct", "100"),
    ("fronts.launch_units", "1"),
    ("fronts.launch_frame", "0"),
    ("fronts.follow_cells", "48"),
    ("fronts.sustain_units", "64"),
    ("fronts.pace_cells", "0"),
    ("fronts.chokepoint", "0"),
    ("fronts.assault_home_guards", "64"),
    ("fronts.assault_intercepts", "1"),
    ("squads.clear_assault_alarms", "0"),
    ("operations.sticky_assault_units", "64"),
    ("operations.sticky_accepted_min", "64"),
    ("operations.repulse_loss_pct", "33"),
    ("squads.clear_alarms_advancing", "0"),
    ("timing.gate_discount_cap_pct", "28"),
]


def tank(uid, x, y):
    return {
        "id": uid, "type": "HTNK", "category": "vehicle", "x": x, "y": y,
        "health": 100, "capabilities": ["march", "attack_march", "guard"],
    }


def observation(frame, units, buildings, enemies):
    return {
        "tick": frame // 16,
        "frame": frame,
        "rally": [55, 20],
        "units": units,
        "production": [],
        "actions": [],
        "terrain": [],
        "exploredTerrain": [
            {"x": 74, "y": y, "cells": "g" * 31} for y in range(5, 36)
        ],
        "neutralBuildings": [],
        "maxOrdersPerStep": 64,
        "buildings": buildings,
        "enemies": enemies,
        "economy": {"credits": 5000, "powerOutput": 200, "powerDrain": 30},
    }


def world_units(fixed_inside=True):
    units = [tank("u0", 20, 19), tank("u8", 22, 20), tank("u9", 23, 20)]
    for i in range(1, 7):
        units.append(tank(f"u{i}", 10 + i % 4, 19 + i // 4))
    if not fixed_inside:
        units[0]["x"] = 25
        units[0]["y"] = 25
    return units


def world_buildings():
    return [
        {"id": "yard", "type": "NACNST", "category": "building",
         "x": 8, "y": 20, "health": 100},
        {"id": "shop", "type": "NAWEAP", "category": "building",
         "x": 18, "y": 18, "health": 100},
    ]


def world_enemies():
    enemies = [
        {"id": "redbase", "type": "GACNST", "owner": "red",
         "category": "building", "x": 90, "y": 20, "health": 100},
    ]
    for i in range(3):
        enemies.append({
            "id": f"e{i}", "type": "HTNK", "owner": "red",
            "category": "vehicle", "x": 88 + i % 4, "y": 23 + i // 4,
            "health": 100,
        })
    return enemies


def run_bot(bot, rules, art, ablate, observations, tmp):
    args = [str(bot)]
    if rules:
        rules_path = tmp / "rules.ini"
        rules_path.write_text(RULES, encoding="ascii")
        args += ["--rules", str(rules_path)]
    if art:
        art_path = tmp / "art.ini"
        art_path.write_text(ART, encoding="ascii")
        args += ["--art", str(art_path)]
    for name in ablate:
        args += ["--ablate", name]
    for key, value in GATES:
        args += ["--tune", f"{key}={value}"]

    proc = subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    replies = []
    try:
        proc.stdin.write(b"BOOT\n")
        proc.stdin.flush()
        ready = proc.stdout.readline()
        if not ready.startswith(b'{"type":"ready"'):
            raise ValueError(f"bot did not become ready: {ready!r}")
        for view in observations:
            line = json.dumps(view, separators=(",", ":")).encode("utf-8") + b"\n"
            proc.stdin.write(line)
            proc.stdin.flush()
            reply = proc.stdout.readline()
            if not reply:
                raise ValueError("bot closed stdout before replying")
            parsed = json.loads(reply.decode("utf-8"))
            if parsed.get("type") != "act" or parsed.get("tick") != view["tick"]:
                raise ValueError(f"unexpected bot reply: {parsed}")
            replies.append(list(parsed.get("actionIds", [])))
        proc.stdin.close()
        code = proc.wait(timeout=30)
        err = proc.stderr.read().decode("utf-8", "replace")[-512:]
        if code != 0:
            raise ValueError(f"bot exited {code}: {err}")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)
    return replies


def orders_for(orders, uid):
    found = []
    for order in orders:
        if not order.startswith("r:"):
            continue
        parts = order.split(":")
        if len(parts) >= 4 and parts[2] in MOVE_KINDS and parts[3] == uid:
            found.append(order)
    return found


def factory_case(bot, rules, art, label):
    units = world_units()
    frames = [4800, 4816, 4832]
    observations = [
        observation(f, units, world_buildings(), world_enemies()) for f in frames
    ]
    with tempfile.TemporaryDirectory(prefix="ares-factory-") as name:
        replies = run_bot(bot, rules, art, [], observations, Path(name))
    inside = {"u0": [], "u8": []}
    outside = {"u9": [], "u1": []}
    for i, orders in enumerate(replies):
        for uid in inside:
            inside[uid] += [(frames[i], o) for o in orders_for(orders, uid)]
        for uid in outside:
            outside[uid] += [(frames[i], o) for o in orders_for(orders, uid)]
    if any(inside.values()):
        raise ValueError(f"{label}: orders sent to factory-area tanks: {inside}")
    if not outside["u9"]:
        raise ValueError(f"{label}: tank just outside east received no route")
    if not outside["u1"]:
        raise ValueError(f"{label}: ordinary outside tank received no route")
    return {
        "step_orders": [len(r) for r in replies],
        "inside_orders": sum(len(v) for v in inside.values()),
        "outside_u9_orders": len(outside["u9"]),
        "outside_u1_orders": len(outside["u1"]),
    }


def breaker_case(bot):
    fixed = []
    for step in range(20):
        frame = 4800 + 16 * step
        fixed.append(observation(
            frame, world_units(True), world_buildings(), world_enemies(),
        ))
    moved = []
    for step in range(12):
        frame = 5120 + 16 * step
        moved.append(observation(
            frame, world_units(False), world_buildings(), world_enemies(),
        ))
    with tempfile.TemporaryDirectory(prefix="ares-breaker-") as name:
        tmp = Path(name)
        replies = run_bot(bot, True, True, ["factory-exit"], fixed, tmp)
        hits = [
            i for i, orders in enumerate(replies)
            if orders_for(orders, "u0")
        ]
        if not hits:
            raise ValueError("breaker: tank was never ordered before cutoff")
        if len(hits) > STALL_LIMIT:
            raise ValueError(
                f"breaker: {len(hits)} unchanged-position orders {hits}; "
                f"limit is {STALL_LIMIT}"
            )
        if len(hits) < STALL_LIMIT:
            raise ValueError(f"breaker: expected {STALL_LIMIT} orders, got {hits}")
        if 20 - 1 - hits[-1] < 5:
            raise ValueError(f"breaker: no quiet tail after cutoff: {hits}")
        resumed_replies = run_bot(bot, True, True, ["factory-exit"], moved, tmp)
        resumed = [
            i for i, orders in enumerate(resumed_replies)
            if orders_for(orders, "u0")
        ]
        if not resumed:
            raise ValueError("breaker: no order resumed after tank moved")
    return {
        "fixed_order_steps": hits,
        "moved_order_steps": resumed,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bot", type=Path, default=DEFAULT_BOT)
    args = parser.parse_args()
    bot = args.bot
    if not bot.is_file():
        raise SystemExit(f"bot binary missing: {bot}")
    checks = {
        "rules_factory_exit": lambda: factory_case(bot, True, True, "rules"),
        "fallback_factory_exit": lambda: factory_case(bot, False, False, "fallback"),
        "stall_breaker": lambda: breaker_case(bot),
    }
    results = {}
    failed = False
    for name, run in checks.items():
        try:
            results[name] = {"ok": True, **run()}
        except Exception as exc:  # noqa: BLE001 - report every failed check
            failed = True
            results[name] = {"ok": False, "error": str(exc)}
    print(json.dumps({"bot": str(bot), "checks": results}, indent=2))
    raise SystemExit(1 if failed else 0)


if __name__ == "__main__":
    main()
