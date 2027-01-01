#!/usr/bin/env python3
"""Run a trusted native NexGen vs Buro 1v1 with matching public map inputs.
Outputs stay in an external directory. Requires the stock RA Arena CLI and VERA.
Use only with local, reviewed builds. Native bots are not sandboxed."""

import argparse
import json
import os
import subprocess
import time
from pathlib import Path

from verify_result import check, check_score, digest, load, verify

ROOM = {
    "rules": "full",
    "unitCount": 0,
    "startingCredits": 10000,
    "crates": False,
    "mcvRedeploy": True,
    "shortGame": True,
    "superweapons": True,
    "shroud": True,
    "intervalFrames": 16,
    "maxFrames": 60000,
    "repeats": 1,
    "trace": "none",
}


def write(path, obj):
    with path.open("x") as f:
        json.dump(obj, f, ensure_ascii=False, indent=2)
        f.write("\n")


def parse_timed_args(parser):
    parser.add_argument(
        "--bot-ms", type=int,
        help="override the referee's CPU milliseconds per seat and decision (25..2000)",
    )
    parser.add_argument(
        "--bank", type=int,
        help="override the referee's per-seat reserve in seconds (0 disables on current referees)",
    )
    parser.add_argument(
        "--identity", action="store_true",
        help="request identity-v1 on referees that support own production job IDs",
    )
    args = parser.parse_args()
    if ((args.bot_ms is not None and not 25 <= args.bot_ms <= 2000)
            or (args.bank is not None and not 0 <= args.bank <= 3600)):
        parser.error("--bot-ms must be 25..2000 and --bank must be 0..3600")
    return args


def judge_result(row, limit):
    """A forfeit is a verdict, even if the engine did not finish."""
    check(not row["timingFault"], "platform timing fault, see match/results.jsonl")
    frames = row["frames"]
    check(len(frames) == 2 and len(set(frames)) == 1, "incomplete seats")
    status = row["status"]
    if status == "forfeit":
        faults = row["faults"] or {}
        winner = row["winner"]
        check(
            winner in ("p1", "p2", None)
            and set(faults) == ({"p1", "p2"} - {winner})
            and all(faults.values()),
            "ambiguous forfeit",
        )
    else:
        check(
            status in ("finished", "draw", "timeout") and not row["faults"] and row["stateHash"]
            and (status != "timeout" or frames[0] == limit),
            "no complete engine result, see match/results.jsonl",
        )
    return status


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for arg in ("root", "nexgen", "buro", "maps", "out"):
        ap.add_argument("--" + arg, type=Path, required=True)
    ap.add_argument("--game-dir", type=Path, help="YURI/ beside nexgen-arena by default")
    ap.add_argument("--board", default="TOUROFEGYPT.MAP")
    ap.add_argument("--mode", default="yr:battle")
    ap.add_argument(
        "--spawns", nargs=2, type=int, default=[1, 4], help="P1 and P2 public waypoints"
    )
    ap.add_argument("--flip", action="store_true", help="put NexGen in P2 instead of P1")
    ap.add_argument("--country", type=int, choices=range(10), default=8)
    ap.add_argument("--rival-country", type=int, choices=range(10))
    ap.add_argument("--seed", type=int, default=314159)
    ap.add_argument("--max-frames", type=int, default=60000)
    ap.add_argument(
        "--no-map", action="store_true", help="control: both seats without optional snapshot"
    )
    ap.add_argument("--roster", action="store_true", help="save public seat IDs for audit_view.py")
    ap.add_argument("--diagnostics", action="store_true", help="record NexGen action decisions")
    ap.add_argument(
        "--review", action="store_true", help="export offline snapshots during replay check"
    )
    ap.add_argument("--books", choices=["normal", "hard", "hard-legal"], default="normal")
    a = parse_timed_args(ap)
    start = time.monotonic()
    out = a.out.resolve()
    root = a.root.resolve()
    out.mkdir(parents=True, exist_ok=False)
    judge = root / "dotnet/Arena/bin/Release/net8.0/RaArena"
    host = root / "target/release/ra-arena-vera"
    game = root / "runtime/yr"
    room = ROOM | {
        "maxFrames": a.max_frames,
        "map": a.board,
        "gameMode": a.mode,
        "scenarioSeed": a.seed,
    }
    if a.bot_ms is not None:
        room["botMs"] = a.bot_ms
    atlas = a.maps.resolve() / (a.board.upper() + ".atlas.json")
    tiles = a.maps.resolve() / (a.board.upper() + ".terrain.json")
    bot_game = a.game_dir.resolve() if a.game_dir else a.nexgen.resolve().parent / "YURI"
    for base in ["rulesmd.ini", "artmd.ini"]:
        check(
            digest(bot_game.parent / "data" / base) == digest(root / "ini" / base),
            "different rules/art",
        )
    static = load(atlas)
    key = static["source"] + "-" + static["rules"]
    check(static["rules"] == digest(root / "ini/rulesmd.ini"), "rules digest")
    check(
        set(map(str, a.spawns)) <= set(static["starts"]) and len(set(a.spawns)) == 2,
        "bad waypoints",
    )
    shared = [] if a.no_map else ["--atlas", str(atlas), key, "--terrain", str(tiles)]
    nargv = ["--seed", str(a.seed), "--books", a.books] + shared
    if a.identity:
        nargv.append("--identity")
    if a.game_dir:
        nargv += ["--game-dir", str(a.game_dir.resolve())]
    if a.roster:
        nargv += ["--roster", str(out / "roster.jsonl")]
    if a.diagnostics:
        nargv += ["--trace", str(out / "decisions.jsonl")]
    bargv = [
        "--rules",
        str(root / "ini/rulesmd.ini"),
        "--art",
        str(root / "ini/artmd.ini"),
        "--match-info",
    ] + shared
    room["bots"] = {
        "NexGen": {"kind": "exe", "path": str(a.nexgen.resolve()), "args": nargv},
        "Buro": {"kind": "exe", "path": str(a.buro.resolve()), "args": bargv},
    }
    sides = {"NexGen": a.country, "Buro": a.country if a.rival_country is None else a.rival_country}
    players = ["Buro", "NexGen"] if a.flip else ["NexGen", "Buro"]
    room["lineup"] = [
        {"bot": k, "side": sides[k], "waypoint": wp} for k, wp in zip(players, a.spawns)
    ]
    path = out / "match"
    write(out / "config.json", room)
    env = dict(os.environ, RAYON_NUM_THREADS="1", DOTNET_PROCESSOR_COUNT="2")
    extra = ["--bot-cpu-bank", str(a.bank)] if a.bank is not None else []
    with (out / "runner.log").open("x") as log:
        p = subprocess.run(
            [
                judge,
                "run",
                "--config",
                out / "config.json",
                "--out",
                path,
                "--game",
                game,
                "--vera-host",
                host,
                "--allow-exe-bots",
                *extra,
            ],
            stdout=log,
            stderr=subprocess.STDOUT,
            env=env,
            cwd=root,
            check=False,
        )
    check(
        p.returncode in (0, 2) and (path / "results.jsonl").exists(),
        f"judge failed {p.returncode}, see {out}/runner.log",
    )
    r = load(path / "results.jsonl")
    print(
        out.name,
        r["status"],
        r["frames"],
        r.get("winner"),
        r["faults"],
        r["timingFault"],
        flush=True,
    )
    status = judge_result(r, room["maxFrames"])
    eng = load(path / "engine/round-1.json")
    m = load(path / "manifest.json")
    check(
        all(m["settings"][k] == room[k] for k in ROOM)
        and all(
            eng[k] == room[k]
            for k in (
                "maxFrames",
                "intervalFrames",
                "unitCount",
                "startingCredits",
                "rules",
                "mcvRedeploy",
                "shortGame",
                "superweapons",
            )
        ),
        "effective options",
    )
    check(
        eng["seed"] == a.seed == r["seed"]
        and eng["map"] == a.board
        and m["selectedMode"]["id"] == a.mode
        and m["timing"]["mode"] == "lockstep"
        and not m["timing"]["noCpuLimit"]
        and m["timing"]["botCpuMs"] == m["settings"]["botMs"]
        and (a.bot_ms is None or m["timing"]["botCpuMs"] == a.bot_ms)
        and (a.bank is None or m["timing"]["botCpuBankSeconds"] == (a.bank or None))
        and m["forcedOptions"]["shroud"]
        and not m["forcedOptions"]["crates"]
        and not m["forcedOptions"]["fogOfWar"]
        and m["forcedOptions"]["bases"],
        "wrong room",
    )
    check(eng["mapSha256"] == static["source"] == m["mapSha256"], "map digest")
    for i, k in enumerate(players):
        seat = eng["seats"][i]
        check(
            seat["name"] == r["bots"][f"p{i + 1}"] == k
            and seat["side"] == sides[k]
            and seat["startWaypoint"] == a.spawns[i]
            and m["bots"][k]["sha256"] == digest(Path(room["bots"][k]["path"])),
            "lineup or build mismatch",
        )
    replay = path / "replays/round-1.json"
    result = None
    if status != "forfeit":
        result = verify(
            root,
            path / "engine/round-1.json",
            replay,
            review=out / "review.jsonl" if a.review else None,
            log=out / "verify.log",
        )
        check(
            result["frames"] == r["frames"][0]
            and result["hash"] == r["stateHash"].lower()
            and result["winners"] == (r.get("winners") or ([r["winner"]] if r["winner"] else [])),
            "VERA disagrees with the match result",
        )
    files = (
        sorted(bot_game.glob("*.xlsx"))
        + sorted(bot_game.glob("*.ini"))
        + sorted((bot_game.parent / "bot/ai/combat").glob("*.so"))
    )
    policy = {
        str(p.relative_to(bot_game.parent)): digest(p)
        for p in files
        if a.books != "normal" or "_Hard" not in p.name
    }
    score = {
        "books": a.books,
        "seed": a.seed,
        "bank_seconds": m["timing"]["botCpuBankSeconds"] or 0,
        "per_step_ms": m["timing"]["botCpuMs"],
        "timing": m["timing"],
        "identity_requested": a.identity,
        "map": a.board,
        "mode": a.mode,
        "lineup": room["lineup"],
        "shroud": True,
        "static": not a.no_map,
        "duration": round(time.monotonic() - start, 2),
        "winner": r["bots"].get(r["winner"]),
        "status": status,
        "faults": r["faults"],
        "frames": r["frames"][0],
        "checked": result["checked"] if result else 0,
        "hash": result["hash"] if result else None,
        "rules_hash": result["rules_hash"] if result else None,
        "policy": policy,
        "replay_sha256": digest(replay) if result else None,
        "builds": {k: m["bots"][k]["sha256"] for k in players},
        "inputs": {
            "atlas": digest(atlas),
            "tiles": digest(tiles),
            "host": digest(host),
            "judge": digest(judge.with_suffix(".dll")),
        },
        "actions": dict(zip(players, r["ordersByKind"])),
        "scores": dict(zip(players, r.get("endgameScores") or [])),
    }
    if result is None:
        write(out / "forfeit.json", score)
        print(out.name, "forfeit", r["faults"], "winner", score["winner"], flush=True)
        return
    check_score(score, result, eng, replay)
    write(out / "score.json", score)
    print(out.name, score["winner"], "verified", result["checked"], result["hash"], flush=True)


if __name__ == "__main__":
    main()
