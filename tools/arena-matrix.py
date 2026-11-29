#!/usr/bin/env python3
"""Batch arena match runner and result summarizer.

Runs a matrix of matches (headless) and aggregates results.jsonl rows into a
compact report: win/loss/draw/timeout counts, mean frames, order stats.

Usage:
    python tools/arena-matrix.py --config examples/iron-smoke.json --runs 2 \
        --out-root runs/matrix-iron [--engine vera] [--max-parallel 1]

The runner shells out to `dotnet run` exactly like the docs instruct. Matches
run sequentially by default: the CnCNet engine cannot parallelize on one box,
and parallel VERA matches skew CPU budgets.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ARENA = ROOT / "dotnet" / "Arena"


def run_match(config: Path, out: Path, engine: str | None, round_no: int | None, extra: list[str]) -> dict:
    cmd = [
        "dotnet", "run", "--project", str(ARENA), "-c", "Release", "--no-build", "--",
        "run", "--mode", "headless", "--config", str(config), "--out", str(out),
    ]
    if engine:
        cmd += ["--engine", engine]
    if round_no is not None:
        cmd += ["--round", str(round_no)]
    cmd += extra
    proc = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, timeout=7200)
    results = out / "results.jsonl"
    rows = []
    if results.is_file():
        for line in results.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    return {"stdout_tail": proc.stdout[-500:], "code": proc.returncode, "rows": rows}


def summarize(rows: list[dict]) -> dict:
    agg = {}
    for r in rows:
        bots = r.get("bots", {})
        for seat, name in bots.items():
            entry = agg.setdefault(name, {"win": 0, "loss": 0, "draw": 0, "timeout": 0, "forfeit": 0, "games": 0})
            entry["games"] += 1
            status = r.get("status")
            winner = r.get("winner")
            if status == "forfeit" and winner != seat:
                entry["forfeit"] += 1
            elif winner == seat:
                entry["win"] += 1
            elif status == "timeout":
                entry["timeout"] += 1
            elif winner is None:
                entry["draw"] += 1
            else:
                entry["loss"] += 1
    return agg


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", type=Path, required=True)
    ap.add_argument("--runs", type=int, default=1, help="repeat count for the same config")
    ap.add_argument("--out-root", type=Path, required=True)
    ap.add_argument("--engine", default=None)
    ap.add_argument("--round", type=int, default=None)
    ap.add_argument("--extra", nargs="*", default=[])
    args = ap.parse_args()

    all_rows = []
    for i in range(args.runs):
        out = args.out_root / f"run-{i}"
        if out.exists():
            print(f"skip existing {out}", file=sys.stderr)
            continue
        print(f"match {i + 1}/{args.runs}: {args.config.name} -> {out}")
        res = run_match(args.config, out, args.engine, args.round, args.extra)
        if res["rows"]:
            all_rows.extend(res["rows"])
        else:
            print(f"  warning: no results rows (exit {res['code']})")
            print("  tail:", res["stdout_tail"][-300:])

    agg = summarize(all_rows)
    print("\n=== summary ===")
    for name, e in sorted(agg.items()):
        total = e["games"] or 1
        print(f"{name}: {e['win']}W {e['loss']}L {e['draw']}D {e['timeout']}T {e['forfeit']}F"
              f"  winrate={e['win'] / total:.0%}  games={e['games']}")
    (args.out_root).mkdir(parents=True, exist_ok=True)
    (args.out_root / "matrix-summary.json").write_text(json.dumps({"aggregate": agg, "rows": all_rows}, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
