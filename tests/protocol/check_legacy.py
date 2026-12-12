"""Recheck the old encoder and decoder. Requires local Git history, .NET 8 and clang++."""
import argparse
import io
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASE = "31235edd7c3cf91336b3918deb9bc557d79445f9"
FORMATS = {"view1": "legacy", "view2": "legacy", "view3": "noTimers", "view4": "view", "grid1": "view"}


def run(compiler):
    archive = subprocess.check_output(
        ["git", "archive", "--format=zip", BASE, "dotnet/Arena", "dotnet/Shared",
         "examples/cpp-sdk/ra_arena_bot.hpp", "tests/protocol"], cwd=ROOT)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        with zipfile.ZipFile(io.BytesIO(archive)) as files:
            files.extractall(work)
        for file in ("view4.json", "view4.hex"):
            if (work / "tests/protocol" / file).read_text() != (HERE / file).read_text():
                raise ValueError(f"original baseline changed: {file}")
        frames = {name: bytes.fromhex((HERE / f"{name}.hex").read_text()) for name in FORMATS}

        # Extend only the archived self-test. The encoder, reader, sessions and SDK are untouched.
        test = work / "dotnet/Arena/ProtocolTest.cs"
        source = test.read_text(encoding="utf-8")
        anchor = "var noTimers = view with { SuperweaponTimers = [] };"
        if source.count(anchor) != 1:
            raise ValueError("missing baseline probe")
        probes = ["{ var legacy = noTimers with { ExploredTerrain = null, Allies = null };"]
        for name, value in FORMATS.items():
            fmt = name[:-1] + "-v" + name[-1]
            probes.append(f'require(Encode({value}, "{fmt}").SequenceEqual('
                          f'Convert.FromHexString("{frames[name].hex()}")), "legacy {fmt}");')
        test.write_text(source.replace(anchor, anchor + "\n" + "\n".join(probes) + "\n}"), encoding="utf-8")
        subprocess.run(["dotnet", "restore", "dotnet/Arena", "--locked-mode"], cwd=work, check=True, timeout=120)
        subprocess.run(["dotnet", "run", "--project", "dotnet/Arena", "-c", "Release", "--no-restore",
                        "--", "self-test"], cwd=work, check=True, timeout=180)
        print("Archived referee reproduced", list(frames), flush=True)

        exe = work / "probe.exe"
        subprocess.run([compiler, "-std=c++20", "-DRA_ARENA_LEGACY_PROBE", "-I", work / "examples/cpp-sdk",
                        HERE / "sdk.cpp", "-o", exe], cwd=work, check=True, timeout=120)
        view = json.loads((HERE / "view4.json").read_bytes())
        data = b"BOOT\n" + b"".join(frames.values()) + json.dumps(view | {"future": 1}).encode() + b"\n"
        output = subprocess.check_output([exe], input=data, cwd=work, timeout=10)
        ready = dict(type="ready", protocolVersion=2, observationFormat="view-v4")
        act = dict(type="act", tick=2, actionIds=["r:2:march:u1:9:10"])
        if list(map(json.loads, output.splitlines())) != [ready] + [act] * 6:
            raise ValueError("legacy SDK reply mismatch")
        print("Archived SDK decoded all five frames and JSON", BASE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", default="clang++")
    run(**vars(parser.parse_args()))
