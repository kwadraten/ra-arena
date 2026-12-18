#!/usr/bin/env python3
"""Run and summarize the engine-simulated duel matrix.

Usage:
  duel-matrix.py run [--mode 1v1|5v5] --out DIR [--shards N] [--game-dir PATH]
  duel-matrix.py report --dir DIR [--markdown PATH] [--json PATH] [--csv-dir DIR]

The driver binary is engines/vera/host/examples/duel_matrix.rs built with:
  cargo build --release --example duel_matrix -p ra-arena-vera
Results are JSONL shards under DIR/shards; reports never edit shard data.
"""
import argparse
import csv
import json
import math
import os
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path


def load_records(directory):
    records = {}
    duplicates = 0
    for path in sorted(Path(directory).glob("shards/*.jsonl")):
        with path.open(encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    row = json.loads(line)
                except json.JSONDecodeError:
                    continue
                key = row.get("key")
                if not key:
                    continue
                if key in records:
                    duplicates += 1
                records[key] = row
    return list(records.values()), duplicates


def rank_label(rank):
    return {0: "Rookie(0)", 1: "Veteran(1)", 3: "Elite(3)"}.get(rank, str(rank))


def ratios(row):
    a = row.get("a_lost_credits")
    b = row.get("b_lost_credits")
    if a is None or b is None:
        return None
    if abs(a - b) <= 1e-9:
        return 1.0
    if abs(a) <= 1e-9:
        return float("inf")
    if abs(b) <= 1e-9:
        return 0.0
    return b / a


def outcome(row):
    a = row.get("a_lost_credits")
    b = row.get("b_lost_credits")
    if a is None or b is None:
        return 0
    if a + 1e-9 < b:
        return 1
    if b + 1e-9 < a:
        return -1
    return 0


def log_ratio(row):
    r = ratios(row)
    if r is None:
        return None
    if math.isinf(r):
        return 6.0
    r = max(1e-6, r)
    return max(-6.0, min(6.0, math.log(r)))


def summarize(records):
    by_key = {(r["mode"], r.get("rank"), r.get("a"), r.get("b")): r for r in records}
    summary = {}
    for mode in sorted({r["mode"] for r in records if "mode" in r}):
        mrecs = [r for r in records if r.get("mode") == mode]
        ranks = sorted({r.get("rank") for r in mrecs if r.get("rank") is not None})
        status_counts = Counter(r.get("status", "missing") for r in mrecs)
        reason_counts = Counter(
            (r.get("status", "missing"), r.get("end_reason", ""), r.get("reason", ""))
            for r in mrecs
        )
        units = sorted({r["a"] for r in mrecs if "a" in r} | {r["b"] for r in mrecs if "b" in r})
        rank_summary = {}
        for rank in ranks:
            rrecs = [r for r in mrecs if r.get("rank") == rank]
            good = [
                r
                for r in rrecs
                if r.get("status") != "no_valid_attack_order" and ratios(r) is not None
            ]
            per_unit = {}
            for unit in units:
                as_a = [r for r in good if r.get("a") == unit]
                as_b = [r for r in good if r.get("b") == unit]
                logs = []
                wins = losses = draws = 0
                for r in as_a:
                    lr = log_ratio(r)
                    if lr is not None:
                        logs.append(lr)
                    o = outcome(r)
                    wins += int(o > 0)
                    losses += int(o < 0)
                    draws += int(o == 0)
                for r in as_b:
                    lr = log_ratio(r)
                    if lr is not None:
                        logs.append(-lr)
                    o = outcome(r)
                    wins += int(o < 0)
                    losses += int(o > 0)
                    draws += int(o == 0)
                n = wins + losses + draws
                per_unit[unit] = {
                    "games": n,
                    "wins": wins,
                    "losses": losses,
                    "draws": draws,
                    "win_rate": round((wins + 0.5 * draws) / n, 4) if n else None,
                    "mean_log_exchange": round(sum(logs) / len(logs), 4) if logs else None,
                }
            ranking = sorted(
                units,
                key=lambda u: (
                    -(per_unit[u]["win_rate"] if per_unit[u]["win_rate"] is not None else -1),
                    -(per_unit[u]["mean_log_exchange"] if per_unit[u]["mean_log_exchange"] is not None else -99),
                    u,
                ),
            )
            rank_summary[str(rank)] = {
                "label": rank_label(rank),
                "records": len(rrecs),
                "finished": sum(r.get("status") == "finished" for r in rrecs),
                "engageable": len(good),
                "units": per_unit,
                "ranking": ranking,
            }

        reversals = []
        pairs = sorted({tuple(sorted((r["a"], r["b"]))) for r in mrecs if "a" in r and "b" in r})
        for a, b in pairs:
            if a == b:
                continue
            direction = {}
            for rank in ranks:
                x = by_key.get((mode, rank, a, b))
                y = by_key.get((mode, rank, b, a))
                vals = []
                if x and ratios(x) is not None:
                    vals.append(log_ratio(x))
                if y and ratios(y) is not None:
                    lr = log_ratio(y)
                    if lr is not None:
                        vals.append(-lr)
                if vals:
                    direction[rank] = sum(vals) / len(vals)
            for i, r0 in enumerate(ranks):
                for r1 in ranks[i + 1:]:
                    v0 = direction.get(r0)
                    v1 = direction.get(r1)
                    if v0 is None or v1 is None:
                        continue
                    if abs(v0) < 0.01 or abs(v1) < 0.01:
                        continue
                    if (v0 > 0) == (v1 > 0):
                        continue
                    reversals.append({
                        "pair": [a, b],
                        "from_rank": r0,
                        "to_rank": r1,
                        "from_log_exchange_a_over_b": round(v0, 4),
                        "to_log_exchange_a_over_b": round(v1, 4),
                        "from_exchange_a_over_b": round(math.exp(v0), 4),
                        "to_exchange_a_over_b": round(math.exp(v1), 4),
                        "from_favored": a if v0 > 0 else b,
                        "to_favored": a if v1 > 0 else b,
                    })

        summary[mode] = {
            "records": len(mrecs),
            "units": units,
            "ranks": ranks,
            "status_counts": dict(status_counts),
            "reason_counts": {
                " | ".join(k): v for k, v in sorted(reason_counts.items(), key=lambda kv: (-kv[1], kv[0]))
            },
            "by_rank": rank_summary,
            "star_reversals": reversals,
        }
    return summary


def matrix_rows(records, mode, rank):
    units = sorted({r["a"] for r in records if r.get("mode") == mode and r.get("rank") == rank}
                   | {r["b"] for r in records if r.get("mode") == mode and r.get("rank") == rank})
    by = {(r["a"], r["b"]): r for r in records if r.get("mode") == mode and r.get("rank") == rank}
    return units, by


def write_reports(summary, records, args):
    if args.json:
        Path(args.json).write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    if args.csv_dir:
        out = Path(args.csv_dir)
        out.mkdir(parents=True, exist_ok=True)
        for mode, info in summary.items():
            for rank in info["ranks"]:
                units, by = matrix_rows(records, mode, rank)
                with (out / f"matrix-{mode}-rank{rank}.csv").open("w", newline="", encoding="utf-8") as f:
                    w = csv.writer(f)
                    w.writerow(["A\\B"] + units)
                    for a in units:
                        row = [a]
                        for b in units:
                            rec = by.get((a, b))
                            if rec is None:
                                row.append("")
                            elif rec.get("ratio_b_over_a_kind") == "inf":
                                row.append("inf")
                            elif rec.get("ratio_b_over_a") is None:
                                row.append(f"n/a({rec.get('status')})")
                            else:
                                row.append(f"{rec['ratio_b_over_a']:.3f}")
                        w.writerow(row)
                with (out / f"summary-{mode}-rank{rank}.csv").open("w", newline="", encoding="utf-8") as f:
                    w = csv.writer(f)
                    w.writerow(["unit", "games", "wins", "losses", "draws", "win_rate", "mean_log_exchange"])
                    for u in info["by_rank"][str(rank)]["ranking"]:
                        row = info["by_rank"][str(rank)]["units"][u]
                        w.writerow([u, row["games"], row["wins"], row["losses"], row["draws"],
                                    row["win_rate"], row["mean_log_exchange"]])
    if args.markdown:
        lines = ["# Engine-simulated duel matrix", ""]
        lines.append("Exchange ratio is `B lost credits / A lost credits`; values above 1 favor A.")
        lines.append("Star reversals use the mean log exchange over both spawn orientations with a 1% dead band.")
        lines.append("")
        for mode, info in summary.items():
            lines.append(f"## {mode}")
            lines.append("")
            lines.append(f"- Records: {info['records']} across {len(info['units'])} units, ranks {info['ranks']}.")
            lines.append(f"- Status counts: `{info['status_counts']}`")
            nonfinished = {k: v for k, v in info["status_counts"].items()
                           if k not in ("finished", "no_valid_attack_order")}
            if nonfinished:
                lines.append(f"- Timeouts/other: `{nonfinished}`")
            lines.append(f"- Non-engageable pairs (no valid attack order): {info['status_counts'].get('no_valid_attack_order', 0)}")
            lines.append(f"- Star-rank reversals: {len(info['star_reversals'])} unordered pairs")
            lines.append("")
            for rank in info["ranks"]:
                rs = info["by_rank"][str(rank)]
                lines.append(f"### {mode} {rs['label']}")
                lines.append("")
                lines.append(f"Finished: {rs['finished']}/{rs['records']} "
                             f"(engageable with result: {rs['engageable']}/{rs['records']})")
                lines.append("")
                lines.append("| rank | unit | games | wins | losses | draws | win rate | mean log exchange |")
                lines.append("| --- | --- | --- | --- | --- | --- | --- | --- |")
                for i, u in enumerate(rs["ranking"][:20], 1):
                    row = rs["units"][u]
                    lines.append(f"| {i} | {u} | {row['games']} | {row['wins']} | {row['losses']} | {row['draws']} | "
                                 f"{row['win_rate']} | {row['mean_log_exchange']} |")
                lines.append("")
            lines.append("### Star reversals")
            lines.append("")
            if info["star_reversals"]:
                lines.append("| pair | ranks | exchange A/B before | after | favored before | favored after |")
                lines.append("| --- | --- | --- | --- | --- | --- |")
                for r in info["star_reversals"][:80]:
                    lines.append(f"| {r['pair'][0]} vs {r['pair'][1]} | {rank_label(r['from_rank'])} -> {rank_label(r['to_rank'])} | "
                                 f"{r['from_exchange_a_over_b']} | {r['to_exchange_a_over_b']} | {r['from_favored']} | {r['to_favored']} |")
                if len(info["star_reversals"]) > 80:
                    lines.append(f"| ... | {len(info['star_reversals']) - 80} more in JSON | | | | |")
            else:
                lines.append("No reversals above the 1% dead band.")
            lines.append("")
        Path(args.markdown).write_text("\n".join(lines), encoding="utf-8")


def report(args):
    records, duplicates = load_records(args.dir)
    if not records:
        raise SystemExit(f"no JSONL records under {args.dir}/shards")
    summary = summarize(records)
    write_reports(summary, records, args)
    print(f"loaded {len(records)} records ({duplicates} duplicate keys overwritten)")
    for mode, info in summary.items():
        print(f"{mode}: {info['records']} records, {len(info['units'])} units, "
              f"statuses={info['status_counts']}, reversals={len(info['star_reversals'])}")


def run(args):
    root = Path(__file__).resolve().parents[1]
    exe = root / "target" / "release" / "examples" / "duel_matrix.exe"
    if not exe.exists():
        raise SystemExit(f"missing {exe}; build with cargo build --release --example duel_matrix -p ra-arena-vera")
    env = os.environ.copy()
    if args.game_dir:
        env["RA_ARENA_GAME_DIR"] = args.game_dir
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    if args.shards < 1:
        raise SystemExit("--shards must be >= 1")
    procs = []
    logs = []
    for i in range(args.shards):
        log_path = out / f"{args.mode}-shard-{i}.log"
        log = log_path.open("w", encoding="utf-8")
        cmd = [str(exe), "--mode", args.mode, "--out", str(out), "--shard-count", str(args.shards),
               "--shard-index", str(i), "--quiet"]
        if args.ranks:
            cmd += ["--ranks", args.ranks]
        if args.types:
            cmd += ["--types", args.types]
        if args.max_frames:
            cmd += ["--max-frames", str(args.max_frames)]
        if args.stall_frames:
            cmd += ["--stall-frames", str(args.stall_frames)]
        procs.append(subprocess.Popen(cmd, cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT))
        logs.append(log)
    failed = []
    for i, p in enumerate(procs):
        code = p.wait()
        logs[i].close()
        if code != 0:
            failed.append((i, code))
    if failed:
        print(f"shards failed: {failed}", file=sys.stderr)
        raise SystemExit(1)
    print(f"completed {args.shards} shard(s) into {out}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_run = sub.add_parser("run")
    p_run.add_argument("--mode", default="1v1")
    p_run.add_argument("--out", required=True)
    p_run.add_argument("--shards", type=int, default=8)
    p_run.add_argument("--game-dir")
    p_run.add_argument("--ranks")
    p_run.add_argument("--types")
    p_run.add_argument("--max-frames", type=int)
    p_run.add_argument("--stall-frames", type=int)
    p_run.set_defaults(func=run)
    p_rep = sub.add_parser("report")
    p_rep.add_argument("--dir", required=True)
    p_rep.add_argument("--markdown")
    p_rep.add_argument("--json")
    p_rep.add_argument("--csv-dir")
    p_rep.set_defaults(func=report)
    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
