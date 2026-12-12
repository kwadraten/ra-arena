"""Verify the standalone kit. Pass --worker PATH to also compile and execute it."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

root = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--worker", type=Path)
args = parser.parse_args()
with tempfile.TemporaryDirectory() as tmp:
    kit = Path(tmp)
    subprocess.run([sys.executable, root / "tools/protocol-codegen/generate.py",
                    "--package-moonbit", kit], check=True)
    hashes = json.loads((kit / "sha256.json").read_bytes())
    assert set(hashes) == {"README.md", "moon.mod", "moon.pkg", "abi.mbt", "sdk.mbt", "arena.toml",
                           "minimal/moon.pkg", "minimal/bot.mbt", "bot.json", "observation.json", "expected.json"}
    for name, digest in hashes.items():
        assert hashlib.sha256((kit / name).read_bytes()).hexdigest() == digest
    api = tomllib.loads((kit / "arena.toml").read_text(encoding="utf-8"))
    assert api["profile"]["module"] == "vera:sim@1.0"
    assert api["properties"]["SeatHouse"] == 240
    assert not set(api["imports"]).intersection({"set", "action", "var_get", "send_notify"})
    if args.worker:
        subprocess.run(["moon", "build", "--target", "wasm", "--release"], cwd=kit, check=True)
        wasm = kit / json.loads((kit / "bot.json").read_bytes())["path"]
        result = subprocess.run([args.worker.resolve(), wasm], cwd=kit, check=True, timeout=15,
                                input=b"BOOT\n" + (kit / "observation.json").read_bytes(), stdout=subprocess.PIPE)
        ready, act = map(json.loads, result.stdout.splitlines())
        assert ready["type"] == "ready" and ready["protocolVersion"] == 2
        assert act == json.loads((kit / "expected.json").read_bytes())
        print("Opening passed", hashlib.sha256(wasm.read_bytes()).hexdigest())
