#!/usr/bin/env python3
"""Analyze a bottrace dump: for each step, which produce candidates were
offered, what did the bot's economy look like, and (crucially) did GAAIRC
ever appear. Answers the radar-transition question from real match data.

Usage: python tools/trace-analyze.py runs/bottrace [--bot HASH]
"""
import json
import sys
from collections import Counter
from pathlib import Path

def main() -> int:
    trace_dir = Path(sys.argv[1] if len(sys.argv) > 1 else "runs/bottrace")
    files = sorted(trace_dir.glob("*.json"))
    # group by bot hash suffix
    bots = {}
    for f in files:
        step, _, h = f.stem.partition("-")
        bots.setdefault(h, []).append(f)
    for h, fs in sorted(bots.items()):
        print(f"== bot {h}: {len(fs)} steps")
        produce_counter = Counter()
        gaairc_steps = []
        cash_series = []
        lanes_series = []
        first_seen = {}
        for f in fs:
            obs = json.loads(f.read_text())
            step = int(f.stem.split("-")[0])
            acts = obs.get("actions") or []
            produces = [a for a in acts if a.get("kind") == "produce"]
            for a in produces:
                t = a.get("type")
                produce_counter[t] += 1
                first_seen.setdefault(t, step)
                if t == "GAAIRC":
                    gaairc_steps.append(step)
            eco = obs.get("economy") or {}
            cash_series.append((step, eco.get("credits")))
        print("  produce types offered ever:", sorted(t for t in produce_counter if t))
        print("  GAAIRC offered at steps:", gaairc_steps[:10], ("..." if len(gaairc_steps) > 10 else ""))
        print("  first-seen step per type:", dict(sorted(first_seen.items(), key=lambda kv: kv[1])))
        # cash distribution
        if cash_series:
            vals = [c for _, c in cash_series if isinstance(c, int)]
            if vals:
                print(f"  cash min/avg/max: {min(vals)}/{sum(vals)//len(vals)}/{max(vals)}")
                over = [c for c in vals if c >= 1060]
                print(f"  steps with cash>=1060: {len(over)} of {len(vals)}")
    return 0

if __name__ == "__main__":
    sys.exit(main())
