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
    ap.add_argument("--maps", type=Path, required=True, help="prepared PCOFDUNE.MAP and XMP32S8.MAP")
    ap.add_argument("--nexgen", type=Path, default=Path(__file__).parent / "player/nexgen-arena")
    ap.add_argument("--books", choices=["normal", "hard", "hard-legal"], default="normal")
    ap.add_argument("--game-dir", type=Path)
    args = ap.parse_args()
    def scenario(name):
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
        return info, cmd

    dune = scenario("PCOFDUNE.MAP")

    def run(label, frames, expect, forbid=(), country="Russians", board=dune):
        info, cmd = board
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
        return decisions, answers

    yard = obj("u1", "NACNST", 56, 81)
    enemy = obj("e1", "GACNST", 82, 54, 25, owner="B")
    if args.books == "normal":
        dog = {"id": "buy-dog", "kind": "produce", "category": "infantry", "type": "DOG"}
        engineer = {"id": "buy-engineer", "kind": "produce", "category": "infantry", "type": "SENGINEER"}
        funds = {"credits": 10000, "powerOutput": 150, "powerDrain": 20}
        # The small map's capture task owns the first barracks slot. The
        # regular scout request must not buy a second unit outside the queue.
        run(
            "capture before scouting",
            [{
                "buildings": [yard, obj("u2", "NAPOWR", 52, 83), obj("u3", "NAHAND", 49, 82)],
                "economy": funds,
                "actions": [dog, engineer],
            }],
            ["buy-engineer"],
            ["buy-dog"],
        )
        scout, _ = run(
            "scout before tanks",
            [{
                "buildings": [obj("u1", "NACNST", 38, 81), obj("u2", "NAPOWR", 33, 84),
                              obj("u3", "NAHAND", 29, 83)],
                "economy": funds,
                "actions": [dog, engineer],
            }],
            ["buy-dog"],
            ["buy-engineer"],
            board=scenario("XMP32S8.MAP"),
        )
        # For a published pairing, check the installed player before contact.
        game = args.game_dir or args.nexgen.resolve().parent / "YURI"
        table = load(game.parent / "data" / "duel_maps.json")
        if [0, 6] in table.get("ice", {}).get("diagonals", []):
            atlas = load(args.maps / "XMP32S8.MAP.atlas.json")
            prior = {"cell": atlas["starts"]["6"], "source": "Start"}
            check(scout[0]["opponentBase"] == prior, "missing public opening estimate")

    # Take away the enemy aliases after contact. A geographic memory may
    # survive, but the scout must turn out and continue on a fresh route.
    def patrol(frame, x, y, enemies=(), previous=None):
        return {
            "frame": frame,
            "units": [obj("dog", "DOG", x, y, caps=["march", "stop"])],
            "enemies": enemies,
            "orderResults": [] if previous is None else [
                {"tick": previous, "index": 0, "status": "admitted"}
            ],
            "exploredTerrain": [{"x": x - 8, "y": y, "cells": "g" * 17}],
        }

    decisions, answers = run(
        "recon after contact",
        [
            patrol(1600, 65, 81),
            patrol(1760, 74, 54, [enemy, obj("e2", "GAPILL", 79, 54, owner="B")], 100),
            patrol(1920, 70, 66, previous=101),
        ],
        ["r:101:march:dog:", "r:102:march:dog:"],
        forbid=[":attack:"],
    )
    states = [d["scout"] for d in decisions]
    check([d["phase"] for d in states] == ["locate", "evade", "sweep"], str(states))
    check([d["e"] for d in decisions] == [0, 2, 0], "stale enemy in live view")
    check(decisions[-1]["opponentBase"]["source"] == "Yard", "lost fogged location")
    x, y = states[1]["waypoint"]
    check((x - 79) ** 2 + (y - 54) ** 2 > 25, "steered toward the pillbox")
    for row, decision in zip(answers, states):
        check(len([a for a in row["actionIds"] if ":dog:" in a]) <= 1, str(decision))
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
