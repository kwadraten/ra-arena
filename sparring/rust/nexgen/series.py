#!/usr/bin/env python3
"""Play the same two frozen builds, once per side and start. No silent retries."""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

from duel import parse_timed_args
from verify_result import check, digest, load

# Interleave coalitions while putting both spawns of a country in the batch.
ORDER = (8, 2, 9, 0, 6, 1, 5, 3, 7, 4)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("root", "maps", "nexgen", "buro", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--board", default="XMP32S8.MAP")
    parser.add_argument("--spawns", nargs=2, type=int, default=[0, 6])
    parser.add_argument("--mode", default="yr:battle")
    parser.add_argument("--seed", type=int, default=314159)
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("--books", choices=["normal", "hard", "hard-legal"], default="normal")
    parser.add_argument("--countries", nargs="+", type=int, choices=range(10), default=ORDER)
    parser.add_argument(
        "--roster", action="store_true", help="save public roster for selected games"
    )
    a = parse_timed_args(parser)
    check(len(set(a.countries)) == len(a.countries) and a.jobs > 0, "invalid countries or jobs")
    root = a.out.resolve()
    root.mkdir(parents=True, exist_ok=False)
    builds = {"NexGen": digest(a.nexgen), "Buro": digest(a.buro)}
    duel = Path(__file__).resolve().parent / "duel.py"
    fixed = [
        sys.executable,
        "-B",
        str(duel),
        "--root",
        a.root.resolve(),
        "--nexgen",
        a.nexgen.resolve(),
        "--buro",
        a.buro.resolve(),
        "--maps",
        a.maps.resolve(),
        "--board",
        a.board,
        "--spawns",
        *map(str, a.spawns),
        "--mode",
        a.mode,
        "--seed",
        str(a.seed),
        "--books",
        a.books,
        "--diagnostics",
        "--review",
    ]
    if a.bot_ms is not None:
        fixed.extend(["--bot-ms", str(a.bot_ms)])
    if a.bank is not None:
        fixed.extend(["--bank", str(a.bank)])
    if a.identity:
        fixed.append("--identity")
    if a.roster:
        fixed.append("--roster")

    def game(country, flip):
        name = f"side{country:02}-p{1 + flip}"
        dest = root / name
        with (root / (name + ".log")).open("x") as capture:
            proc = subprocess.run(
                [*fixed, "--out", dest, "--country", str(country), *(["--flip"] if flip else [])],
                check=False,
                stdout=capture,
                stderr=subprocess.STDOUT,
            )
        check(proc.returncode == 0, "failed or invalid duel: " + name)
        verdict = dest / "forfeit.json"
        item = load(verdict if verdict.is_file() else dest / "score.json")
        check(
            item["builds"] == builds
            and item["books"] == a.books
            and (a.bot_ms is None or item["per_step_ms"] == a.bot_ms)
            and (a.bank is None or item["bank_seconds"] == a.bank)
            and item["identity_requested"] == a.identity
            and item["map"] == a.board
            and all(s["side"] == country for s in item["lineup"])
            and item["lineup"][flip]["bot"] == "NexGen"
            and [s["waypoint"] for s in item["lineup"]] == a.spawns,
            "mixed settings: " + name,
        )
        return {
            k: item[k]
            for k in (
                "status",
                "faults",
                "timing",
                "identity_requested",
                "per_step_ms",
                "bank_seconds",
                "winner",
                "frames",
                "checked",
                "hash",
                "replay_sha256",
                "inputs",
                "policy",
                "rules_hash",
            )
        }

    tasks = [(c, flip) for flip in (0, 1) for c in a.countries]
    done = {}
    issues = {}
    with ThreadPoolExecutor(max_workers=a.jobs) as pool:
        pending = {pool.submit(game, c, f): f"side{c:02}-p{1 + f}" for c, f in tasks}
        with (root / "progress.jsonl").open("x") as log:
            for future in as_completed(pending):
                key = pending[future]
                try:
                    result = future.result()
                    done[key] = result
                    line = [
                        key,
                        result["winner"],
                        result["status"],
                        result["frames"],
                        result["hash"],
                    ]
                except (OSError, ValueError, KeyError, subprocess.SubprocessError) as e:
                    issues[key] = str(e)
                    line = [key, "invalid", str(e)]
                print(json.dumps(line), file=log, flush=True)
                print(len(done) + len(issues), "/", len(tasks), *line, flush=True)
    if done:
        sample = next(iter(done.values()))
        for k in ("policy", "inputs", "timing"):
            check(all(x[k] == sample[k] for x in done.values()), "mixed " + k)
        hashes = {x["rules_hash"] for x in done.values() if x["status"] != "forfeit"}
        check(len(hashes) <= 1 and None not in hashes, "mixed or missing rules hash")
    (root / "summary.json").write_text(
        json.dumps({"builds": builds, "games": done, "errors": issues}, sort_keys=True, indent=2)
        + "\n"
    )
    check(not issues and len(done) == len(tasks), "see progress.jsonl for excluded duels")


if __name__ == "__main__":
    main()
