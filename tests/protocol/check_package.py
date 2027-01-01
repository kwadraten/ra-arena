"""Compile and drive the unmodified C++ template from only the packaged files."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]


def check(folder):
    manifest = json.loads((folder / "sha256.json").read_bytes())
    if set(manifest) != {"selftest.py", "rules.cpp", "main.cpp", "bot.json", "ra_arena_bot.hpp", "arena.toml", "README.md",
                         "review.py", "observation.json", "modes.json", "defense.json", "expected.json"}:
        raise ValueError("unexpected package contents")
    for name, digest in manifest.items():
        if hashlib.sha256((folder / name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"hash mismatch: {name}")
    definition = tomllib.loads((folder / "arena.toml").read_text(encoding="utf-8"))
    if set(definition) != {"profile", "observation", "messages", "actions", "view", "grid"}:
        raise ValueError("incomplete or non-public definition")
    model = tomllib.loads((ROOT / "protocol/types.toml").read_text(encoding="utf-8"))
    for section in ("units", "states"):
        assert definition["observation"][section] == model[section]
    bot = json.loads((folder / "bot.json").read_bytes())
    exe = folder / "example.exe"
    subprocess.run(["clang++", "-std=c++20", *bot["sources"], "-o", exe], check=True, cwd=folder)
    data = b"BOOT\n" + (folder / "observation.json").read_bytes()
    result = subprocess.run([exe], input=data, cwd=folder, capture_output=True, timeout=10, check=True)
    ready, act = map(json.loads, result.stdout.splitlines())
    # Several valid cells can place the same building. They share one production lane.
    view = json.loads((folder / "observation.json").read_bytes())
    view["maxOrdersPerStep"] = 128
    view["actions"] = [dict(id=f"a2_{i}", kind="place", type="GAPOWR", category="building", x=i, y=4)
                       for i in range(4)]
    placement = subprocess.run([exe], input=b"BOOT\n" + json.dumps(view).encode() + b"\n",
                               cwd=folder, capture_output=True, timeout=10, check=True)
    assert json.loads(placement.stdout.splitlines()[1])["actionIds"] == ["a2_0"]
    view["actions"] = []
    view["production"] = [dict(type="GAPOWR", category="building", state="ready", progress=100, queued=0)]
    view["placeable"] = [dict(type="GAPOWR", category="building", keys=[2052])]
    extended = subprocess.run([exe], input=b"BOOT\n" + json.dumps(view).encode() + b"\n",
                              cwd=folder, capture_output=True, timeout=10, check=True)
    assert json.loads(extended.stdout.splitlines()[1])["actionIds"] == [f"r:{view['tick']}:place:GAPOWR:4:4"]
    if ready != dict(type="ready", protocolVersion=2, name=bot["name"], version=bot["version"],
                     observationFormat="view-v7", capability="match-info-chunks-v1",
                     extensions="placeable-v1,command-events-v1,identity-v1"):
        raise ValueError(f"unexpected handshake: {ready}")
    if act != json.loads((folder / "expected.json").read_bytes()):
        raise ValueError(f"unexpected action: {act}")


with tempfile.TemporaryDirectory() as tmp:
    package = Path(tmp) / "kit"
    subprocess.run([sys.executable, ROOT / "tools/protocol-codegen/generate.py", "--package-cpp", package],
                   cwd=tmp, check=True)
    check(package)
    subprocess.run([sys.executable, package / "selftest.py"], cwd=tmp, check=True, timeout=120)
    print("Standalone C++ package passed")
