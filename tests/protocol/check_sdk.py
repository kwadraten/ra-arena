"""Compile and exercise the standalone C++20 SDK against frozen VIEW4 and JSON."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SDK = HERE.parents[1] / "examples/cpp-sdk"
compiler = sys.argv[1] if len(sys.argv) > 1 else "clang++"
with tempfile.TemporaryDirectory() as tmp:
    exe = Path(tmp) / "probe.exe"
    subprocess.run([compiler, "-std=c++20", "-I", SDK, HERE / "sdk.cpp", "-o", exe],
                   cwd=tmp, check=True)
    wire = bytes.fromhex((HERE / "view4.hex").read_text())
    view = json.loads((HERE / "view4.json").read_text())
    view["future"] = {"ignored": [1, 2]}
    data = b"BOOT\n" + wire + json.dumps(view).encode() + b"\n"
    result = subprocess.run([exe], input=data, capture_output=True, timeout=10, check=True)
    ready = {"type": "ready", "protocolVersion": 2, "observationFormat": "view-v4"}
    act = {"type": "act", "tick": 2, "actionIds": ["r:2:march:u1:9:10"]}
    if [json.loads(line) for line in result.stdout.splitlines()] != [ready, act, act]:
        raise SystemExit(f"unexpected SDK output {result.stdout!r}")
    print("VIEW4 and JSON SDK checks passed")
