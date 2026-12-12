"""Windows unranked stock-mode checks. Supply the staged C++ SDK example and opening.wasm."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
FRAMES = 2400


def check_output(output, mode, expected, digest, start):
    result = json.loads((output / "results.jsonl").read_bytes())
    assert result["ranked"] is False and result["faults"] is None, result
    assert result["status"] == "timeout" and result["frames"] == [FRAMES] * 2
    assert result["waypoints"] == {"p1": start, "p2": 1 - start}
    assert result["botWorkers"] == ["wasmtime-appcontainer", "cpp-appcontainer"]
    assert expected in result["seenUnitTypes"][0]
    assert result["ordersByKind"][0]["move"] >= 1
    with (output / result["traceFiles"][0]).open(encoding="utf-8") as stream:
        assert json.loads(next(stream))["bot"]["sha256"] == digest
        revision = 0
        known = {}
        for line in stream:
            row = json.loads(line)
            if row["type"] != "step":
                continue
            info = row["observation"].get("matchInfo")
            if info:
                assert info.get("baseRevision") == (revision or None)
                revision += 1
                assert info["revision"] == revision and info["effectiveFrame"] == row["frame"]
                assert set(info["map"]) == {"width", "height", "theater", "coordinates"}
                assert info["mode"]["id"] == mode
                for rule in info["typeRules"]:
                    assert rule["code"] not in known
                    known[rule["code"]] = rule
            if row["frame"] == 0:
                assert known["MTNK"]["access"] == ("banned" if mode == "navalwar" else "allowed")
                assert known["ADOG"]["startingUnit"] == (mode == "duel")
            assert all(item["status"] == "admitted" for item in row["outcomes"] or [])
        assert revision > 1 and known["GAPOWR"]["price"] > 0
    return result["stateHash"]


def run(arena, host, game, cpp, module):
    data = module.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    print("opening", digest, flush=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        local = work / "opening.wasm"
        local.write_bytes(data)
        replays = []
        for mode, expected in [("battle", "E1"), ("duel", "ADOG"), ("navalwar", "GGI")]:
            for start in [0, 1]:
                output = work / f"{mode}-{start}"
                config = work / "config.json"
                config.write_text(json.dumps(dict(
                    map="XMP02T2.MAP", rules="full", gameMode=f"yr:{mode}", unitCount=0,
                    scenarioSeed=498121141, maxFrames=FRAMES, intervalFrames=16, botMs=600, repeats=1,
                    bots=dict(Moon=dict(kind="wasm", path=local.name), Cpp=dict(kind="cpp", path=str(cpp))),
                    lineup=[dict(bot="Moon", side=0, waypoint=start),
                            dict(bot="Cpp", side=3, waypoint=1-start)])), encoding="utf-8")
                run_result = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "own",
                                "--trace-bot", "Moon"], timeout=120, cwd=ROOT)
                # The CLI returns 2 for the intentional frame cap.
                assert run_result.returncode == 2
                state = check_output(output, mode, expected, digest, start)
                replays.append((output / "replays/round-1.json", state))
                print(mode, start, expected, state, flush=True)
        local.unlink()
        for replay, state in replays:
            assert not list(work.rglob("*.wasm"))
            report = subprocess.check_output([host, "verify", "--replay", replay, "--ra2-dir", game],
                                             cwd=work, timeout=120, text=True)
            assert f"verified hashes={FRAMES} final_tick={FRAMES} hash={state}" in report, report
            print(report.strip(), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arena", "host", "game", "cpp", "module"):
        parser.add_argument("--" + arg, required=True, type=Path)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
