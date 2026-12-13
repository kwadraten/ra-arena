"""Exercise opt-in offline review with a public C++/MoonBit self-test (Windows)."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from check_worker import ROOT


def run(arena, host, game, cpp, module):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        (work / "opening.wasm").write_bytes(module.read_bytes())
        config = work / "room.json"
        room = dict(map="XMP02T2.MAP", gameMode="yr:battle", rules="full", unitCount=0,
                    scenarioSeed=498121141, maxFrames=1408, intervalFrames=16, botMs=600, repeats=1,
                    bots=dict(Moon=dict(kind="wasm", path="opening.wasm"), Cpp=dict(kind="cpp", path=str(cpp))),
                    lineup=[dict(bot="Moon", side=0, waypoint=0), dict(bot="Cpp", side=3, waypoint=1)])

        def play(label, *extra, refuse=False):
            output = work / label
            config.write_text(json.dumps(room), encoding="utf-8")
            proc = subprocess.run([arena, "run", "--config", config, "--out", output,
                                   "--game", game, "--vera-host", host, "--bot-wall-ms", "4000",
                                   "--trace", "own", "--trace-bot", next(iter(room["bots"])), *extra],
                                  cwd=ROOT, capture_output=True, timeout=120)
            if refuse:
                assert proc.returncode != 0 and b"--review requires" in proc.stderr, proc.stderr
                return
            assert proc.returncode == 2, (proc.stderr[-900:], proc.stdout[-300:])
            result = json.loads((output / "results.jsonl").read_bytes())
            assert not result["ranked"] and result["status"] == "timeout" and not result["faults"]
            return output, result

        def read(path, *args, refuse=False):
            p = subprocess.run([arena, "review", "--round", "1", *args], cwd=path,
                               capture_output=True, timeout=30)
            if refuse:
                assert p.returncode and not p.stdout, p.stdout[:200]
                return
            assert not p.returncode, p.stderr
            return json.loads(p.stdout)

        out, trial = play("enabled", "--review")
        snap = read(out, "--time", "00:11")
        assert snap["frame"] == 450 and snap["requestedFrame"] == 495
        assert set(snap["players"]) == {"p1", "p2"}
        assert all(p["objects"] for p in snap["players"].values())
        assert all(len(o) == 6 for p in snap["players"].values() for o in p["objects"])
        assert read(out, "--time", "end")["frame"] == 1408
        area = read(out, "--time", "00:00", "--player", "p2", "--area", "0,0,1,1")
        assert list(area["players"]) == ["p2"] and not area["players"]["p2"]["objects"]
        assert [s["frame"] for s in read(out, "--charts")["samples"]] == [0, 1350, 1408]
        stats = read(out, "--stats")
        orders = read(out, "--orders", "--from", "00:00", "--to", "00:32")["orders"]
        assert all(o["status"] == "admitted" and o["issuedFrame"] + 1 == o["executeFrame"] for o in orders)
        assert len(orders) == sum(p["orders"] for p in stats["players"].values())
        assert all(isinstance(p["unitsKilled"], int) and isinstance(p["netInflows"], int)
                   for p in stats["players"].values())
        assert all(set(p) >= {"credits", "power", "production", "superweaponFrames"}
                   for p in snap["players"].values())
        assert all("id" not in o.get("actor", {}) for o in orders if o.get("actor"))
        assert snap["resources"], "expected mineable cells on XMP02T2"
        before = read(out, "--orders", "--from", "00:00", "--to", "00:10")
        after = read(out, "--orders", "--from", "00:10", "--to", "00:32")
        assert before["orders"] + after["orders"] == orders
        detached = work / "agent"
        shutil.copytree(out / "review", detached / "review")
        assert read(detached, "--stats") == stats
        assert read(detached, "--time", "00:11") == snap
        deploy = read(out, "--orders", "--from", "00:00", "--kind", "deploy", "--limit", "1")
        assert deploy["nextOffset"] == 1 and deploy["orders"][0]["player"] == "p1"
        assert read(out, "--orders", "--from", "00:00", "--kind", "deploy",
                    "--offset", "1")["orders"][0]["player"] == "p2"
        for args in [("--time", "00:40"), ("--time", "00:00", "--player", "p3"),
                     ("--stats", "--charts"), ("--orders", "--from", "00:02", "--to", "00:01")]:
            read(out, *args, refuse=True)
        print("Verified snapshot, charts, stats and", len(orders), "orders", flush=True)
        plain, baseline = play("plain")
        assert not (plain / "review").exists()
        read(plain, "--stats", refuse=True)
        assert baseline["stateHash"] == trial["stateHash"]
        def observations(path, result):
            return [row["observation"] for row in map(json.loads, (path / result["traceFiles"][0]).read_bytes().splitlines())
                    if row["type"] == "step"]
        assert observations(out, trial) == observations(plain, baseline)
        print("Identical state and live observations", trial["stateHash"], flush=True)
        room.pop("gameMode")
        room["scenarioSeed"] += 1
        legacy, _ = play("implicit", "--review")
        assert read(legacy, "--stats")["frames"] == 1408
        original = room.copy()
        room.pop("lineup")
        room.update(bots={"Cpp": original["bots"]["Cpp"]}, side=2, nativeAiSide=3, waypoints=[0,1])
        native, _ = play("native", "--review")
        ai = read(native, "--stats")["players"]["p2"]
        assert ai["orderCoverage"] == "unavailable" and "orders" not in ai
        assert read(native, "--time", "00:00", "--player", "p2")["players"]["p2"]["objects"]
        room = original
        play("ranked", "--ranked-cpp", "--review", refuse=True)
        room["bots"]["Cpp"]["hidden"] = True
        play("hidden", "--review", refuse=True)
        shutil.copyfile(legacy / "replays/round-1.json", out / "replays/round-1.json")
        read(out, "--charts", refuse=True)
        bundle = detached / "review/round-1"
        (bundle / "orders.jsonl").write_bytes(b"")
        read(detached, "--orders", "--from", "00:00", refuse=True)
        (bundle / "index.json").unlink()
        read(detached, "--stats", refuse=True)
        print("Implicit mode, ranked/hidden gates and damaged bundles passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "cpp", "module"):
        parser.add_argument("--" + key, required=True, type=Path)
    run(**{key: value.resolve() for key, value in vars(parser.parse_args()).items()})
