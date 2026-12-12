"""Check local reproducibility pins and rejection before launching Windows WASM seats."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("arena", "host", "game", "toolchain"):
        parser.add_argument("--" + field, type=Path, required=True)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
