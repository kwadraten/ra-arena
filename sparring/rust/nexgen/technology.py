#!/usr/bin/env python3
"""Run the actual fixed-order policy against synthetic public seats.
Checks ordering, changing permissions, power and side selection, not match results.
"""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from exercise import obj
from verify_result import check, load

NATIONS = [
    "Americans",
    "Alliance",
    "French",
    "Germans",
    "British",
    "Africans",
    "Arabs",
    "Confederation",
    "Russians",
    "YuriCountry",
]
G = ["GACNST", "GAPOWR", "GAPILE", "GAREFN", "GAWEAP"]
N = ["NACNST", "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NARADR", "NATECH", "NANRCT"]
Y = ["YACNST", "YAPOWR", "YABRCK", "YAREFN", "YAWEAP"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--nexgen", type=Path, default=Path(__file__).parent / "player/nexgen-arena"
    )
    parser.add_argument("--maps", type=Path, required=True)
    parser.add_argument("--game-dir", type=Path)
    args = parser.parse_args()
    name = "PCOFDUNE.MAP"
    atlas = args.maps / (name + ".atlas.json")
    tiles = args.maps / (name + ".terrain.json")
    a = load(atlas)
    _, _, w, h = map(int, a["size"].split(","))
    info = {"name": name, "width": w, "height": h, "theater": load(tiles)["theater"]}
    cmd = [
        args.nexgen.resolve(),
        "--atlas",
        atlas,
        a["source"] + "-" + a["rules"],
        "--terrain",
        tiles,
    ]
    if args.game_dir:
        cmd += ["--game-dir", args.game_dir.resolve()]

    def case(label, country, owned, offer, *, tier="hard-legal", tech=10, banned=(), power=600):
        frame = {
            "frame": 1600,
            "tick": 100,
            "maxOrdersPerStep": 24,
            "players": [
                {"name": "A", "country": country, "own": True},
                {"name": "B", "country": "French", "own": False},
            ],
            "buildings": [
                obj("u" + str(i + 1), n, 56 + (i % 3) * 5, 81 - (i // 3) * 5)
                for i, n in enumerate(owned)
            ],
            "units": [],
            "enemies": [],
            "actions": [{"id": "buy", "kind": "produce", "category": "building", "type": offer}],
            "economy": {"credits": 10000, "powerOutput": power, "powerDrain": 0},
            "exploredTerrain": [],
            "matchInfo": {
                "map": info,
                "initialOptions": {"startingCredits": 10000},
                "currentOptions": {"techLevel": tech, "superWeapons": True},
                "typeRules": [{"code": x, "access": "banned"} for x in banned],
            },
        }
        with tempfile.TemporaryDirectory() as temp:
            trace = Path(temp) / "state"
            p = subprocess.run(
                [*cmd, "--books", tier, "--trace", trace],
                input="BOOT\n" + json.dumps(frame) + "\n",
                text=True,
                capture_output=True,
                timeout=60,
                check=False,
            )
            check(not p.returncode, label + " " + p.stderr[-240:])
            ready, answer = map(json.loads, p.stdout.splitlines())
            startup, decision = map(json.loads, trace.read_text().splitlines())
        check(
            ready["type"] == "ready"
            and answer["tick"] == 100
            and not decision["error"]
            and not decision["missing"],
            label,
        )
        check(
            startup["tier"] == tier and startup["books"].count("_Hard.xlsx") == 7,
            label + " wrong sheets",
        )
        steps = decision["opening"]
        emitted = answer["actionIds"]
        print(label, steps, emitted)
        check(
            ("buy" in emitted) == (tier == "hard-legal"),
            f"{label} wrong output {decision['orders'][:6]}",
        )
        return steps

    for i, side in enumerate(NATIONS):
        family = G if i < 5 else N if i < 9 else Y
        steps = case(side, side, family[:1], family[1], power=0)
        check(
            steps[0] == family[1] and sorted(steps) == sorted(family[1:]), "invalid order " + side
        )
        # Both components must exist before we may buy a factory. On Soviet
        # maps the factory is an intermediate, not the terminal condition.
        check(max(steps.index(family[2]), steps.index(family[3])) < steps.index(family[4]), side)
        if family == N:
            check(steps.index("NAWEAP") < steps.index("NATECH") < steps.index("NANRCT"), side)

    def sov(label, own, offer, **kwargs):
        return case(label, "Russians", own, offer, **kwargs)

    check(sov("unadapted", N[:1], "NAPOWR", tier="hard") is None, "raw policy replaced")
    check(
        sov("factory is a prerequisite", N[:5], "NARADR") == N[5:],
        "factory prematurely ends opening",
    )
    check(sov("power deficit", N[:6], "NAPOWR", power=15) == N[6:], "supplement displaced goal")
    check(sov("reactor available", N[:7], "NANRCT") == ["NANRCT"], "final purchase")
    check(sov("lost barracks", N[:2] + N[3:4], "NAHAND")[0] == "NAHAND", "lost building")
    check(sov("tech cap", N[:1], "NAPOWR", tech=6) == N[1:5], "unavailable tech")
    check(
        sov("disabled radar", N[:1], "NAPOWR", banned=["NARADR"]) == N[1:5],
        "partial spending on blocked branch",
    )
    check(sov("captured yard", N + G[:1], "GAPILE") == ["GAPILE", "GAWEAP"], "foreign yard")
    print("Technology regression passed")


if __name__ == "__main__":
    main()
