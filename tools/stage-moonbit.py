"""Stage a reviewed local MoonBit source twice. Run --help for usage."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT / "examples/moonbit-sdk"
WORKER = ROOT / "target/release/ra-arena-wasm-worker.exe"
FILES = ("abi.mbt", "moon.mod", "moon.pkg", "opening/moon.pkg", "sdk.mbt")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def stage(source, toolchain, out):
    if out.exists():
        raise ValueError("Output must be a new directory")
    if source.suffix != ".mbt" or not source.is_file():
        raise ValueError("Expected one reviewed .mbt file")
    with source.open("rb") as stream:
        code = stream.read((1 << 20) + 1)
    if not 0 < len(code) <= 1 << 20:
        raise ValueError("Source must contain 1..1048576 bytes")
    code.decode("utf-8")
    inputs = {name: (SDK / name).read_bytes() for name in FILES}
    sdk_hash = digest("".join(f"{digest(data)}  {name}\n" for name, data in inputs.items()).encode())
    inputs["opening/bot.mbt"] = code
    bin_dir = toolchain / "bin"
    env = dict(os.environ, MOON_HOME=str(toolchain), PATH=str(bin_dir) + os.pathsep + os.environ["PATH"])
    moon = bin_dir / "moon.exe"
    moonc = bin_dir / "moonc.exe"
    receipt = dict(version=1, abi="vera:sim@1.0", profile="moonbit-wasm-release",
                   sourceSha256=digest(code), sdkSha256=sdk_hash,
                   definitionSha256=digest((SDK / "arena.toml").read_bytes()),
                   workerSha256=digest(WORKER.read_bytes()), moonSha256=digest(moon.read_bytes()),
                   compilerSha256=digest(moonc.read_bytes()),
                   toolchain=subprocess.check_output([moonc, "-v"], env=env, text=True, timeout=10).strip())

    def compile_once():
        with tempfile.TemporaryDirectory() as scratch:
            work = Path(scratch)
            for name, data in inputs.items():
                path = work / name
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(data)
            subprocess.run([moon, "build", "--target", "wasm", "--release"], check=True,
                           env=env, cwd=work, timeout=120, stdout=sys.stderr)
            module = work / "_build/wasm/release/build/opening/opening.wasm"
            subprocess.run([WORKER, module, "--check"], cwd=work, check=True, timeout=30,
                           stdout=subprocess.DEVNULL)
            return module.read_bytes()

    result = compile_once()
    if compile_once() != result:
        raise ValueError("Clean builds produced different modules")
    receipt["moduleSha256"] = digest(result)
    raw = (json.dumps(receipt, sort_keys=True, indent=2) + "\n").encode()
    out.mkdir(parents=True)
    for name, data in (("bot.wasm", result), ("build.json", raw)):
        with (out / name).open("xb") as output:
            output.write(data)
    return dict(kind="wasm", path=str(out / "bot.wasm"), sha256=digest(result), receiptSha256=digest(raw))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__ + " Trusted source only. Compiler runs outside the seat sandbox.")
    parser.add_argument("--source", type=Path, required=True, help="One reviewed .mbt file using @sdk")
    parser.add_argument("--toolchain", type=Path, required=True, help="MoonBit installation directory")
    parser.add_argument("--out", type=Path, required=True, help="New artifact directory")
    args = parser.parse_args()
    print(json.dumps(stage(args.source, args.toolchain.resolve(), args.out.absolute())))
