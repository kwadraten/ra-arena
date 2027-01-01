#!/usr/bin/env python3
"""Exercise the real bot over stdio with synthetic observations and grants.

Not a match. These fixtures check choice of orders, never engine execution.
Coordinates are local to the stock PCOFDUNE.MAP test board.
"""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from verify_result import check, load


def obj(alias, code, x, y, hp=100, caps=(), **facts):
    return dict(id=alias, type=code, x=x, y=y, health=hp, capabilities=caps, **facts)


def grant(name):
    return [{"type": name, "target": "cell"}]


def damage(extra, frame):
    extra["buildings"][1]["health"] = max(5, 100 - 9 * (frame // 16))
    return extra


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--maps", type=Path, required=True)
    ap.add_argument("--nexgen", type=Path, default=Path(__file__).parent / "player/nexgen-arena")
    ap.add_argument("--books", choices=["normal", "hard", "hard-legal"], default="normal")
    ap.add_argument("--game-dir", type=Path)
    args = ap.parse_args()
    name = "PCOFDUNE.MAP"
    atlas = args.maps / (name + ".atlas.json")
    tiles = args.maps / (name + ".terrain.json")
    a = load(atlas)
    _, _, w, h = map(int, a["size"].split(","))
    info = {"name": name, "width": w, "height": h, "theater": load(tiles)["theater"]}
    cmd = [
        args.nexgen.resolve(),
        "--books",
        args.books,
        "--atlas",
        atlas,
        a["source"] + "-" + a["rules"],
        "--terrain",
        tiles,
    ]
    if args.game_dir:
        cmd += ["--game-dir", args.game_dir.resolve()]

    def run(label, frames, expect, forbid=(), country="Russians"):
        rows = []
        for i, frame in enumerate(frames):
            item = {
                "frame": 1600 + i * 16,
                "tick": 100 + i,
                "maxOrdersPerStep": 24,
                "players": [
                    {"name": "A", "country": country, "own": True},
                    {"name": "B", "country": "French", "own": False},
                ],
                "buildings": [obj("u1", "NACNST", 56, 81)],
                "units": [],
                "enemies": [],
                "actions": [],
                "economy": {"credits": 4500, "powerOutput": 700, "powerDrain": 200},
                "exploredTerrain": [],
            }
            if not i:
                item["matchInfo"] = {
                    "map": info,
                    "initialOptions": {"startingCredits": 10000},
                    "currentOptions": {"superWeapons": True, "techLevel": 10},
                }
            item.update(frame)
            rows.append(json.dumps(item))
        with tempfile.TemporaryDirectory() as tmp:
            trace = Path(tmp) / "case.jsonl"
            proc = subprocess.run(
                [*cmd, "--trace", trace],
                input="BOOT\n" + "\n".join(rows) + "\n",
                capture_output=True,
                check=False,
                timeout=45,
                text=True,
            )
            check(proc.returncode == 0, label + " " + proc.stderr[-300:])
            heads, *answers = list(map(json.loads, proc.stdout.splitlines()))
            setup, *decisions = list(map(json.loads, trace.read_text().splitlines()))
        check(
            heads["type"] == "ready"
            and setup["tier"] == args.books
            and len(answers) == len(decisions) == len(frames),
            label + " handshake",
        )
        emitted = []
        for i, (decision, answer) in enumerate(zip(decisions, answers)):
            check(
                not decision["error"] and not decision["missing"],
                label + " invalid seat " + str(decision["error"]),
            )
            check(answer["tick"] == 100 + i and answer["type"] == "act", label + " turn")
            emitted.extend(answer["actionIds"])
        wanted = [p for p in expect if not any(id.startswith(p) for id in emitted)]
        rejected = [p for p in forbid if any(p in id for id in emitted)]
        check(
            not wanted and not rejected,
            f"{label}: missing {wanted} prohibited {rejected}; got {emitted[:18]} {decisions[-1]['skip']}",
        )
        print(
            label,
            "OK",
            *[id for id in emitted if any(id.startswith(p) for p in expect)][:5],
            flush=True,
        )

    yard = obj("u1", "NACNST", 56, 81)
    enemy = obj("e1", "GACNST", 82, 54, 25, owner="B")
    foe = [
        enemy,
        obj("e2", "GAWEAP", 78, 55, 10, owner="B"),
        obj("e3", "GAPOWR", 80, 60, 10, owner="B"),
    ]
    run(
        "no launch from timers",
        [
            {
                "enemies": foe,
                "superweaponTimers": [
                    {"type": "NukeSpecial", "state": "charging", "framesRemaining": 2}
                ],
            }
        ],
        [],
        [":superweapon:"],
    )
    for code in ("NukeSpecial", "LightningStormSpecial", "PsychicDominatorSpecial"):
        run(code, [{"enemies": foe, "superweapons": grant(code)}], [f"r:100:superweapon:{code}:"])
    run("no known enemy", [{"superweapons": grant("NukeSpecial")}], [], [":superweapon:"])
    run(
        "no spontaneous warp",
        [{"superweapons": grant("ChronoWarpSpecial"), "enemies": foe}],
        [],
        [":superweapon:"],
    )
    run(
        "genetic converter",
        [
            {
                "buildings": [obj("u1", "YACNST", 56, 81)],
                "enemies": [
                    obj("e" + str(1 + i), "GGI", 73 + i % 3, 62 + i // 3, owner="B")
                    for i in range(6)
                ],
                "superweapons": grant("GeneticConverterSpecial"),
            }
        ],
        ["r:100:superweapon:GeneticConverterSpecial:"],
        country="YuriCountry",
    )
    tanks = [
        obj("u" + str(10 + i), "HTNK", 66 + i % 2, 68 + i // 2, mission="Guard") for i in range(4)
    ]
    run(
        "iron curtain",
        [
            {
                "units": tanks,
                "enemies": [obj("e1", "MTNK", 70, 69, owner="B")],
                "superweapons": grant("IronCurtainSpecial"),
            }
        ],
        ["r:100:superweapon:IronCurtainSpecial:"],
    )
    run(
        "one cheap tank",
        [
            {
                "units": tanks[:1],
                "enemies": [obj("e1", "MTNK", 70, 69, owner="B")],
                "superweapons": grant("IronCurtainSpecial"),
            }
        ],
        [],
        [":superweapon:IronCurtainSpecial:"],
    )
    run(
        "repairs use public offer",
        [
            {
                "buildings": [yard, obj("u3", "NAPOWR", 51, 79, 60)],
                "actions": [{"id": "fix", "kind": "repair", "unit": "u3"}],
            }
        ],
        ["fix"],
    )
    run(
        "dispose surplus generator",
        [
            {
                "buildings": [yard, obj("u3", "NAPOWR", 51, 79), obj("u4", "NANRCT", 58, 75)],
                "actions": [{"id": "sale", "kind": "sell", "unit": "u3"}],
            }
        ],
        ["sale"],
    )
    run(
        "nearer factory",
        [
            {
                "enemies": foe,
                "buildings": [
                    yard,
                    obj("u3", "NAWEAP", 52, 76),
                    obj("u4", "NAWEAP", 72, 62, caps=["primary_factory"]),
                ],
            }
        ],
        ["r:100:primary_factory:u4"],
    )
    run(
        "defer factory switch",
        [
            {
                "enemies": foe,
                "buildings": [
                    yard,
                    obj("u3", "NAWEAP", 52, 76),
                    obj("u4", "NAWEAP", 72, 62, caps=["primary_factory"]),
                ],
                "production": [
                    {
                        "category": "vehicle",
                        "type": "HTNK",
                        "state": "building",
                        "progress": 75,
                        "queued": 0,
                    }
                ],
            }
        ],
        [],
        [":primary_factory:"],
    )
    losses = [
        damage(
            {
                "buildings": [yard, obj("u3", "NATECH", 54, 75)],
                "enemies": [obj("e1", "MTNK", 57, 74, owner="B")],
                "actions": [{"id": "salvage", "kind": "sell", "unit": "u3"}],
            },
            t,
        )
        for t in range(0, 192, 16)
    ]
    run("no panic after one hit", losses[:2], [], ["salvage"])
    run("emergency sell", losses, ["salvage"])


if __name__ == "__main__":
    main()
