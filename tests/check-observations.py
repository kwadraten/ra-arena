"""Run from repo root: python tests/check-observations.py --arena EXE --host EXE
--game runtime/yr --out runs/obs-test [--probe runtime/probe].
Uses VERA20K built-in AI opponents and a staged tests/protocol/visuals probe bot
(``python tools/build-cpp-bot.py --bot tests/protocol/visuals --out runtime/probe``).
Keep generated runs outside source control.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--probe", type=Path, default=None,
                        help="staged tests/protocol/visuals bot (default runtime/probe)")
    parser.add_argument("--intervals", type=int, nargs="+", default=[16])
    parser.add_argument("--frames", type=int, default=960)
    parser.add_argument("--modes", nargs="+", default=["none", "own"])
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--vision", choices=["00", "01", "10", "11"], default="10",
                        help="first bit shroud, second bit fogOfWar")
    parser.add_argument("--review", action="store_true")
    parser.add_argument("--battle", action="store_true", help="tactical game with starting forces")
    parser.add_argument("--fixed-budget", action="store_true",
                        help="scale botMs and maxOrdersPerStep with interval relative to 16")
    parser.add_argument("--realtime", action="store_true")
    parser.add_argument("--eight", choices=["ffa", "teams"])
    args = parser.parse_args()
    if args.eight and args.battle:
        parser.error("--eight uses the standard full game lineup")
    probe = (args.probe or Path("runtime/probe")).resolve()
    if not probe.is_dir():
        parser.error(f"probe bot is not staged: {probe}; build tests/protocol/visuals first")
    explicit_probe = args.probe is not None
    args.out.mkdir(parents=True)
    env = dict(os.environ, RA_ARENA_PROFILE="1", RA_ARENA_GAME_DIR=str(args.game.resolve()),
               RA_ARENA_VERA_HOST=str(args.host.resolve()))
    probe_spec = dict(kind="cpp", path=str(probe))
    for interval in args.intervals:
        expected = None
        for rep in range(args.repeat):
            for mode in args.modes[::1 if rep % 2 == 0 else -1]:
                dest = args.out / f"{interval}-{mode}-{rep}"
                cfg = dict(rules="full", map="XMP02T2.MAP", trace=mode, repeats=1,
                           shroud=args.vision[0] == "1", fogOfWar=args.vision[1] == "1",
                           intervalFrames=interval, maxFrames=args.frames, scenarioSeed=498121141,
                           superweapons=True, unitCount=0, startingCredits=10000,
                           bots={"probe": probe_spec}, traceBot="probe",
                           lineup=[dict(bot="probe", side=5, waypoint=0),
                                   dict(bot="native-brutal", side=0, waypoint=1)])
                if explicit_probe and not args.battle:
                    cfg["gameMode"] = "yr:battle"
                if args.eight:
                    sides = [0, 1, 2, 3, 4, 6, 7]
                    cfg.update(map="XMP32S8.MAP", botMs=600)
                    cfg["lineup"] = [
                        dict(bot="probe", side=5, waypoint=0),
                        *[dict(bot="native-brutal" if i % 2 else "native-medium",
                               side=sides[i], waypoint=i + 1) for i in range(7)],
                    ]
                    if args.eight == "teams":
                        cfg["teams"] = 2
                if args.fixed_budget:
                    cfg.update(botMs=max(1, 400 * interval // 16), maxOrdersPerStep=max(1, 128 * interval // 16))
                if args.battle:
                    cfg.update(rules="tactical", unitCount=10, superweapons=False, shortGame=False,
                               lineup=[dict(bot="probe", side=0, waypoint=0),
                                       dict(bot="probe", side=5, waypoint=1)])
                path = dest.with_suffix(".json")
                path.write_text(json.dumps(cfg), encoding="utf8")
                start = time.perf_counter()
                result = subprocess.run([args.arena, "run", "--config", path, "--out", dest,
                                         "--game", args.game, "--vera-host", args.host,
                                         "--timing", "realtime" if args.realtime else "lockstep",
                                         *(["--review"] if args.review else [])], env=env)
                elapsed = time.perf_counter() - start
                if result.returncode not in (0, 1, 2):
                    raise RuntimeError(result.returncode)
                if not (dest / "results.jsonl").stat().st_size:
                    raise RuntimeError(f"No result in {dest}")
                outcome = load(dest / "results.jsonl")
                assert outcome["status"] in ("finished", "timeout"), outcome["status"]
                assert not outcome.get("faults") and not outcome.get("timingFault"), outcome
                if args.review:
                    def review(*options):
                        return json.loads(subprocess.check_output(
                            [args.arena, "review", "--run", dest, "--round", "1", *options], env=env))
                    index = load(dest / "review/round-1/index.json")
                    assert index["version"] == 2 and index["eventsSha256"]
                    exact = review("--frame", "7", "--area", "0,0,1,1")
                    assert exact["frame"] == 7 and exact["projectiles"] == []
                    assert review("--time", "00:00")["frame"] == 0
                    events = review("--events", "--limit", "512")["events"]
                    stamps = [(e["frame"], e["sequence"]) for e in events]
                    assert stamps == sorted(set(stamps))
                    assert all(set(e["cause"]) == {"relation", "effect", "type"} for e in events)
                    if events:
                        e = events[0]
                        assert review("--events", "--category", e["category"], "--limit", "1")["events"] == [e]
                        assert review("--frame", str(e["frame"]))["frame"] == e["frame"]
                replay = load(dest / "replays/round-1.json")
                hashes = [x["state_hash"] for x in replay["ticks"]]
                assert hashes and (args.realtime or expected is None or hashes == expected), dest
                expected = hashes
                profile = load(dest / "pipeline-1.json")
                assert len(profile["bySeat"]) == sum(seat["bot"] == "probe" for seat in cfg["lineup"])
                assert all(not v["warnings"] for v in profile["bySeat"].values())
                if args.vision[0] == "0":
                    # Both human seats must receive the explored map on first dispatch.
                    assert all(v["max"] > 20000 for v in profile["bySeat"].values()), profile
                if mode == "own":
                    for trace in dest.glob("trace/*/*.jsonl"):
                        with trace.open(encoding="utf-8-sig") as steps:
                            for line in steps:
                                view = json.loads(line).get("observation")
                                if not view or "terrainStatus" not in view:
                                    continue
                                visible = {512 * row["y"] + row["x"] + i
                                           for row in view["exploredTerrain"]
                                           for i, sym in enumerate(row["cells"]) if "g" <= sym <= "r"}
                                samples = {512 * c["y"] + c["x"] for c in view["terrain"]}
                                extra = view.get("obstacles", [])
                                assert len(extra) % 2 == 0 and len(extra) <= 8192
                                keys = set(extra[::2])
                                assert len(keys) * 2 == len(extra) and not keys & samples
                                assert (keys | samples) <= visible, "terrain data outside current sight"
                                if not view["terrainStatus"] & 16:
                                    assert all("siteFlags" in c for c in view["terrain"])
                                for rule in view.get("matchInfo", {}).get("typeRules", []):
                                    assert len(rule["landCosts"]) == 12
                                    assert len(rule.get("foundation", [])) % 2 == 0
                if mode == "compact":
                    trace, = dest.glob("trace/*/*.jsonl")
                    records = list(map(json.loads, trace.read_text(encoding="utf8").splitlines()))
                    assert records[0]["traceVersion"] == 2 and records[-1]["replaySha256"]
                    assert records[-1]["sentSteps"] == len(records) - 2
                    assert all(len(r["counts"]) == 5 for r in records[1:-1])
                    assert all("observation" not in r and len(r["sha256"]) == 64 for r in records[1:-1])
                    rebuild = time.perf_counter()
                    subprocess.run([args.arena, "trace", "query", trace, "--offered", "--kind", "missing"],
                                   check=True, env=env)
                    print("batch rebuild seconds", round(time.perf_counter() - rebuild, 3))
                    if explicit_probe and not args.battle:
                        steps = records[1:-1]
                        assert steps[0]["format"] == "json" and steps[0].get("observationParts", 0) > 1
                        for prev, current in zip(steps, steps[1:]):
                            assert current["format"] == "json"
                            assert current["orderResults"][0] == dict(tick=prev["step"], index=0,
                                status="refused", reason="unknown_action")
                            if not args.realtime and len(current["orderResults"]) > 1:
                                # The only real order in this probe is self-deployment.
                                assert current["orderResults"][1] == dict(tick=prev["step"], index=1,
                                    status="submitted")
                        if args.realtime and interval <= 8:
                            assert steps[0].get("late") and steps[1]["step"] > 1
                        subprocess.run([args.arena, "trace", "rerun", trace, "--bot", str(probe), "--diff"],
                                       env=env, check=True)
                    # Tampering with only the trace must fail before returning that step.
                    records[1]["sha256"] = "0" * 64
                    bad = trace.with_name("bad-digest.jsonl")
                    bad.write_text("".join(json.dumps(r) + "\n" for r in records), encoding="utf8")
                    verify = subprocess.run([args.arena, "trace", "show", bad, "--step", "0", "--full"],
                                            env=env, capture_output=True)
                    assert verify.returncode and b"mismatch" in verify.stderr and not verify.stdout
                    bad.unlink()
                print(dest.name, round(elapsed, 3), profile["bySeat"],
                      sum(p.stat().st_size for p in dest.glob("trace/*/*.jsonl")), flush=True)


if __name__ == "__main__":
    main()
