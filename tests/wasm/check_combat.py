"""Compare a tactical VERA victory under C++, MoonBit and both mixed seat orders.

Build tests/wasm/rally-cpp with tools/build-cpp-bot.py and pass that artifact as --cpp.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def run(arena, host, game, cpp, toolchain, report):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        stage = [sys.executable, ROOT / "tools/stage-moonbit.py", "--toolchain", toolchain,
                 "--source", ROOT / "tests/wasm/rally.mbt", "--out", work / "module"]
        moon = json.loads(subprocess.check_output(stage, cwd=ROOT, timeout=180))
        specs = dict(Moon=moon, Cpp=dict(kind="cpp", path=str(cpp)))
        evidence = []
        replays = []
        for seats in (("Cpp", "Cpp"), ("Moon", "Moon"), ("Moon", "Cpp"), ("Cpp", "Moon")):
            config = work / "match.json"
            # Seat names are included in engine state. Hold them fixed across runtimes.
            room = dict(map="XMP02T2.MAP", rules="tactical", unitCount=4, rally=[93, 106],
                        bots={f"Seat{i}": specs[name] for i, name in enumerate(seats)},
                        lineup=[dict(bot=f"Seat{i}", side=i, waypoint=i) for i in range(2)],
                        maxFrames=4500, intervalFrames=16, botMs=600, scenarioSeed=498121141)
            config.write_text(json.dumps(room), encoding="utf-8")
            output = work / "-".join(seats)
            proc = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                   "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "none"],
                                  cwd=ROOT, timeout=120)
            result = json.loads((output / "results.jsonl").read_bytes())
            manifest = json.loads((output / "manifest.json").read_bytes())
            assert proc.returncode == 0 and result["status"] == "finished" and not result["ranked"], result
            assert result["winner"] in ("p1", "p2") and result["reason"] == "VERA victory"
            assert result["faults"] is None and all(result["movementSeen"]) and all(result["visibleEnemies"])
            assert all(row.get("attack_march", 0) > 0 for row in result["ordersByKind"])
            assert result["botWorkers"] == [("cpp" if bot == "Cpp" else "wasmtime") + "-appcontainer" for bot in seats]
            assert manifest["botProtocolVersion"] == 2 and len(manifest["veraSubtreeCommit"]) == 40
            assert manifest["timing"]["botWallMs"] == 4000 and manifest["timing"]["botCpuMs"] == 600
            for i, name in enumerate(seats):
                bot = manifest["bots"][f"Seat{i}"]
                raw = ((cpp if name == "Cpp" else work / "module") / "build.json").read_bytes()
                receipt = json.loads(raw)
                assert bot["workerKind"] == result["botWorkers"][i]
                assert bot["receiptSha256"] == hashlib.sha256(raw).hexdigest()
                assert bot["sha256"] == receipt["binarySha256" if name == "Cpp" else "moduleSha256"]
                for field in ("sdkSha256", "definitionSha256", "sourceSha256", "toolchain"):
                    assert bot[field] == receipt[field], (name, field)
            trial = {k: result[k] for k in ("winner", "stateHash", "seed", "frames", "ordersByKind")}
            if evidence:
                assert trial == evidence[0]["outcome"], (seats, trial, evidence[0]["outcome"])
            evidence.append(dict(seats=seats, outcome=trial, bots=manifest["bots"], workers=result["botWorkers"],
                                 protocol=manifest["botProtocolVersion"], engine=manifest["veraSubtreeCommit"],
                                 timing=manifest["timing"], host=manifest["hostVersion"], mapSha256=manifest["mapSha256"],
                                 rulesHash=manifest["roundHashes"]["1"]["rulesHash"]))
            replays.append(output / "replays/round-1.json")
        Path(moon["path"]).unlink()
        baseline = None
        for replay in replays:
            data = json.loads(replay.read_bytes())
            ticks = data["ticks"]
            if baseline is None:
                baseline = ticks
            assert ticks == baseline, "commands or frame hashes differ between runtimes"
            scores = data["ending"]["terminal_score_snapshot"]["rows"]
            assert [r["survived"] for r in scores] == [trial["winner"] == seat for seat in ("p1", "p2")]
            assert sum(r["kills"] for r in scores) > 0
            assert ticks[-1]["arena_score_tail"] and ticks[-1]["tick"] == ticks[-2]["tick"]
            assert ticks[-1]["state_hash"] == int(trial["stateHash"], 16)
            line = subprocess.check_output([host, "verify", "--replay", replay, "--ra2-dir", game],
                                           cwd=work, timeout=120, text=True)
            frames = trial["frames"][0]
            assert len(ticks) == frames + 1  # terminal score adds a hash without advancing the clock
            assert f"verified hashes={len(ticks)} final_tick={frames} hash={trial['stateHash']}" in line, line
            print(line.strip(), flush=True)
        if report:
            with report.open("x", encoding="utf-8") as stream:
                json.dump(dict(version=1, suite="tactical", ranked=False, replayVerifiedWithoutModule=True,
                               cases=evidence), stream, indent=2)
                stream.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("arena", "host", "game", "cpp", "toolchain"):
        parser.add_argument("--" + field, type=Path, required=True)
    parser.add_argument("--report", type=Path, help="new JSON evidence file")
    args = vars(parser.parse_args())
    if not __debug__ or (args["report"] and args["report"].exists()):
        parser.error("requires assertions enabled and a new report path")
    run(**{k: v.resolve() if v else None for k, v in args.items()})
