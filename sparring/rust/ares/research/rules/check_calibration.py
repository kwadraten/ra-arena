"""Summarize only completed Ares seat diagnostics. See CALIBRATION.md."""
from collections import Counter
from pathlib import Path
import argparse
import json


def inspect(row):
    if len(row)!=7 or any(not isinstance(v,int) or v<0 for v in row):
        raise ValueError("expected seven nonnegative counters")
    n,late,drop,excess,one,more,any_hits=row
    if late+drop>n or one+more+excess>drop or not one<=any_hits<=drop-excess:
        raise ValueError("inconsistent window counts")
    return dict(tracked=n,early=late,no_confirmed_change=n-drop-late,
                positive=drop,above_upper=excess,one=one,above_one=more,
                compatible=any_hits,incompatible=drop-any_hits)


def summarize(folder):
    total=Counter()
    rejected=Counter()
    windows=[Counter() for _ in range(4)]
    examples={}
    for path in sorted(folder.glob("*/ares.jsonl")):
        if not path.with_name("summary.json").exists():
            continue
        if path.stat().st_size>64*1024**2:
            raise ValueError("oversized diagnostics")
        last=None
        with path.open(encoding="utf-8") as f:
            for line in f:
                if len(line)>262144:
                    raise ValueError("oversized row")
                data=json.loads(line)
                last=data.get("calibration")
                if not last:
                    continue
                for u,target,elapsed,damage,upper,lo,hi,late in last["examples"]:
                    if not late and lo>0:
                        tag="one" if lo<=damage<=hi else "multiple" if damage<lo<=upper else "other"
                        examples.setdefault(tag,(path.parent.name,data["frame"],u,target,elapsed,damage,upper,lo,hi))
        if last:
            total["games"]+=1
            for key in ("ordered","started","pending"):
                total[key]+=last[key]
            rejected.update(last["dropped"])
            for counter,values in zip(windows,last["windows"],strict=True):
                counter.update(inspect(values))
    if not total["games"]:
        raise ValueError("need completed Ares runs with calibration enabled")
    return dict(total=total,excluded=rejected,windows=windows,examples=examples)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder",type=Path)
    print(json.dumps(summarize(p.parse_args().folder),ensure_ascii=False))
