"""Validate rolling views from the Ares seat. Read only completed TSV/JSONL pairs."""
import argparse
from collections import Counter
from pathlib import Path
import json
from check_economy import load


def windows(rows, distance=24):
    """No new orders and no lost requests = identifiable run-down of current debt."""
    if distance<=0:
        raise ValueError("expected a positive horizon")
    for i,(a,r) in enumerate(rows[:-distance]):
        b,s=rows[i+distance]
        if b["frame"]-a["frame"]!=distance*16:
            continue
        f=a["forecast"]
        isolated=all(a["production"][k]==b["production"][k] for k in (0,4))
        # Wallet error also includes subsequent spending, sales and variable deposits.
        err=f["free"]-int(s[1])
        paid=f["committed"]-b["forecast"]["committed"]
        yield isolated,err,paid,f["due"],int(r[1])-int(s[1]),f["shortfall"]


def audit(path):
    stats=Counter()
    for metrics in sorted(path.glob("*/ares.tsv")):
        log=metrics.with_name("ares.jsonl")
        if not log.exists() or not metrics.with_name("summary.json").exists():
            continue
        rows=[(json.loads(d),r.split("\t")) for d,r in zip(
            load(log).decode().splitlines(),load(metrics).decode().splitlines(),strict=True)]
        stats["games"]+=1
        for d,r in rows:
            if int(r[0])!=d["frame"]:
                raise ValueError("misaligned seat diagnostics")
            stats["views"]+=1
            stats["stalled_views"]+=int(d["forecast"]["stalled"]>0)
        for key,value in zip(("sent","seen","candidate","assigned","expired"),rows[-1][0]["production"],strict=True):
            stats[key]+=value
        for (a,r),(b,s) in zip(rows,rows[1:]):
            n=b["production"][2]-a["production"][2]
            if n>0:
                prior=Counter((r[2]+" "+r[3]).split())
                after=Counter((s[2]+" "+s[3]).split())
                codes={c.rsplit("-",1)[0] for c in r[8].split()}
                stats["candidate_count_supported"]+=min(n,sum((after-prior)[c] for c in codes))
        for idx,(isolated,err,paid,due,cash_delta,short) in enumerate(windows(rows)):
            stats["windows"]+=1
            if int(rows[idx][1][1])>=20 and not rows[idx][0]["forecast"]["stalled"]:
                low=min(int(r[1]) for _,r in rows[idx+1:idx+25])<20
                stats["forewarned" if short else "unwarned"]+=1
                if low:
                    stats["true_warning" if short else "missed_warning"]+=1
            stats["absolute_wallet_error"]+=abs(err)
            stats["early_warning"]+=int(short>0)
            if isolated and due>0:
                stats["fixed_requests"]+=1
                stats["debt_match"]+=int(due==paid)
                stats["under_reserved"]+=int(due<paid)
                stats["isolated_wallet_error"]+=abs(err)
                if cash_delta==paid:
                    stats["cash_tracks_debt"]+=1
                    stats["cash_exact"]+=int(due==cash_delta)
    return stats


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("runs",type=Path)
    result=audit(ap.parse_args().runs)
    if not result["games"]:
        raise SystemExit("need complete Ares diagnostics")
    print(dict(result))
