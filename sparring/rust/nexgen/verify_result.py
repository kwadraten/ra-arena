#!/usr/bin/env python3
"""Verify a local duel or a portable result directory with VERA. No bot needed."""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import hashlib
import json
import os
import re
import subprocess
from pathlib import Path


def load(path):
    return json.loads(path.read_bytes())


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def check(ok, message):
    if not ok:
        raise ValueError(message)


def verify(root, engine, replay, *, review=None, log=None):
    """Return only facts from the native replay and its independently re-simulated final state."""
    cfg = load(engine)
    host = root / "target/release/ra-arena-vera"
    command = [
        host,
        "verify",
        "--config",
        engine,
        "--ra2-dir",
        root / "runtime/yr",
        "--replay",
        replay,
    ]
    if review:
        command.extend(["--review-snapshots", review])
    proc = subprocess.run(
        command,
        cwd=root,
        check=False,
        env=dict(os.environ, RAYON_NUM_THREADS="1"),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    if log:
        log.write_text(proc.stdout)
    stat = re.search(
        r"^verified hashes=(\d+) final_tick=(\d+) hash=([0-9a-fA-F]+)$", proc.stdout, re.MULTILINE
    )
    stock = re.search(r"^verified stock (.+)$", proc.stdout, re.MULTILINE)
    check(
        proc.returncode == 0 and stat and stock,
        f"VERA replay verification failed: {proc.stdout[-400:]}",
    )
    hashes, at, final_hash = stat.groups()
    data = load(replay)
    g = json.loads(stock.group(1))
    header = data["header"]
    check(
        int(hashes) == len(data["ticks"]) >= int(at)
        and g["mapSha256"] == cfg["mapSha256"]
        and header["seed"] == cfg["seed"]
        and header["map_name"].upper() == cfg["map"].upper()
        and g["rulesHash"] == f"{header['rules_hash']:016x}",
        "replay header mismatch",
    )
    return {
        "checked": int(hashes),
        "frames": int(at),
        "hash": final_hash.lower(),
        "winners": g["winners"],
        "status": g["status"],
        "rules_hash": g["rulesHash"],
    }


def check_score(score, result, cfg, replay):
    line = [
        {"bot": s["name"], "side": s["side"], "waypoint": s["startWaypoint"]} for s in cfg["seats"]
    ]
    winners = [f"p{i + 1}" for i, s in enumerate(line) if s["bot"] == score["winner"]]
    check(score["winner"] is None or len(winners) == 1, "unknown winner")
    check(
        score["replay_sha256"] == digest(replay)
        and score["seed"] == cfg["seed"]
        and score["map"] == cfg["map"]
        and score["lineup"] == line,
        "config or replay changed",
    )
    check(
        all(result[k] == score[k] for k in ("frames", "hash", "checked"))
        and result["winners"] == winners
        and result["status"] == ("finished" if score["status"] == "draw" else score["status"]),
        "score differs from verified replay",
    )


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument(
        "--root", type=Path, required=True, help="RA Arena checkout with VERA and runtime/yr"
    )
    ap.add_argument("results", type=Path, nargs="+", help="directories containing score.json")
    args = ap.parse_args()
    for path in args.results:
        # Accept the portable layout and the original referee output.
        path = path.resolve()
        score = load(path / "score.json")
        if (path / "engine.json").exists():
            engine = path / "engine.json"
            replay = path / "replay.json"
        else:
            engine = path / "match/engine/round-1.json"
            replay = path / "match/replays/round-1.json"
        result = verify(args.root.resolve(), engine, replay)
        check_score(score, result, load(engine), replay)
        print(path.name, score["winner"], "verified", result["checked"], result["hash"], flush=True)


if __name__ == "__main__":
    main()
