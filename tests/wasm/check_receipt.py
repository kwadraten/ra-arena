"""Check local reproducibility pins and rejection before launching Windows WASM seats."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from check_worker import CASES

ROOT = Path(__file__).resolve().parents[2]


def run(arena, host, game, toolchain):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        out = work / "artifact"
        stage = [sys.executable, ROOT / "tools/stage-moonbit.py", "--toolchain", toolchain,
                 "--source", ROOT / "examples/moonbit-sdk/opening/bot.mbt", "--out", out]
        spec = json.loads(subprocess.check_output(stage, cwd=ROOT, timeout=180).splitlines()[-1])
        assert subprocess.run(stage, cwd=ROOT, capture_output=True, timeout=15).returncode
        file = out / "build.json"
        original = file.read_bytes()
        receipt = json.loads(original)
        config = work / "match.json"
        room = dict(map="XMP02T2.MAP", gameMode="yr:battle", rules="full", unitCount=0,
                    bots=dict(Moon=spec), lineup=[dict(bot="Moon", side=i, waypoint=i) for i in range(2)],
                    maxFrames=64, intervalFrames=16, botMs=600, scenarioSeed=498121141)

        def play(label):
            config.write_text(json.dumps(room), encoding="utf-8")
            output = work / label
            p = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "none"],
                               cwd=ROOT, capture_output=True, timeout=90)
            if label != "valid":
                assert p.returncode and b"validate the staged wasm artifact" in p.stderr, (label, p.stderr)
                assert not (output / "results.jsonl").exists()
                return
            result = json.loads((output / "results.jsonl").read_bytes())
            assert result["status"] == "timeout" and result["frames"] == [64, 64] and not result["ranked"]
            bot = json.loads((output / "manifest.json").read_bytes())["bots"]["Moon"]
            for k in receipt.keys() - {"version", "moduleSha256"}:
                assert bot[k] == receipt[k], k
            assert bot["receiptSha256"] == spec["receiptSha256"] and bot["sha256"] == receipt["moduleSha256"]

        play("valid")
        file.write_bytes(original + b" ")
        play("pin")
        for key in ("moduleSha256", "workerSha256", "sdkSha256", "definitionSha256", "abi", "unknown"):
            raw = json.dumps(receipt | {key: "0" * 64}).encode()
            spec["receiptSha256"] = hashlib.sha256(raw).hexdigest()
            file.write_bytes(raw)
            play(key)
        file.unlink()
        play("missing")
        print("Validated pinned MoonBit mirror and rejected eight invalid receipts")
        batch = [sys.executable, ROOT / "tools/stage-moonbit.py", "--toolchain", toolchain,
                 "--source", ROOT / "tests/wasm/batch.mbt", "--out", work / "group"]
        probe = json.loads(subprocess.check_output(batch, cwd=ROOT, timeout=180).splitlines()[-1])
        (work / "idle.wasm").write_bytes(CASES["idle"][0])
        del room["gameMode"]
        room.update(rules="tactical", unitCount=4, maxFrames=32,
                    bots=dict(Probe=probe, Idle=dict(kind="wasm", path="idle.wasm")))
        room["lineup"][0]["bot"] = "Probe"
        room["lineup"][1]["bot"] = "Idle"
        for cap in [3, 2]:
            output = work / f"limit-{cap}"
            config.write_text(json.dumps(room | dict(maxOrdersPerStep=cap)), encoding="utf-8")
            subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                            "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "none"],
                           cwd=ROOT, timeout=90)
            result = json.loads((output / "results.jsonl").read_bytes())
            assert not result["ranked"]
            if cap == 3:
                assert result["status"] == "timeout" and result["ordersSent"][0] == 3, result
            else:
                assert result["status"] == "forfeit" and result["faults"] == {"p1": "invalid_action"}, result
                assert result["workerReasons"] == ["order_batch", None] and result["ordersSent"][0] == 0, result
        print("Group order accepted at three and rejected atomically at two")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("arena", "host", "game", "toolchain"):
        parser.add_argument("--" + field, type=Path, required=True)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
