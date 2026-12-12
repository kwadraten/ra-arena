"""Test the two SDKs against the same low-credit opening, using staged access-cpp."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def run(arena, host, game, cpp):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        kit = work / "sdk"
        subprocess.run([sys.executable, ROOT / "tools/protocol-codegen/generate.py",
                        "--package-moonbit", kit], check=True)
        (kit / "minimal/bot.mbt").write_bytes(Path(__file__).with_name("access.mbt").read_bytes())
        subprocess.run(["moon", "build", "--target", "wasm", "--release"], cwd=kit, check=True)
        module = kit / json.loads((kit / "bot.json").read_bytes())["path"]
        builds = dict(Cpp=dict(kind="cpp", path=str(cpp)), Moon=dict(kind="wasm", path=str(module)))
        for mode in ("battle", "duel", "navalwar"):
            baseline = None
            for first in ("Cpp", "Moon"):
                output = work / f"{mode}-{first}"
                config = work / "room.json"
                names = [first, "Moon" if first == "Cpp" else "Cpp"]
                bots = {f"Seat{i}": builds[name] for i, name in enumerate(names)}
                room = dict(map="XMP02T2.MAP", gameMode=f"yr:{mode}", rules="full", unitCount=0,
                            startingCredits=1000, maxFrames=128, intervalFrames=16, scenarioSeed=498121141,
                            botMs=600, repeats=1, bots=bots,
                            lineup=[dict(bot=name, side=0, waypoint=i) for i, name in enumerate(bots)])
                config.write_text(json.dumps(room), encoding="utf-8")
                proc = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                       "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "own",
                                       "--trace-bot", "Seat0"], cwd=ROOT, timeout=90, capture_output=True)
                assert proc.returncode == 2, (proc.stderr[-500:], proc.stdout[-500:])
                row = json.loads((output / "results.jsonl").read_bytes())
                assert not row["ranked"] and row["status"] == "timeout" and not row["faults"], row
                with (output / row["traceFiles"][0]).open(encoding="utf-8") as stream:
                    next(stream)
                    view = json.loads(next(stream))["observation"]
                info = view["matchInfo"]
                rules = {r["code"]: r for r in info["typeRules"]}
                assert info["mode"]["id"] == mode and not info["stockPrerequisitesMet"]
                assert rules["MTNK"]["access"] == ("banned" if mode == "navalwar" else "allowed")
                assert rules["ADOG"]["startingUnit"] == (mode == "duel")
                assert rules["MTNK"]["price"] <= view["economy"]["credits"] == 1000 < rules["CARRIER"]["price"]
                assert row["ordersByKind"] == [{"deploy": 1}] * 2, (mode, first, row["ordersByKind"])
                assert all("GACNST" in types for types in row["seenBuildingTypes"])
                if baseline is None:
                    baseline = view
                assert baseline == view, (mode, first)
            print(mode, "passed both SDKs in both seats")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "cpp"):
        parser.add_argument("--" + key, required=True, type=Path)
    run(**{key: value.resolve() for key, value in vars(parser.parse_args()).items()})
