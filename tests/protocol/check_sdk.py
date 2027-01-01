"""Compile and exercise the standalone C++20 SDK against frozen VIEW1-7, GRID1 and JSON."""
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
    frames = [bytes.fromhex((HERE / f"{name}.hex").read_text())
              for name in ("view1", "view2", "view3", "view4", "view5", "grid1")]
    view = json.loads((HERE / "view4.json").read_text())
    view["future"] = {"ignored": [1, 2]}
    data = b"BOOT\n" + b"".join(frames) + json.dumps(view).encode() + b"\n"
    result = subprocess.run([exe], input=data, capture_output=True, timeout=10, check=True)
    ready = {"type": "ready", "protocolVersion": 2, "observationFormat": "view-v5"}
    act = {"type": "act", "tick": 2, "actionIds": ["r:2:march:u1:9:10"]}
    if [json.loads(line) for line in result.stdout.splitlines()] != [ready] + [act] * 7:
        raise SystemExit(f"unexpected SDK output {result.stdout!r}")
    for count, token, patch, fault in [
        (0, "", {}, None), (1, 'x"\\y', {}, None),
        (1, "wait", {}, None), (1, "", {}, None),
        (2, "id", {"maxOrdersPerStep": 1}, None),
        (1, "x" * 16384, {}, "runtime_error"),
        (1, "id", {"maxOrdersPerStep": 129}, "protocol_error"),
        (1, "id", {"tick": -1}, "protocol_error"),
    ]:
        data = b"BOOT\n" + json.dumps(view | patch).encode() + b"\n"
        probe = subprocess.run([exe, str(count), token], input=data, capture_output=True, timeout=10)
        hello, reply = map(json.loads, probe.stdout.splitlines())
        assert hello == {"type": "ready", "protocolVersion": 2,
                         "observationFormat": "view-v7", "extensions": "identity-v1"}
        if fault:
            assert probe.returncode == 2 and reply["type"] == "error" and reply["category"] == fault
        else:
            action = dict(actionIds=[token] * count) if count else dict(actionId="wait")
            assert probe.returncode == 0 and reply == dict(type="act", tick=2, **action)
    frames.insert(-1, bytes.fromhex((HERE / "view6.hex").read_text()))
    frames.insert(-1, bytes.fromhex((HERE / "view7.hex").read_text()))
    formats = ["grid-v1", "view-v1", "view-v2", "view-v3", "view-v4", "view-v5", "view-v6", "view-v7"]
    extended = subprocess.run([exe, "extensions"], input=b"BOOT\n", capture_output=True, timeout=10, check=True)
    assert json.loads(extended.stdout) == {"type": "ready", "protocolVersion": 2,
                                          "extensions": "placeable-v1,command-events-v1"}
    for mask in range(256):
        top = mask.bit_length() - 1
        accepted = [frames[-1], *frames[:-1]][:top+1]
        rejected = frames[top] if top >= 0 else frames[-1]
        payload = b"BOOT\n" + b"".join(accepted) + (rejected if top < 7 else b"")
        if top == 7:
            payload += (HERE / "view7.json").read_bytes().replace(b"\r\n", b"\n")
        probe = subprocess.run([exe, str(mask)], input=payload, capture_output=True, timeout=10)
        hello, *rows = map(json.loads, probe.stdout.splitlines())
        assert hello.get("observationFormat") == (formats[top] if mask else None)
        assert hello.get("extensions") == ("identity-v1" if top == 7 else None)
        assert probe.returncode == (2 if top < 7 else 0)
        if top < 7:
            assert rows.pop()["category"] == "protocol_error"
        assert len(rows) == len(accepted) + (top == 7) and all(r["actionId"] == "wait" for r in rows)
    print("All 256 format combinations, VIEW1-7, GRID1 and JSON SDK checks passed")

    subprocess.run([compiler, "-std=c++20", "-I", SDK, HERE / "match_cache.cpp", "-o", exe],
                   cwd=tmp, check=True)
    from observation_chunks import check_parts
    check_parts([exe, "--chunks"], tmp)
    for sample in json.loads((HERE / "modes.json").read_bytes()):
        run = subprocess.run([exe], input=b"BOOT\n" + json.dumps(sample).encode() + b"\n",
                             check=True, capture_output=True, timeout=10)
        assert json.loads(run.stdout.splitlines()[1])["actionId"] == "wait"

    patch = dict(tick=40, frame=640, maxOrdersPerStep=1, exploredTerrain=[
        dict(x=2, y=5, cells="i22f202f2fi"), dict(x=6, y=6, cells="222")])
    water = subprocess.run([exe], input=b"BOOT\n" + json.dumps(patch).encode() + b"\n",
                           check=True, capture_output=True, timeout=10)
    assert json.loads(water.stdout.splitlines()[1])["actionId"] == "wait"
    stages = json.loads((HERE / "defense.json").read_bytes())
    stream = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in stages)
    run = subprocess.run([exe], input=stream, check=True, capture_output=True, timeout=10)
    assert len(run.stdout.splitlines()) == 3

    def update(tick, revision, codes, base=None):
        data = dict(tick=tick, frame=16*tick, maxOrdersPerStep=1)
        if revision is not None:
            metadata = dict(revision=revision, effectiveFrame=16*tick, mode=dict(id="navalwar"),
                            currentOptions=dict(techLevel=10), typeRules=[
                                dict(code=c, price=500) if c == "PWR" else dict(code=c, price=500, access="future")
                                for c in codes])
            if base is not None:
                metadata["baseRevision"] = base
            data["matchInfo"] = metadata
        return json.dumps(data).encode() + b"\n"

    first = b"BOOT\n" + update(0, 1, ["PWR"])
    stream = first + update(1, None, []) + update(2, 2, ["FACT"], 1) + update(3, 4, [])
    ok = subprocess.run([exe], input=stream, capture_output=True, check=True, timeout=10)
    hello, *actions = map(json.loads, ok.stdout.splitlines())
    assert hello["capability"] == "match-info-v1" and len(actions) == 4
    recovery = first + update(2, 3, ["PWR", "FACT"]) + update(3, 4, [])
    resumed = subprocess.run([exe], input=recovery, capture_output=True, check=True, timeout=10)
    assert [json.loads(line)["tick"] for line in resumed.stdout.splitlines()[1:]] == [0, 2, 3]
    for bad in [update(1, 2**31, []), update(1, 2, [""], 1), update(1, 3, [], 1), update(1, 2, [], 0), update(1, 2, ["PWR"], 1)]:
        failed = subprocess.run([exe], input=first+bad, capture_output=True, timeout=10)
        assert failed.returncode == 2 and json.loads(failed.stdout.splitlines()[-1])["category"] == "protocol_error"
    print("C++ match snapshot, delta, reset and rejection passed")
