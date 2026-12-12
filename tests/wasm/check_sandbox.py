"""Windows-only unranked AppContainer integration checks with local VERA20K assets."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from check_worker import CASES, ROOT


def run(arena, host, game):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        root = Path(tmp)
        (root / "idle.wasm").write_bytes(CASES["idle"][0])
        for name, category, reason in [
            ("idle", None, None), ("memory", None, None), ("trap", "runtime_error", "trap"),
            ("grow", None, None), ("property", "runtime_error", "invalid_import_call"),
            ("invalid", "protocol_error", "module_load"), ("busy", "cpu_limit", None),
            ("missing", "missing", None)
        ]:
            if name != "missing":
                (root / f"{name}.wasm").write_bytes(CASES[name][0])
            config = root / "test.json"
            config.write_text(json.dumps(dict(
                map="XMP02T2.MAP", rules="full", unitCount=0, scenarioSeed=498121141,
                bots=dict(Probe=dict(kind="wasm", path=f"{name}.wasm"),
                          Idle=dict(kind="wasm", path="idle.wasm")),
                lineup=[dict(bot="Probe", side=0, waypoint=0), dict(bot="Idle", side=1, waypoint=1)],
                maxFrames=32, intervalFrames=16, botMs=600, repeats=1)), encoding="utf-8")
            output = root / name
            process = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                      "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "none"],
                                     cwd=ROOT, capture_output=True, timeout=60)
            if name == "missing":
                assert process.returncode != 0 and not (output / "results.jsonl").exists(), process
                continue
            assert (output / "results.jsonl").exists(), process
            result = json.loads((output / "results.jsonl").read_bytes())
            print(name, result["status"], result["faults"], result["workerReasons"], result["peakCommitBytes"], flush=True)
            assert not result["ranked"]
            assert result["status"] == ("forfeit" if category else "timeout")
            assert result["faults"] == ({"p1":category} if category else None)
            assert result["workerReasons"] == [reason, None]
            assert all(0 < size <= 256 << 20 for size in result["peakCommitBytes"] if size is not None)
            if not category:
                assert all(result["peakCommitBytes"]) and result["frames"] == [32,32]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arena","host","game"):
        parser.add_argument("--" + arg, required=True, type=Path)
    run(**{k:v.resolve() for k,v in vars(parser.parse_args()).items()})
