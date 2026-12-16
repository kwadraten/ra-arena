"""Invert public Ares queue percentages. Offline first-build calibration only."""
import argparse
from collections import Counter
from pathlib import Path
from atlas import ROOT
from check_economy import load
from production_clock import rate
from rules_model import parse


def stage(percent):
    p = (54*percent+99)//100
    if not 0 <= percent <= 100 or p*100//54 != percent:
        raise ValueError("not a projected 54-step percentage")
    return p


def remaining(quote,progress):
    if quote<0 or not 0<=progress<=54:
        raise ValueError("bad price or stage")
    n = max(53-progress,0)
    base,r = divmod(quote,53)
    return n*base+min(n,r)


def due_window(quote,pct,period,horizon):
    """Best/worst future payments given an unknown phase and no cash shortage."""
    if not 1<=period<=255 or horizon<0:
        raise ValueError("bad clock")
    p=stage(pct)
    def due(steps):
        return remaining(quote,p)-remaining(quote,min(54,p+steps))
    return due(horizon//period),due((horizon+period-1)//period)


def opening(rows,rules):
    found=False
    flags = Counter()
    for row in rows:
        tick,cash = int(row[0]),int(row[1])
        if not found:
            if not row[4].startswith("produce-"):
                continue
            code = row[4].split()[0][8:]
            r = rate(rules,code,1,0,0)
            quote = int(rules[code]["cost"])
            start,wallet = tick,cash
            found=True
            continue
        if not row[8].startswith(code+"-"):
            break
        p=stage(int(row[8].split()[0].split("-")[1]))
        flags["samples"]+=1
        flags["cash_ok"]+=cash==wallet-quote+remaining(quote,p)
        for lag in (0,1,2,16):
            flags[f"phase_{lag}"]+=min(54,max(0,(tick-start-lag)//r))==p
        if p==54:
            flags["completed"]+=1
            break
    return flags


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs",nargs="+",type=Path)
    args=parser.parse_args()
    rules=parse(load(ROOT/"ini/rulesmd.ini"))[0]
    for path in args.runs:
        stats=Counter()
        for f in sorted(path.glob("*/ares.tsv")):
            rows=load(f).decode("utf-8-sig").splitlines()
            stats.update(opening((r.split("\t") for r in rows),rules))
        print(path.name,stats)
