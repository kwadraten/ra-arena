"""Run bounded process and order probes under the Windows C++ and Wasm sandboxes."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from check_worker import CASES, ROOT, module as wasm_module


def check_rerun(work, arena, trace, module):
    spec = work / "probe.json"
    spec.write_text(json.dumps(module), encoding="utf-8")

    def rerun(path):
        return subprocess.run([arena, "trace", "rerun", path, "--bot", spec, "--diff"],
                              cwd=ROOT, capture_output=True, timeout=30)

    original = rerun(trace)
    assert original.returncode == 0, (original.stdout, original.stderr)
    lines = trace.read_bytes().splitlines()
    header = json.loads(lines[0])
    header["timing"]["noCpuLimit"] = True
    local = work / "unmetered.jsonl"
    local.write_bytes(b"\n".join([json.dumps(header).encode(), *lines[1:]]) + b"\n")
    # An unmetered local trace must retain the independent CLI safety cap.
    standalone = rerun(local)
    assert standalone.returncode == 2 and b"runtime_error" in standalone.stdout, (
        standalone.stdout, standalone.stderr)
    print("Metered and standalone trace policies passed", flush=True)


def play(work, arena, host, game, cpp, name, credits, expected, *, module=None, reason=None,
         cap=None, bank=None):
    gap = credits in (7000, 8000)
    probe = dict(kind="cpp", path=str(cpp)) if module is None else module
    opponent = probe if gap else dict(kind="wasm", path="idle.wasm")
    config, output = work / "test.json", work / name
    room = dict(map="XMP02T2.MAP", rules="tactical" if cap else "full", unitCount=4 if cap else 0,
                startingCredits=credits, scenarioSeed=498121141, maxOrdersPerStep=cap or 128,
                bots=dict(Probe=probe, Other=opponent),
                lineup=[dict(bot="Probe", side=0, waypoint=0), dict(bot="Other", side=5, waypoint=1)],
                maxFrames=32, intervalFrames=16, botMs=100 if gap or credits == 2000 else 600, repeats=1)
    config.write_text(json.dumps(room), encoding="utf-8")
    cmd = [arena, "run", "--config", config, "--out", output, "--game", game, "--vera-host", host,
           "--bot-wall-ms", "4000", "--trace", "own", "--trace-bot", "Probe"]
    if bank:
        cmd.extend(["--bot-cpu-bank", str(bank)])
    proc = subprocess.run(cmd, cwd=ROOT, capture_output=True, timeout=60)
    path = output / "results.jsonl"
    assert path.exists(), (name, proc.stderr[-500:], proc.stdout[-500:])
    row = json.loads(path.read_bytes())
    steps = []
    for trace in row["traceFiles"] or []:
        for line in (output / trace).read_bytes().splitlines():
            step = json.loads(line)
            if step["type"] == "step":
                steps.append(step)
    print(name, row["status"], row["faults"], row["workerReasons"], row["peakCommitBytes"],
          [(s["step"], s.get("cpuMs"), s.get("fault")) for s in steps], flush=True)
    assert not row["ranked"] and not row["timingFault"]
    assert row["status"] == ("forfeit" if expected else "timeout")
    assert row["faults"] == ({"p1": expected} if expected else None)
    assert row["workerReasons"] == [reason, None]
    expected_orders = 3 if cap == 3 else 0
    if cap == 2:
        # The WASM pair is one atomic call after the opening order.
        expected_orders = 2 if module is None else 1
    assert row["ordersSent"][0] == expected_orders
    if reason != "module_load":
        assert row["botWorkers"][0] == ("cpp-appcontainer" if module is None else "wasmtime-appcontainer")
        assert 0 < row["peakCommitBytes"][0] <= 256 << 20
    if not expected:
        assert row["frames"] == [32, 32]
    if credits == 4000:
        assert row["peakCommitBytes"][0] >= 32 << 20
    if expected == "cpu_limit":
        assert steps[-1]["cpuMs"] > room["botMs"] and steps[-1]["fault"] == expected
    if name == "finite":
        assert steps[0]["cpuMs"] > 0 and len(steps) == 2
        check_rerun(work, arena, output / row["traceFiles"][0], module)
    if gap:
        assert len(steps) == 2 and steps[0]["cpuMs"] <= 100 and steps[1]["cpuMs"] > 100
        assert steps[1].get("fault") == expected


def run(arena, host, game, cpp, toolchain):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        (work / "idle.wasm").write_bytes(CASES["idle"][0])
        args = work, arena, host, game, cpp
        play(*args, "between", 7000, "cpu_limit")
        play(*args, "between-bank", 7000, None, bank=1)
        play(*args, "between-error", 8000, "cpu_limit")
        play(*args, "between-bank-error", 8000, "protocol_error", bank=1)
        for name, credits, expected, reason in [
            ("idle", 1000, None, None),
            ("busy", 2000, "cpu_limit", None),
            ("trap", 3000, "runtime_error", "trap"),
            ("grow", 4000, None, None),
            ("invalid", 5000, "protocol_error", "module_load"),
            ("memory", 9000, None, None),
        ]:
            play(*args, "cpp-" + name, credits, expected)
            (work / f"{name}.wasm").write_bytes(CASES[name][0])
            play(*args, "wasm-" + name, credits, expected, reason=reason,
                 module=dict(kind="wasm", path=f"{name}.wasm"))
        # The identical finite module exhausts the local CLI cap in check_worker.py.
        # Under supervision it should finish within this fixture's explicit 600 ms budget without reserve.
        (work / "finite.wasm").write_bytes(CASES["finite"][0])
        play(*args, "finite", 1000, None, module=dict(kind="wasm", path="finite.wasm"))
        # The frame callback is empty. Only first-step initialization can consume this CPU.
        for callback in ("vera_init", "on_scenario_start"):
            (work / "init.wasm").write_bytes(wasm_module(b"\x03\x40\x0c\0\x0b", callback=callback.encode()))
            play(*args, callback, 2000, "cpu_limit", module=dict(kind="wasm", path="init.wasm"))
        stage = [sys.executable, ROOT / "tools/stage-moonbit.py", "--toolchain", toolchain,
                 "--source", ROOT / "tests/wasm/batch.mbt", "--out", work / "batch"]
        batch = json.loads(subprocess.check_output(stage, cwd=ROOT, timeout=180).splitlines()[-1])
        for cap in [3, 2]:
            play(*args, f"cpp-batch-{cap}", 6000, None, cap=cap)
            play(*args, f"wasm-batch-{cap}", 6000, None, cap=cap, module=batch)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arena", "host", "game", "cpp", "toolchain"):
        parser.add_argument("--" + arg, required=True, type=Path)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
