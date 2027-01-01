#!/usr/bin/env python3
"""Boot a local player with a public map. Validate its first frame and two mismatch paths."""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from verify_result import check, load


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--maps", type=Path, required=True)
    ap.add_argument("--board", default="PCOFDUNE.MAP")
    ap.add_argument("--nexgen", type=Path, default=Path(__file__).parent / "player/nexgen-arena")
    ap.add_argument("--game-dir", type=Path)
    ap.add_argument("--books", choices=["normal", "hard", "hard-legal"], default="normal")
    args = ap.parse_args()
    name = args.board.upper()
    atlas = args.maps.resolve() / (name + ".atlas.json")
    tiles = args.maps.resolve() / (name + ".terrain.json")
    a, t = load(atlas), load(tiles)
    x, y = next(iter(a["starts"].values()))
    _, _, w, h = map(int, a["size"].split(","))
    observed = {"name": name, "width": w, "height": h, "theater": t["theater"]}
    key = a["source"] + "-" + a["rules"]
    frame = {
        "tick": 0,
        "frame": 0,
        "players": [
            {"own": True, "name": "A", "country": "Russians"},
            {"own": False, "name": "B", "country": "French"},
        ],
        "economy": {"credits": 10000},
        "maxOrdersPerStep": 16,
        "units": [
            {
                "id": "u1",
                "type": "SMCV",
                "x": x,
                "y": y,
                "health": 100,
                "capabilities": ["march", "move", "stop"],
            }
        ],
        "actions": [{"kind": "deploy", "unit": "u1", "id": "a0_1"}],
        "matchInfo": {"map": observed, "initialOptions": {"startingCredits": 10000}},
    }
    with tempfile.TemporaryDirectory() as td:

        def run(tag, identity):
            trace = Path(td) / (tag + ".jsonl")
            cmd = [
                args.nexgen.resolve(),
                "--books",
                args.books,
                "--atlas",
                atlas,
                identity,
                "--terrain",
                tiles,
                "--trace",
                trace,
            ]
            if args.game_dir:
                cmd += ["--game-dir", args.game_dir.resolve()]
            res = subprocess.run(
                cmd,
                input="BOOT\n" + json.dumps(frame) + "\n",
                text=True,
                capture_output=True,
                check=False,
                timeout=25,
            )
            return res, trace

        ok, trace = run("ok", key)
        check(ok.returncode == 0, ok.stderr[-512:])
        ready, turn = map(json.loads, ok.stdout.splitlines())
        stats, state = map(json.loads, trace.read_text().splitlines())
        check(
            ready["protocolVersion"] == 2
            and ready["type"] == "ready"
            and ready["name"] == "NexGen"
            and turn["type"] == "act"
            and turn["tick"] == 0,
            "handshake",
        )
        check(
            stats["tier"] == args.books
            and stats["source"] == a["source"]
            and stats["cells"] == sum(r[2] for r in t["rows"])
            and stats["starts"] == len(a["starts"])
            and stats["ore"] == len(a["ore"]),
            "boot snapshot",
        )
        check(state["e"] == 0 and state["missing"] == 0 and not state["error"], "bad observation")
        bad, _ = run("wrong-key", key + "0")
        check(
            bad.returncode != 0 and "mismatch" in bad.stderr and not bad.stdout,
            "wrong atlas key accepted",
        )
        observed["name"] = "MISMATCH.MAP"
        bad, _ = run("wrong-map", key)
        check(
            bad.returncode != 0
            and "different map" in bad.stderr
            and len(bad.stdout.splitlines()) == 1,
            "wrong announced map accepted",
        )
        print(
            name,
            "ok",
            stats["cells"],
            "cells,",
            stats["ore"],
            "mineral cells,",
            stats["starts"],
            "public starts",
        )


if __name__ == "__main__":
    main()
