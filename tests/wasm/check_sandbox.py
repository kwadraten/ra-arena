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
            ("missing", "missing", None), ("missing-cpp", "missing", None)
        ]:
            kind = "cpp" if name == "missing-cpp" else "wasm"
            if kind == "cpp":
                # Keep valid metadata and receipt so the missing executable is
                # detected during artifact preparation, after lineup validation.
                stage = root / "incomplete"
                stage.mkdir()
                (stage / "bot.json").write_bytes(Path(__file__).with_name("limits-cpp").joinpath("bot.json").read_bytes())
                receipt = dict(schemaVersion=1, target="win-x64", sourceSha256="1"*64,
                               binarySha256="2"*64, toolchain="fixture")
                (stage / "build.json").write_text(json.dumps(receipt), encoding="utf-8")
            if category != "missing":
                (root / f"{name}.wasm").write_bytes(CASES[name][0])
            config = root / "test.json"
            config.write_text(json.dumps(dict(
                map="XMP02T2.MAP", rules="full", unitCount=0, scenarioSeed=498121141,
                bots=dict(Probe=dict(kind=kind, path="incomplete" if kind == "cpp" else f"{name}.wasm"),
                          Idle=dict(kind="wasm", path="idle.wasm")),
                lineup=[dict(bot="Probe", side=0, waypoint=0), dict(bot="Idle", side=1, waypoint=1)],
                maxFrames=32, intervalFrames=16, botMs=600, repeats=1)), encoding="utf-8")
            output = root / name
            process = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                      "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "none"],
                                     cwd=ROOT, capture_output=True, timeout=60)
            if category == "missing":
                assert process.returncode == 1 and f"validate the staged {kind} artifact for Probe".encode() in process.stderr, process
                assert not (output / "results.jsonl").exists() and not (output / "manifest.json").exists()
                print(name, "rejected before entering a round", flush=True)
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
