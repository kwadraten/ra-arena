"""Compare both seats' private observations as a distant enemy changes its opening."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from check_worker import ROOT, CASES


def play(work, arena, host, game, cpp, viewer, kind, hidden):
    output = work / f"seat{viewer}-{kind}-{hidden}"
    config = work / "room.json"
    name = f"Seat{viewer}"
    bots = {name: dict(kind=kind, path=str(cpp) if kind == "cpp" else "minimal.wasm"),
            f"Seat{1-viewer}": dict(kind="wasm", path=f"{hidden}.wasm")}
    room = dict(map="XMP02T2.MAP", gameMode="yr:battle", rules="full", unitCount=0,
                maxFrames=128, intervalFrames=16, scenarioSeed=498121141, botMs=600, repeats=1,
                bots=bots, lineup=[dict(bot=f"Seat{i}", side=0, waypoint=i) for i in range(2)])
    config.write_text(json.dumps(room), encoding="utf-8")
    proc = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                           "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "own",
                           "--trace-bot", name], cwd=ROOT, timeout=90, capture_output=True)
    assert proc.returncode == 2, (proc.stderr[-500:], proc.stdout[-500:])
    row = json.loads((output / "results.jsonl").read_bytes())
    assert not row["ranked"] and row["status"] == "timeout" and not row["faults"], row
    for seat in range(2):
        deploy = seat == viewer or hidden == "deploy"
        assert row["ordersByKind"][seat].get("deploy", 0) == int(deploy)
        assert ("GACNST" in row["seenBuildingTypes"][seat]) == deploy
    steps = []
    revision = 0
    for line in (output / row["traceFiles"][0]).read_bytes().splitlines():
        step = json.loads(line)
        if step["type"] != "step":
            continue
        raw = line.split(b'"observation":', 1)[1].split(b',"observationBytes":', 1)[0]
        assert len(raw) == step["observationBytes"]
        assert not step["observation"]["enemies"] and not step.get("incomplete")
        info = step["observation"].get("matchInfo")
        if info:
            assert info.get("baseRevision") == (revision or None)
            revision += 1
            assert info["revision"] == revision and info["effectiveFrame"] == step["frame"]
        reply = step["reply"]
        if reply == "wait":
            reply = []
        receipts = [(r.get("status"), r.get("reason")) for r in step["outcomes"]]
        steps.append((step["frame"], raw, step.get("observationParts"), reply, receipts))
    assert [s[0] for s in steps] == list(range(0, 128, 16)) and 1 < revision < len(steps)
    assert steps[0][4] == [("admitted", None)], steps[0][4]
    return row["stateHash"], steps


def run(arena, host, game, cpp, module):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        (work / "idle.wasm").write_bytes(CASES["idle"][0])
        for name in ("minimal", "deploy"):
            (work / f"{name}.wasm").write_bytes(module.read_bytes())
        for viewer in range(2):
            baseline = None
            hashes = {}
            for kind in ("cpp", "wasm"):
                for hidden in ("idle", "deploy"):
                    digest, steps = play(work, arena, host, game, cpp, viewer, kind, hidden)
                    assert hashes.setdefault(hidden, digest) == digest
                    if baseline is None:
                        baseline = steps
                    assert steps == baseline, (viewer, kind, hidden, next(a[0] for a, b in zip(steps, baseline) if a != b))
            assert len(set(hashes.values())) == 2
            print(f"Seat {viewer}: identical observations across both opponents and runtimes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "cpp", "module"):
        parser.add_argument("--" + key, required=True, type=Path)
    run(**{key: value.resolve() for key, value in vars(parser.parse_args()).items()})
