#!/usr/bin/env python3
"""Run both seven-seat C++ organizer sparring configurations and verify replays.

Stage the three organizer bots with tools/stage-cpp-sparring.py first. Use this
only with organizer-built artifacts. Windows runs keep kind=cpp and therefore
exercise the AppContainer launcher even in unranked smoke mode.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NAMES = ("themelios", "stardust", "iron")
MAPS = ("plot", "plot-ore")


def require(yes: bool, reason: str) -> None:
    if not yes:
        raise ValueError(reason)


def run_map(args: argparse.Namespace, map_name: str) -> None:
    path = args.stage / f"{map_name}.json"
    config = json.loads(path.read_text(encoding="utf-8"))
    require(config.get("map") == map_name and len(config.get("lineup", [])) == 7,
            f"{path} is not a seven-seat {map_name} configuration")
    require(set(config.get("bots", {})) == set(NAMES), f"{path}: expected all three C++ sparring bots")
    require(all(sum(seat.get("bot") == name for seat in config["lineup"]) == 1 for name in NAMES),
            f"{path}: expected exactly one seat for each C++ sparring bot")
    for key, bot in config["bots"].items():
        require(bot["kind"] == "cpp", f"{key}: test requires the C++ artifact path")
        bot["path"] = str((path.parent / bot["path"]).resolve(strict=True))
    if args.max_frames is not None:
        config["maxFrames"] = args.max_frames
    config_path = args.out / f"{map_name}.json"
    config_path.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
    output = args.out / map_name
    command = (["dotnet", str(args.arena)] if args.arena.suffix.lower() == ".dll" else [str(args.arena)])
    command += ["run", "--config", str(config_path), "--engine", "vera", "--mode", "headless",
                "--timing", "lockstep", "--trace", "none", "--vera-host", str(args.vera),
                "--game", str(args.game), "--out", str(output)]
    if args.ranked:
        command += ["--ranked-cpp"]
    # Arena uses exit 2 for all-timeout development batches even when all
    # rounds have valid state hashes and sealed replays. Inspect the record.
    completed = subprocess.run(command, cwd=ROOT, check=False)
    if completed.returncode not in (0, 2):
        completed.check_returncode()
    results = [json.loads(line) for line in (output / "results.jsonl").read_text(encoding="utf-8").splitlines()
               if line.strip()]
    require(len(results) == 1, f"{map_name}: expected one round")
    result = results[0]
    require(result["status"] in {"finished", "timeout"} and result.get("stateHash") and
            not result.get("faults") and not result.get("timingFault"),
            f"{map_name}: invalid or forfeited round: {result['status']} ({result.get('reason')})")
    require(result.get("ranked") is args.ranked, f"{map_name}: mismatched ranking flag")
    manifest = json.loads((output / "manifest.json").read_text(encoding="utf-8"))
    expected_mode = "win-x64-ranked" if args.ranked else "development"
    require(manifest.get("cppMode") == expected_mode and manifest.get("ranked") is args.ranked,
            f"{map_name}: expected {expected_mode} in the run manifest")
    for name in NAMES:
        seats = [int(seat.removeprefix("p")) - 1 for seat, bot in result["bots"].items() if bot == name]
        require(len(seats) == 1, f"{map_name}: missing or duplicated result seat for {name}")
        seat = seats[0]
        orders = result["ordersByKind"][seat]
        buildings = result["seenBuildingTypes"][seat]
        worker_kinds = result.get("botWorkers") or []
        require(seat < len(worker_kinds) and worker_kinds[seat] == "cpp-appcontainer",
                f"{map_name}/{name}: not AppContainer")
        require(all(orders.get(k, 0) > 0 for k in ("deploy", "place", "produce")) and buildings,
                f"{map_name}/{name}: no complete opening: {orders}")
        require(any(orders.get(k, 0) > 0 for k in ("attack", "attack_move", "attack_move_target", "force_attack_target")),
                f"{map_name}/{name}: no engagement orders: {orders}")
        print(f"{map_name}/{name}: {result['ordersSent'][seat]} orders; {len(buildings)} building types", flush=True)
    subprocess.run([str(args.vera), "verify", "--replay", str(output / "replays/round-1.json"),
                    "--ra2-dir", str(args.game)], cwd=ROOT, check=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "stage", "game", "out"):
        parser.add_argument(f"--{key}", type=Path, required=True)
    parser.add_argument("--vera", type=Path, default=ROOT / "target/release/ra-arena-vera.exe")
    parser.add_argument("--map", choices=MAPS, help="default: run both maps")
    parser.add_argument("--max-frames", type=int, help="unranked development frame cap (use >=10000 for opening + combat)")
    parser.add_argument("--ranked", action="store_true", help="require MSVC-ranked validation; only after sandbox acceptance")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("this check validates only the Windows AppContainer path")
    if args.max_frames is not None and (args.ranked or args.max_frames <= 0):
        parser.error("--max-frames must be positive and cannot be combined with --ranked")
    try:
        for name in ("arena", "stage", "game", "vera"):
            setattr(args, name, getattr(args, name).resolve(strict=True))
        args.out = Path(os.path.abspath(args.out))
        args.out.mkdir(parents=True, exist_ok=False)
        for map_name in (args.map,) if args.map else MAPS:
            run_map(args, map_name)
    except (ValueError, KeyError, IndexError, OSError, subprocess.CalledProcessError) as exc:
        print(f"C++ sparring validation failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
