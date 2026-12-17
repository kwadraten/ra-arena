#!/usr/bin/env python3
"""Check staged C++ sparring in eight-seat games or duels against native AI.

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
ALL_NAMES = ("themelios", "stardust", "iron", "turtle")
MAPS = ("plot", "plot-ore")
DUEL_MAPS = (*MAPS, "b2", "ice", "hail-mary", "egypt", "dune")
NATIVE_AI = {"native-easy": "easy", "native-medium": "normal", "native-brutal": "hard"}


def require(yes: bool, reason: str) -> None:
    if not yes:
        raise ValueError(reason)


def targeted_attacks(replay: Path) -> int:
    accepted = 0
    for tick in json.loads(replay.read_bytes())["ticks"]:
        for command in tick["commands"]:
            payload = command["payload"]
            if command["owner"] != 0 or not isinstance(payload, dict):
                continue
            if ("Attack" in payload or "ForceAttack" in payload or
                    payload.get("AttackMove", {}).get("target") is not None):
                accepted += 1
    return accepted


def staged_config(args: argparse.Namespace, map_name: str, names: tuple[str, ...] = NAMES) -> dict:
    preset = f"all-sparring-{map_name}" if args.all_sparring else map_name
    path = args.stage / f"{preset}.json"
    config = json.loads(path.read_text(encoding="utf-8"))
    lineup = [seat.get("bot") for seat in config.get("lineup", [])]
    require(config.get("map") == map_name and len(lineup) == 8,
            f"{path} is not an eight-seat {map_name} configuration")
    require(set(config.get("bots", {})) == set(NAMES), f"{path}: expected all three C++ sparring bots")
    if args.all_sparring:
        require(set(lineup) == set(NAMES), f"{path}: expected eight C++ seats across all three sparring bots")
    else:
        require(all(lineup.count(name) == 1 for name in NAMES) and set(lineup) <= {*NAMES, *NATIVE_AI},
                f"{path}: expected one seat per C++ sparring bot and five native AI seats")
    config["bots"] = {name: config["bots"][name] for name in names}
    for key, bot in config["bots"].items():
        require(bot["kind"] == "cpp", f"{key}: test requires the C++ artifact path")
        bot["path"] = str((path.parent / bot["path"]).resolve(strict=True))
    return config


def run_duel(args: argparse.Namespace, map_name: str, name: str) -> None:
    config = staged_config(args, "plot-ore", (name,))
    config["map"] = map_name
    config.pop("rally", None)  # use the same catalog defaults as a normal queue
    config["lineup"] = [{"bot": name, "side": 6 if name == "iron" else 0},
                       {"bot": args.native_ai, "side": 3}]
    config["scenarioSeed"] = config["seed"]
    config["intervalFrames"] = 32
    config["shortGame"] = True
    run_match(args, f"{map_name}-{name}", config, (name,), native=args.native_ai)


def run_match(args: argparse.Namespace, label: str, config: dict, names: tuple[str, ...],
              *, native: str | None = None) -> None:
    if args.max_frames is not None:
        config["maxFrames"] = args.max_frames
    config_path = args.out / f"{label}.json"
    config_path.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
    output = args.out / label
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
    require(len(results) == 1, f"{label}: expected one round")
    result = results[0]
    replay = output / "replays/round-1.json"
    require(result["status"] in {"finished", "timeout"} and result.get("stateHash") and
            not result.get("faults") and not result.get("timingFault"),
            f"{label}: invalid or forfeited round: {result['status']} ({result.get('reason')})")
    require(result.get("ranked") is args.ranked, f"{label}: mismatched ranking flag")
    manifest = json.loads((output / "manifest.json").read_text(encoding="utf-8"))
    ranked_mode = "win-x64-ranked" if os.name == "nt" else "linux-x64-ranked"
    expected_mode = ranked_mode if args.ranked else "development"
    require(manifest.get("cppMode") == expected_mode and manifest.get("ranked") is args.ranked,
            f"{label}: expected {expected_mode} in the run manifest")
    expected_seats = {f"p{i}": seat["bot"] for i, seat in enumerate(config["lineup"], 1)}
    require(result["bots"] == expected_seats, f"{label}: result lineup differs from the configured lineup")
    if len(expected_seats) == 8:
        require(set(result["waypoints"].values()) == set(range(8)), f"{label}: expected all eight starts")
    if native:
        proof = result.get("nativeAiProof") or {}
        require(proof.get("nonPassiveHouses") == 2 and
                proof.get("difficulty") == NATIVE_AI[native] and proof.get("human") is False and
                proof.get("commandDriven") is False, f"{label}: opponent is not the requested native AI: {proof}")
    elif args.all_sparring:
        require(result.get("nativeAiProof") is None, f"{label}: unexpected native AI opponent")
    for seat, name in enumerate(expected_seats.values()):
        if name not in names:
            continue
        player = f"{label}/p{seat + 1} {name}"
        orders = result["ordersByKind"][seat]
        buildings = result["seenBuildingTypes"][seat]
        worker_kinds = result.get("botWorkers") or []
        expected_worker = "cpp-appcontainer" if os.name == "nt" else "cpp-cgroup"
        require(seat < len(worker_kinds) and worker_kinds[seat] == expected_worker,
                f"{player}: expected {expected_worker}, got {worker_kinds[seat] if seat < len(worker_kinds) else None}")
        require(all(orders.get(k, 0) > 0 for k in ("deploy", "place", "produce")) and buildings,
                f"{player}: no complete opening: {orders}")
        attacks = ("attack", "attack_move_target", "force_attack_target")
        combat = sum(orders.get(kind, 0) for kind in attacks)
        if native:
            contacts = result["visibleEnemies"][seat]
            require(contacts > 0 and combat > 0 and targeted_attacks(replay) > 0,
                    f"{player}: no accepted attack on a visible opponent: {orders}")
            print(f"{label}: {result['status']}, winner={result.get('winner')}, {combat} targeted combat orders sent, "
                  f"{contacts} visible hostiles", flush=True)
        else:
            require(combat or orders.get("attack_move", 0), f"{player}: no engagement orders: {orders}")
            print(f"{player}: {result['ordersSent'][seat]} orders; {len(buildings)} building types", flush=True)
    subprocess.run([str(args.vera), "verify", "--replay", str(replay),
                    "--ra2-dir", str(args.game)], cwd=ROOT, check=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "stage", "game", "out"):
        parser.add_argument(f"--{key}", type=Path, required=True)
    default_vera = ROOT / ("target/release/ra-arena-vera.exe" if os.name == "nt" else "target/release/ra-arena-vera")
    parser.add_argument("--vera", type=Path, default=default_vera)
    parser.add_argument("--map", choices=DUEL_MAPS, help="default: plot and plot-ore")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--native-duels", action="store_true", help="run each staged bot in a 1v1 against native AI")
    mode.add_argument("--all-sparring", action="store_true", help="run eight C++ sparring seats without native AI")
    parser.add_argument("--native-ai", choices=NATIVE_AI, default="native-brutal", help="opponent for native duels")
    parser.add_argument("--bot", choices=NAMES, help="limit native duels to one bot")
    parser.add_argument("--max-frames", type=int, help="unranked development frame cap (use >=10000 for opening + combat)")
    parser.add_argument("--ranked", action="store_true", help="require pinned-toolchain ranked validation; only after sandbox acceptance")
    args = parser.parse_args()
    if os.name != "nt" and not sys.platform.startswith("linux"):
        parser.error("this check validates only Linux x64 (cgroups) or Windows x64 (AppContainer) isolation")
    if args.max_frames is not None and (args.ranked or args.max_frames <= 0):
        parser.error("--max-frames must be positive and cannot be combined with --ranked")
    if not args.native_duels and (args.bot or args.map in {"b2", "ice", "hail-mary", "egypt", "dune"}):
        parser.error("--bot and 1v1 retail maps require --native-duels")
    try:
        for name in ("arena", "stage", "game", "vera"):
            setattr(args, name, getattr(args, name).resolve(strict=True))
        args.out = Path(os.path.abspath(args.out))
        args.out.mkdir(parents=True, exist_ok=False)
        for map_name in (args.map,) if args.map else MAPS:
            if args.native_duels:
                for name in (args.bot,) if args.bot else NAMES:
                    run_duel(args, map_name, name)
            else:
                run_match(args, map_name, staged_config(args, map_name), NAMES)
    except (ValueError, KeyError, IndexError, OSError, subprocess.CalledProcessError) as exc:
        print(f"C++ sparring validation failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
