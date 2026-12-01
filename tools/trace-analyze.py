#!/usr/bin/env python3
"""Summarize offered production actions and economy from RA Arena own-view trace JSONL.

Usage: python tools/trace-analyze.py PATH_TO_TRACE.jsonl [ANOTHER_TRACE.jsonl ...]
Find each trace path in the corresponding results.jsonl row's traceFiles array.
"""
import argparse
import json
from collections import Counter
from pathlib import Path


def analyze(path: Path) -> None:
    produce_counter = Counter()
    gaairc_steps = []
    credits = []
    first_seen = {}
    steps = 0
    with path.open(encoding='utf-8-sig') as trace:
        for line in trace:
            row = json.loads(line)
            if row.get('type') != 'step':
                continue
            obs = row['observation']
            step = row['step']
            steps += 1
            for action in obs.get('actions') or []:
                if action.get('kind') != 'produce' or not (unit_type := action.get('type')):
                    continue
                produce_counter[unit_type] += 1
                first_seen.setdefault(unit_type, step)
                if unit_type == 'GAAIRC' and (not gaairc_steps or gaairc_steps[-1] != step):
                    gaairc_steps.append(step)
            cash = (obs.get('economy') or {}).get('credits')
            if isinstance(cash, int):
                credits.append(cash)
    if not steps:
        raise ValueError(f'{path}: no trace step observations')
    print(f'== {path}: {steps} steps')
    print('  produce types offered:', dict(sorted(produce_counter.items())))
    print('  GAAIRC offered at steps:', gaairc_steps[:10], '...' if len(gaairc_steps) > 10 else '')
    print('  first-seen step per type:', dict(sorted(first_seen.items(), key=lambda kv: kv[1])))
    if credits:
        print(f'  cash min/avg/max: {min(credits)}/{sum(credits)//len(credits)}/{max(credits)}')
        print(f'  steps with cash>=1060: {sum(c >= 1060 for c in credits)} of {len(credits)}')


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('trace', type=Path, nargs='+')
    args = parser.parse_args()
    for path in args.trace:
        try:
            analyze(path)
        except (OSError, ValueError, KeyError) as exc:
            parser.exit(1, f'{exc}\n')


if __name__ == '__main__':
    main()
