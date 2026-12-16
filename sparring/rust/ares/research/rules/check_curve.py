"""Verify stock, uninterrupted opening costs against cash_probe CSVs; no fitting."""
import argparse
import csv
import json
from pathlib import Path

from check_economy import load
from economy import Queue, curve, stock_rate
from rules_model import parse


def check(rows, rules):
    """Compare two sampling conventions from order until first legal placement."""
    if not rows or any(int(r["frame"]) != 16*i for i,r in enumerate(rows)):
        raise ValueError("irregular or empty observation series")
    requests = [r for r in rows if r["order"] in ("produce","place")]
    if [r["order"] for r in requests] != ["produce","place"]*2:
        raise ValueError("expected two isolated builds")
    reports = []
    for p, end in zip(requests[::2],requests[1::2]):
        start = int(p["frame"])
        elapsed = int(end["frame"]) - start
        initial = int(p["credits"])
        code = p["product"]
        q = Queue(int(rules[code]["cost"]), stock_rate(rules,code))
        if initial < q.cost or elapsed <= 0:
            raise ValueError("need uninterrupted production")
        # Predict from the order and configuration, never from a later balance.
        prediction = curve(initial,[q],[],54*q.period)
        paid = [(t,b) for t,_,_,b,_ in prediction["attempts"]]
        ready = 16*((prediction["finished"][0][0]//16)+1)
        samples = 0
        ties, errors = [], []
        for row in rows:
            dt = int(row["frame"]) - start
            if not 0 <= dt <= elapsed:
                continue
            samples += 1
            actual = int(row["credits"])
            before = next((b for t,b in reversed(paid) if t < dt),initial)
            inclusive = next((b for t,b in reversed(paid) if t <= dt),initial)
            if inclusive != actual:
                ties.append(dt)
            if before != actual:
                errors.append([dt,before,actual])
        reports.append(dict(code=code,period=q.period,expected_place=ready,actual_place=elapsed,
                            samples=samples,inclusive_errors=ties,strict_errors=errors))
    return reports


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("ini",type=Path)
    cli.add_argument("batches",type=Path,nargs="+")
    args=cli.parse_args()
    rules=parse(load(args.ini))[0]
    total=wrong=inclusive=place=builds=0
    for batch in args.batches:
        files = sorted(batch.glob("*/probe.csv"))
        if not files:
            cli.error(f"no probe CSV in {batch}")
        for f in files:
            with f.open(encoding="utf8") as stream:
                rows=list(csv.DictReader(stream))
            result=json.loads((f.parent/"match/results.jsonl").read_text(encoding="utf-8-sig"))
            if result["faults"] or len(rows)!=result["decisions"]:
                cli.error(f"partial capture in {f}")
            for report in check(rows,rules):
                print(f.parent.name,json.dumps(report))
                builds+=1
                total+=report["samples"]
                wrong+=len(report["strict_errors"])
                inclusive+=len(report["inclusive_errors"])
                place+=int(report["expected_place"]!=report["actual_place"])
    print(dict(builds=builds,samples=total,inclusive_errors=inclusive,strict_errors=wrong,
               first_place_errors=place))
    return int(bool(wrong or place))


if __name__=="__main__":
    raise SystemExit(main())
