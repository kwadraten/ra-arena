"""Same-seat extension audit. From Ares: python -B research/rules/check_extension.py
../../../runs/NAME/0000/ares.jsonl. Only for --record-economy runs.
The matching orders could also come from other planners. Require ablation
before attributing an outcome. Sites are observed assets, not confirmed causality.
"""
import argparse
from collections import Counter
import json
from pathlib import Path


def audit(rows):
    stages, requested, submitted, bias, applied = (Counter() for _ in range(5))
    pending, confirmed, proposals = [], [], []
    last = None
    trials = 0
    for n, row in enumerate(rows):
        if row["frame"] != 16*n:
            raise ValueError("incomplete interval")
        last = n*16
        diag = row["extension"]
        ledger = row["ledger"]
        assets = {tuple(v[:3]) for v in ledger["assets"]}
        for order in pending.copy():
            frame, site, aligned = order
            if site in assets:
                confirmed.append([frame,last,*site,aligned])
                pending.remove(order)
            elif last-frame>128:
                pending.remove(order)
        reason = diag["reason"]
        stages[reason or "off"] += 1
        trials=max(trials,diag["trials"])
        if trials>2048:
            raise ValueError("projection budget exceeded")
        planned = diag["request"]
        if planned:
            code=planned[1]
            requested[code]+=1
            if not proposals or proposals[-1][1:3]!=[code,diag["goal"]]:
                proposals.append([last,code,diag["goal"],diag["net"],diag["path"]])
        choices={tuple(b[:3]) for b in diag["picks"]}
        bias.update(k[0] for k in choices)
        for op, code, x, y in ledger["build"]:
            if op=="produce" and planned and code==planned[1]:
                submitted[code]+=1
            elif op=="place":
                site=(code,x,y)
                if site in choices:
                    applied[code]+=1
                if site not in assets and not any(site==v[1] for v in pending):
                    pending.append((last,site,site in choices))
    return dict(last=last,stages=dict(stages),max_trials=trials,proposal_changes=proposals[:40],
                request_frames=dict(requested),matching_produce=dict(submitted),
                bias_frames=dict(bias),matching_place=dict(applied),
                confirmed=confirmed)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("jsonl",type=Path)
    with p.parse_args().jsonl.open(encoding="utf8") as f:
        print(json.dumps(audit(json.loads(r) for r in f)))
