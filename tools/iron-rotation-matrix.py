"""Frozen 24-game, three-faction/eight-spawn FFA acceptance benchmark.

python tools/iron-rotation-matrix.py --out runs/iron-rotation --jobs 3
Each config visits every waypoint; factions receive eight games each.
"""
import argparse
import concurrent.futures
import copy
import csv
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("matrix", ROOT / "tools/iron-cheese-matrix.py")
matrix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(matrix)
CONFIGS = ("iron-plot-ffa-cheese", "iron-plot-ffa-mixed", "iron-plot-ore-ffa-cheese")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--jobs", type=int, choices=(1, 2, 3), default=3)
    parser.add_argument("--seed", type=int, default=730120001)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    host = out / "engine-bin" / ("ra-arena-vera.exe" if sys.platform == "win32" else "ra-arena-vera")
    host.parent.mkdir()
    shutil.copy2(ROOT / "target/release" / host.name, host)
    hashes, cases = {}, []
    countries = {"Allied": [0, 1, 2, 3, 4], "Soviet": [5, 6, 7, 8], "Yuri": [9]}
    used = dict.fromkeys(countries, 0)
    for map_index, name in enumerate(CONFIGS):
        source = ROOT / "examples" / (name + ".json")
        base = json.loads(source.read_text(encoding="utf-8-sig"))
        for bot, bot_spec in base["bots"].items():
            src = (source.parent / bot_spec["path"]).resolve()
            dest = out / "bots" / bot
            if not dest.exists():
                shutil.copytree(src, dest)
                hashes[bot] = matrix.digest(dest)
            base["bots"][bot] = dict(kind="lua", path=str(dest))
        for key in ("map", "veraMap"):
            if key in base and (source.parent / base[key]).is_file():
                src = (source.parent / base[key]).resolve()
                dest = out / src.name
                if not dest.exists():
                    shutil.copy2(src, dest)
                base[key] = str(dest)
        for waypoint in range(8):
            faction = tuple(countries)[(waypoint + map_index) % 3]
            side = countries[faction][used[faction] % len(countries[faction])]
            used[faction] += 1
            seed = args.seed + len(cases)
            cfg = copy.deepcopy(base)
            iron = next(s for s in cfg["lineup"] if s["bot"] == "iron")
            other = next(s for s in cfg["lineup"] if s["waypoint"] == waypoint)
            other["waypoint"], iron["waypoint"] = iron["waypoint"], waypoint
            iron["side"] = side
            cfg.update(seed=seed, scenarioSeed=seed, repeats=1)
            name_id = f"{name}-s{side}-w{waypoint}-{seed}"
            config = out / (name_id + ".json")
            config.write_text(json.dumps(cfg, indent=2), encoding="utf-8")
            cases.append(dict(id=name_id, config=name, map="ore" if map_index == 2 else "no-ore",
                              side=side, faction=faction, waypoint=waypoint, seed=seed))
    runtime = dict(hostSha256=hashlib.sha256(host.read_bytes()).hexdigest())
    (out / "manifest.json").write_text(json.dumps(dict(cases=cases, sourceHashes=hashes, runtime=runtime), indent=2))

    def run(case):
        name = case["id"]
        directory = out / name
        cmd = ["dotnet", "run", "--project", "dotnet/Arena", "-c", "Release", "--no-build", "--",
               "run", "--mode", "headless", "--config", str(out / (name + ".json")),
               "--out", str(directory), "--vera-host", str(host), "--timing", "lockstep", "--trace", "none"]
        with (out / (name + ".log")).open("w", encoding="utf-8") as log:
            code = subprocess.run(cmd, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT).returncode
        rows = matrix.summarize(directory) if (directory / "results.jsonl").exists() else []
        result = dict(case, exitCode=code, rounds=rows, win=len(rows) == 1 and rows[0]["win"])
        # Draws count as losses. Faults/forfeits are separate from a frame
        # limit; timeout replays still require a manual systemic-stall review.
        completed = len(rows) == 1 and rows[0]["status"] in ("finished", "timeout")
        expected_code = 2 if completed and rows[0]["status"] == "timeout" else 0
        result["clean"] = completed and code == expected_code and not rows[0]["faults"] and rows[0]["allSeatsInvalid"] == 0
        if rows:
            raw = json.loads((directory / "results.jsonl").read_text(encoding="utf-8-sig").splitlines()[0])
            result["clean"] = result["clean"] and not raw.get("timingFault")
            result["frames"] = rows[0]["frames"]
        result["timeout"] = len(rows) == 1 and rows[0]["status"] == "timeout"
        print(name, "WIN" if result["win"] else "TIMEOUT" if result["timeout"] else "LOSS", "clean" if result["clean"] else "FAULT/INCOMPLETE", result.get("frames"), flush=True)
        return result

    results = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        schedule = sorted(cases, key=lambda c: (c["waypoint"], c["config"]))
        for future in concurrent.futures.as_completed([pool.submit(run, c) for c in schedule]):
            results.append(future.result())
            results.sort(key=lambda r: r["seed"])
            wins = sum(r["win"] for r in results)
            by_faction = {f: dict(wins=sum(r["win"] for r in results if r["faction"] == f),
                                  games=sum(r["faction"] == f for r in results)) for f in countries}
            # Group failures need diagnosis even if the overall rate passes.
            collapsed = [f"{c}/{f}" for c in CONFIGS for f in countries
                         if len([r for r in results if r["config"] == c and r["faction"] == f]) >= 2
                         and not any(r["win"] for r in results if r["config"] == c and r["faction"] == f)]
            collapsed += [f"waypoint/{w}" for w in range(8)
                          if sum(r["waypoint"] == w for r in results) == 3
                          and not any(r["win"] for r in results if r["waypoint"] == w)]
            summary = dict(wins=wins, games=len(results), winRate=wins/len(results), byFaction=by_faction,
                           sourceHashes=hashes, runtime=runtime, reviewGroups=collapsed,
                           timeoutReviews=[r["id"] for r in results if r["timeout"]],
                           acceptanceMet=len(results) == 24 and wins >= 20 and all(r["clean"] for r in results) and not collapsed,
                           cases=results)
            (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    with (out / "results.csv").open("w", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=["map", "config", "side", "faction", "waypoint", "seed", "win", "frames", "clean"], extrasaction="ignore")
        writer.writeheader()
        writer.writerows(results)
    print(json.dumps({k: v for k, v in summary.items() if k not in ("cases", "sourceHashes", "runtime")}, indent=2))
    return 0 if summary["acceptanceMet"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
