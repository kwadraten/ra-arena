"""Freeze bots, run the five acceptance configurations, reject draws/faults.

python tools/iron-cheese-matrix.py --out runs/iron-cheese-review
The runner preserves original limits and opponents; a timeout never passes.
"""
import argparse
import concurrent.futures
import hashlib
import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CONFIGS = ("iron-plot-1v7-cheese", "iron-plot-ore-1v7-cheese",
           "iron-plot-1v7-mixed", "iron-plot-1v7-mixed-bots", "iron-vs-brutal")


def digest(path):
    h = hashlib.sha256()
    for p in sorted(path.rglob("*")):
        if p.is_file():
            h.update(p.relative_to(path).as_posix().encode() + b"\0" + p.read_bytes() + b"\0")
    return h.hexdigest()


def summarize(run):
    rows = []
    standings = run / "standings.json"
    all_invalid = sum(s.get("invalid", 0) for s in json.loads(standings.read_text(encoding="utf-8-sig"))) if standings.exists() else None
    for line in (run / "results.jsonl").read_text(encoding="utf-8-sig").splitlines():
        result = json.loads(line)
        seats = [s for s, b in result["bots"].items() if b == "iron"]
        winners = result.get("winners") or [result.get("winner")]
        invalid = 0
        peak = 0
        for trace in result.get("traceFiles") or []:
            with (run / trace).open(encoding="utf-8-sig") as f:
                for entry in f:
                    step = json.loads(entry)
                    peak = max(peak, step.get("instructions") or 0)
                    invalid += sum(o.get("status") in ("invalid", "rejected", "illegal")
                                   for o in step.get("outcomes", []))
        win = result["status"] == "finished" and any(s in winners for s in seats)
        passed = win and not result.get("faults") and not result.get("timingFault") and invalid == 0 and all_invalid == 0
        rows.append(dict(round=result["id"], status=result["status"], win=win, passed=passed,
                         frames=result["gameTimeFrames"], winners=winners,
                         faults=result.get("faults"), invalid=invalid, instructionPeak=peak,
                         allSeatsInvalid=all_invalid,
                         nativeBrutalVerified=result.get("nativeBrutalVerified"),
                         stateHash=result.get("stateHash"),
                         seenUnitTypes=result.get("seenUnitTypes"),
                         ordersByKind=result.get("ordersByKind")))
    return rows


def pressure_coverage(rows):
    """Victory alone is insufficient when a specialist never fielded its weapon."""
    types, commands = {}, {}
    names = ("iron", "sealife", "demotruck", "airturtle", "kirov", "engirush")
    for row in rows:
        for i, name in enumerate(names):
            types.setdefault(name, set()).update((row.get("seenUnitTypes") or [[]]*8)[i])
            cmd = commands.setdefault(name, {})
            for kind, count in (row.get("ordersByKind") or [{}]*8)[i].items():
                cmd[kind] = cmd.get(kind, 0) + count
    def has(name, *units):
        return bool(types.get(name, set()).intersection(units))
    return dict(sealife=has("sealife", "DEST", "SUB", "BSUB", "DRED", "CARRIER")
                and has("sealife", "LCRF", "SAPC", "YHVR") and commands.get("sealife", {}).get("board", 0)>0,
                demotruck=has("demotruck", "DTRUCK"),
                airturtle=has("airturtle", "BEAG", "ORCA") and has("airturtle", "JUMPJET"),
                kirov=has("kirov", "ZEP"),
                engirush=all(commands.get("engirush", {}).get(k, 0)>0 for k in ("board", "unload", "capture")))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--jobs", type=int, choices=(1, 2, 3), default=2)
    parser.add_argument("--configs", nargs="+", choices=CONFIGS, default=CONFIGS)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    hashes, configs = {}, {}
    for name in args.configs:
        source = ROOT / "examples" / (name + ".json")
        cfg = json.loads(source.read_text(encoding="utf-8-sig"))
        for bot, spec in cfg["bots"].items():
            rel = spec["path"] if isinstance(spec, dict) else spec
            src = (source.parent / rel).resolve()
            dest = out / "bots" / bot
            if not dest.exists():
                shutil.copytree(src, dest)
                hashes[bot] = digest(dest)
            cfg["bots"][bot] = dict(kind="lua", path=str(dest))
        for key in ("map", "veraMap"):
            if key in cfg and (source.parent / cfg[key]).is_file():
                src = (source.parent / cfg[key]).resolve()
                dest = out / src.name
                if not dest.exists():
                    shutil.copy2(src, dest)
                cfg[key] = str(dest)
        config = out / (name + ".json")
        config.write_text(json.dumps(cfg, indent=2), encoding="utf-8")
        configs[name] = config
    (out / "sources.json").write_text(json.dumps(hashes, indent=2), encoding="utf-8")

    def run(name):
        directory = out / name
        cmd = ["dotnet", "run", "--project", "dotnet/Arena", "-c", "Release", "--no-build", "--",
               "run", "--mode", "headless", "--config", str(configs[name]),
               "--out", str(directory), "--trace", "own"]
        with (out / (name + ".log")).open("w", encoding="utf-8") as log:
            code = subprocess.run(cmd, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT).returncode
        rows = summarize(directory) if (directory / "results.jsonl").exists() else []
        cfg = json.loads(configs[name].read_text())
        expected = cfg.get("repeats", 1)
        passed = code == 0 and len(rows) == expected and all(r["passed"] for r in rows)
        if name == "iron-vs-brutal":
            passed = passed and all(r["nativeBrutalVerified"] is True for r in rows)
        coverage = pressure_coverage(rows) if name.endswith("cheese") and rows else None
        if coverage is not None:
            passed = passed and all(coverage.values())
        print(name, "PASS" if passed else "FAIL", flush=True)
        return name, dict(exitCode=code, passed=passed, pressureCoverage=coverage, rounds=rows)

    results = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for future in concurrent.futures.as_completed([pool.submit(run, n) for n in configs]):
            name, result = future.result()
            results[name] = result
            summary = dict(sourceHashes=hashes, acceptanceMet=len(results)==len(configs)
                           and all(r["passed"] for r in results.values()), cases=results)
            (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    return 0 if summary["acceptanceMet"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
