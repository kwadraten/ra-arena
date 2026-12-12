"""Run inside an exported RA Arena kit. Use --help for compiler and worker options."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib

KIT = Path(__file__).resolve().parent


def read(name):
    return json.loads((KIT / name).read_bytes())


def run(cmd, views, expected):
    data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in views)
    result = subprocess.run(cmd, input=data, cwd=KIT, stdout=subprocess.PIPE, timeout=20, check=True)
    ready, *actions = map(json.loads, result.stdout.splitlines())
    if ready.get("type") != "ready" or ready.get("protocolVersion") != 2 or actions != expected:
        raise ValueError(f"Unexpected handshake or actions: {ready}, {actions}. Expected {expected}")


def build(args, work):
    bot = read("bot.json")
    profile = tomllib.loads((KIT / "arena.toml").read_text(encoding="utf-8"))["profile"]
    if profile["language"] == "cpp":
        def compile_bot(name, sources):
            exe = work / (name + ".exe")
            subprocess.run([args.compiler, "-std=c++20", *sources, "-o", exe], cwd=KIT,
                           check=True, timeout=120)
            return [exe]
        minimal = None if args.rules_only else compile_bot("minimal", bot["sources"])
        return minimal, compile_bot("rules", ["rules.cpp"])
    if profile["language"] != "moonbit":
        raise ValueError("Unknown kit profile")
    targets = ["rules"] if args.rules_only else []
    subprocess.run(["moon", "build", *targets, "--target", profile["target"], "--release"],
                   cwd=KIT, check=True, timeout=120)
    worker = args.worker.resolve() if args.worker else "ra-arena-wasm-worker"
    return [worker, KIT / bot["path"]], [worker, KIT / "_build/wasm/release/build/rules/rules.wasm"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", default="clang++", help="C++20 compiler on PATH")
    parser.add_argument("--worker", type=Path, help="local MoonBit test worker executable")
    parser.add_argument("--rules-only", action="store_true", help="skip the original opening after editing it")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        minimal, rules = build(args, Path(tmp))
        if not args.rules_only:
            run(minimal, [read("observation.json")], [read("expected.json")])
            print("Opening passed")
        for view in read("modes.json"):
            # Each entry starts a fresh match. The two defense steps share one cache.
            run(rules, [view], [dict(type="act", tick=0, actionIds=["a0_0"])])
            print(view["matchInfo"]["mode"]["id"], "passed")
        run(rules, read("defense.json"), [dict(type="act", tick=i, actionIds=[f"a{i}_0"]) for i in range(2)])
        print("Defense transition passed")

        # A bot that unconditionally deploys must not pass this self-test.
        def wait(tick):
            field = dict(actionId="wait") if read("bot.json").get("language") == "cpp" else dict(actionIds=[])
            return dict(type="act", tick=tick, **field)

        naval = next(v for v in read("modes.json") if v["matchInfo"]["mode"]["id"] == "navalwar")
        tank = next(r for r in naval["matchInfo"]["typeRules"] if r["code"] == "MTNK")
        tank["access"] = "allowed"
        run(rules, [naval], [wait(0)])
        defense = read("defense.json")
        defense[1]["matchInfo"]["objectives"][0]["deadlineFrame"] += 1
        run(rules, defense, [dict(type="act", tick=0, actionIds=["a0_0"]), wait(1)])
        print("Changed tech gate and deadline detected")


if __name__ == "__main__":
    main()
