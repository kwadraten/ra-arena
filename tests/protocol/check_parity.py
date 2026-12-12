"""Run both SDKs over one synthetic stream. Requires clang++, MoonBit and a release worker."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def observations(repeats):
    battle, _, naval, custom = json.loads((HERE / "modes.json").read_bytes())
    info = battle["matchInfo"]
    dog = next(t for t in info["typeRules"] if t["code"] == "ADOG")
    tank = next(t for t in info["typeRules"] if t["code"] == "MTNK")
    opening = dict(info, typeRules=[tank])
    delta = dict(info, typeRules=[dog], revision=2, baseRevision=1,
                 currentOptions=dict(info["currentOptions"], mcvRedeploy=True))
    restored = dict(opening, revision=4, currentOptions=delta["currentOptions"])
    tile = dict(x=12, y=9, kind=5, gems=True, object="TREE", overlay="BRIDGE")
    contact = dict(id="e1", health=55, x=12, y=9, category="vehicle", type="MTNK")
    # Expected move coordinates independently encode rules/contact and terrain/sight.
    # A stale sample on the dark frame must be ignored. Unknown sight can still
    # accompany a live sample on transports without an exploration grid.
    cases = [
        (opening, "i", [tile], [contact], (289, 507)),
        (None, "2", [tile], [], (33, 5)),
        (delta, "2", [], [], (178, 133)),
        (None, "i", [tile], [contact], (434, 379)),
        (restored, "i", [], [], (52, 131)),
        (naval["matchInfo"], None, [tile], [], (201, 504)),
        (custom["matchInfo"], "f", [], [], (1, 128)),
    ]
    for tick, (update, symbol, samples, enemies, expected) in enumerate(cases):
        v = dict(battle, tick=tick, frame=tick * 16, terrain=samples, enemies=enemies, actions=[],
                 units=[dict(battle["units"][0], health=60, capabilities=["move"])],
                 economy=dict(battle["economy"], credits=repeats))
        if symbol is not None:
            v["exploredTerrain"] = [dict(x=12, y=9, cells=symbol)]
        if update:
            v["matchInfo"] = dict(update, effectiveFrame=v["frame"])
        else:
            del v["matchInfo"]
        yield v, dict(type="act", tick=tick, actionIds=[f"r:{tick}:move:u1:{expected[0]}:{expected[1]}"])


def run(cmd, data, expected, cwd):
    result = subprocess.run(cmd, input=data, capture_output=True, timeout=20, cwd=cwd)
    assert result.returncode == 0, (cmd, result.stderr[-512:], result.stdout[-512:])
    hello, *acts = map(json.loads, result.stdout.splitlines())
    assert hello["capability"] == "match-info-chunks-v1"
    assert acts == list(expected), (cmd[0], acts, expected)
    return list(map(json.loads, result.stderr.splitlines()))


def build_module(worker, tmp):
    kit = tmp / "kit"
    subprocess.run([sys.executable, ROOT / "tools/protocol-codegen/generate.py", "--package-moonbit", kit],
                   check=True, cwd=tmp)
    (kit / "parity").mkdir()
    shutil.copyfile(kit / "minimal/moon.pkg", kit / "parity/moon.pkg")
    shutil.copyfile(HERE / "parity.mbt", kit / "parity/bot.mbt")
    subprocess.run(["moon", "build", "--target", "wasm", "--release"], cwd=kit, check=True, timeout=120)
    module = kit / "_build/wasm/release/build/parity/parity.wasm"
    subprocess.run([worker, module, "--check"], check=True, cwd=tmp)
    return module


def check(worker, compiler, tmp):
    cpp = tmp / "parity.exe"
    subprocess.run([compiler, "-std=c++20", "-O2", "-I", ROOT / "examples/cpp-sdk",
                    HERE / "parity.cpp", "-o", cpp], check=True, cwd=tmp)
    module = build_module(worker, tmp) if worker else None
    costs = {}
    for repeats in (1, 8):
        rows, expected = zip(*observations(repeats))
        data = b"BOOT\n" + b"".join(json.dumps(row).encode() + b"\n" for row in rows)
        ns = run([cpp], data, expected, tmp)
        assert len(ns) == len(rows) and all(isinstance(n, int) and n >= 0 for n in ns)
        if not worker:
            print("repeats", repeats, "C++ query ns", ns)
            continue
        cmd = [worker, module, "--measure"]
        report = run(cmd, data, expected, tmp)
        assert report == run(cmd, data, expected, tmp)
        assert [item["tick"] for item in report] == list(range(len(rows)))
        for i, item in enumerate(report):
            names, counts = zip(*item["callbacks"])
            assert names == (("vera_init", "on_scenario_start", "on_frame") if not i else ("on_frame",))
            assert sum(counts) == item["operations"]
        costs[repeats] = [item["callbacks"][-1][1] for item in report]
        assert not run([worker, module], data, expected, tmp)
        print("repeats", repeats, "C++ query ns", ns, "WASM callback operations", costs[repeats])
    if worker:
        assert all(0 < a < b for a, b in zip(costs[1], costs[8], strict=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("--worker", type=Path)
    target.add_argument("--cpp-only", action="store_true")
    parser.add_argument("--compiler", default="clang++")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        check(args.worker.resolve() if args.worker else None, args.compiler, Path(directory))
