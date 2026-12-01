#!/usr/bin/env python3
"""Batch arena match runner and result summarizer.

Runs a matrix of matches (headless) and aggregates results.jsonl rows into a
compact report: win/loss/draw/timeout/forfeit counts and raw result rows.

Usage: python tools/arena-matrix.py --config runtime/sparring/plot.json --runs 2 --out-root runs/matrix-cpp --engine vera

Use a config with kind: cpp pointing to staged artifacts, e.g. the config
written by tools/stage-cpp-sparring.py. Build dotnet/Arena in Release first.
The runner never grants permission to run bots outside C++ isolation. Matches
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


def run_match(config: Path, out: Path, engine: str | None, round_no: int | None) -> dict:
    cmd = [
        "dotnet", "run", "--project", str(ARENA), "-c", "Release", "--no-build", "--",
        "run", "--mode", "headless", "--config", str(config), "--out", str(out),
    ]
    if engine:
        cmd += ["--engine", engine]
    if round_no is not None:
        cmd += ["--round", str(round_no)]
    proc = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=7200)
    return {"output_tail": (proc.stdout + proc.stderr)[-500:], "code": proc.returncode,
            "rows": read_rows(out)}


def read_rows(out: Path) -> list[dict]:
    results = out / "results.jsonl"
    if not results.is_file():
        return []
    return [json.loads(line) for line in results.read_text(encoding="utf-8-sig").splitlines() if line.strip()]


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
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--config", type=Path, required=True)
    ap.add_argument("--runs", type=int, default=1, help="repeat count for the same config")
    ap.add_argument("--out-root", type=Path, required=True, help="new output root")
    ap.add_argument("--engine", choices=("vera", "cncnet"))
    ap.add_argument("--round", type=int)
    args = ap.parse_args()
    if args.runs < 1 or (args.round is not None and args.round < 1):
        ap.error("--runs and --round must be positive")
    config = args.config.resolve()
    out_root = args.out_root.resolve()
    try:
        cfg = json.loads(config.read_text(encoding="utf-8-sig"))
        bots = cfg.get("bots", {})
        if cfg.get("trustedBots") or not bots or any(
            not isinstance(bot, dict) or bot.get("kind") != "cpp" for bot in bots.values()
        ):
            ap.error("use kind: cpp for every configured bot, without trustedBots")
    except (ValueError, OSError) as exc:
        ap.error(str(exc))
    if out_root.exists():
        ap.error(f"--out-root already exists: {out_root}")
    out_root.mkdir(parents=True, exist_ok=False)
    all_rows = []
    failed = False
    for i in range(args.runs):
        out = out_root / f"run-{i}"
        print(f"match {i + 1}/{args.runs}: {config.name} -> {out}")
        res = run_match(config, out, args.engine, args.round)
        all_rows.extend(res["rows"])
        if not res["rows"] or res["code"] not in (0, 2):
            failed = True
            print(f"  warning: match failed (exit {res['code']})", file=sys.stderr)
            print(res["output_tail"], file=sys.stderr)

    agg = summarize(all_rows)
    print("\n=== summary ===")
    for name, e in sorted(agg.items()):
        total = e["games"] or 1
        print(f"{name}: {e['win']}W {e['loss']}L {e['draw']}D {e['timeout']}T {e['forfeit']}F"
              f"  winrate={e['win'] / total:.0%}  games={e['games']}")
    (out_root / "matrix-summary.json").write_text(
        json.dumps({"aggregate": agg, "rows": all_rows}, indent=2) + "\n", encoding="utf-8")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
