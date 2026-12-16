"""Offline paired-seat economic event study, only after results are sealed.
python -B research/verification/impact.py --run ../../../runs/ares-ledger-a --window 384 --out ../../../runs/ares-ledger-a/impact.json
No observation or opponent log is ever streamed into a live match.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median

from openings import ROOT
from league import PLANNERS, write

STEP=16
LIMIT=200000//STEP+1
YARDS={"GACNST","NACNST","YACNST"}
REFS={"GAREFN","NAREFN","YAREFN"}
LANES={"building","vehicle","infantry","aircraft","naval","defense"}
VALID={"win","loss","draw","timeout"}


def kind(row):
    code,_,_,_,power,lane,income,delay=row
    if code=="CAOILD" or income>0 and delay>0:
        return "oil"
    if code in YARDS:
        return "yard"
    if code in REFS:
        return "refinery"
    if lane=="vehicle":
        return "factory"
    if lane=="infantry":
        return "barracks"
    if power>0:
        return "power"
    if lane:
        return lane
    return None


def read(path):
    logs=[]
    if path.stat().st_size>256*1024*1024:
        raise ValueError("oversize seat log")
    with path.open(encoding="utf8") as f:
        for n,line in enumerate(f):
            if len(line)>1024*1024 or n>=LIMIT:
                raise ValueError("oversize snapshot")
            o=json.loads(line)
            s=o["ledger"]
            if o["frame"]!=n*STEP or s["schema"]!=1:
                raise ValueError("missing or reordered observation")
            for k in ("balance","output","drain"):
                if type(s.get(k))!=int:
                    raise ValueError("missing public economy")
            if len(s["assets"])>1024:
                raise ValueError("asset limit")
            by_cell={tuple(a[:3]):a for a in s["assets"]}
            if len(by_cell)!=len(s["assets"]):
                raise ValueError("ambiguous structure anchor")
            s["sites"]=by_cell
            s["delivered"]=o["production"][2]
            logs.append(s)
    if not logs:
        raise ValueError("empty log")
    return logs


def stage(p):
    if type(p) is not int or not 0<=p<=100:
        return None
    i=(54*p+99)//100
    return i if 100*i//54==p else None


def lane_step(old,new,lane):
    def head(s):
        return next((q for q in s["queues"] if q[0]==lane and q[3] in ("building","paused","ready")),None)
    a,b=head(old),head(new)
    if not (a and b and a[1]==b[1]):
        return 0,0
    x,y=stage(a[2]),stage(b[2])
    # Lower bound only. Do not invent work across a cancellation, wrap or replacement.
    if x is None or y is None or not x<=y<=x+STEP:
        return 0,0
    return y-x,1


def metrics(rows,lane):
    n=len(rows)-1
    work=[lane_step(a,b,lane) for a,b in zip(rows,rows[1:])]
    return dict(cash_change=rows[-1]["balance"]-rows[0]["balance"],
                min_balance=min(s["balance"] for s in rows),
                deficit_frames=STEP*sum(s["output"]<s["drain"] for s in rows[:-1]),
                paused_frames=STEP*sum(any(q[0]==lane and q[3]=="paused" for q in s["queues"]) for s in rows[:-1]),
                active_frames=STEP*sum(any(q[0]==lane and q[3]=="building" for q in s["queues"]) for s in rows[:-1]),
                steps=sum(t for t,_ in work),comparable=sum(c for _,c in work),samples=n,
                deliveries=rows[-1]["delivered"]-rows[0]["delivered"])


def classify(own,foe,key,k,n):
    # Attribute an instruction, never infer its success from a disappearance alone.
    start=max(0,k-max(n,640//STEP))
    self_orders={a[0] for row in own[max(k-8,0):k+1] for a in row["intents"] if tuple(a[1:4])==key}
    hits=[j for j in range(start,k) for a in foe[j]["intents"]
          if a[0] in ("attack","force_attack") and tuple(a[1:4])==key]
    if "sell" in self_orders:
        return "sale_requested",hits
    if "undeploy" in self_orders:
        return "redeploy_requested",hits
    if any(key in r["sites"] for r in foe[k:k+3]):
        return "ownership_change",hits
    return ("attack_link" if hits else "unattributed"),hits


def events(own,foe,window=384):
    n=window//STEP
    if n<1 or n*STEP!=window:
        raise ValueError("window must be positive multiple of 16")
    if abs(len(own)-len(foe))>1:
        raise ValueError("seat horizons do not match")
    size=min(len(own),len(foe))
    changes=[]
    for k in range(1,size):
        prev,cur=own[k-1]["sites"],own[k]["sites"]
        for key in prev.keys()^cur.keys():
            item=prev.get(key,cur.get(key))
            if kind(item):
                changes.append((k,key,kind(item),key in prev))
    out=[]
    for k,key,topic,loss in sorted(changes):
        if not loss:
            continue
        a,b=own[k-1],own[k]
        prev=a["sites"][key]
        reason,hits=classify(own,foe,key,k,n)
        lane=prev[5] if prev[5] in LANES else "vehicle"
        siblings=lambda s:sum(kind(asset)==topic for asset in s["assets"])
        mixed=[(j*STEP,site[0],"lost" if lost else "added") for j,site,what,lost in changes
               if (j!=k or key!=site) and k-n<=j<=k+n]
        event=dict(at=k*STEP,site=key,topic=topic,relationship=reason,orders=len(hits),
                   last_attack=hits[-1]*STEP if hits else None,health_before=prev[3],
                   other_changes=mixed,remaining=siblings(b),balance_before=a["balance"],
                   balance_after=b["balance"],margin_before=a["output"]-a["drain"],
                   margin_after=b["output"]-b["drain"],lane=lane,
                   complete=k>n and k+n<size)
        if topic=="oil" and prev[7]>0:
            event["nominal_income_gap"]=[window//prev[7]*prev[6],-(-window//prev[7])*prev[6]]
        if event["complete"]:
            before=metrics(own[k-1-n:k],lane)
            after=metrics(own[k:k+1+n],lane)
            event.update(before=before,after=after,difference={x:after[x]-before[x] for x in before})
        out.append(event)
    return out


def summarize(rows):
    groups=defaultdict(list)
    for r in rows:
        groups[(r["defender"],r["topic"])].append(r)
    result=[]
    for (seat,topic),group in sorted(groups.items()):
        linked=[r for r in group if r["relationship"]=="attack_link"]
        complete=[r for r in linked if r["complete"]]
        isolated=[r for r in complete if not r["other_changes"]]
        def indicators(sample):
            keys=("cash_change","deficit_frames","active_frames","steps","deliveries")
            return {k:median(r["difference"][k] for r in sample) for k in keys} if sample else None
        result.append(dict(defender=seat,topic=topic,losses=len(group),linked=len(linked),
             complete=len(complete),isolated=len(isolated),median_delta=indicators(complete),
             isolated_median_delta=indicators(isolated)))
    return result


def study(path,window):
    summary=json.loads((path/"summary.json").read_text(encoding="utf8"))
    inputs=json.loads((path/"inputs.json").read_text(encoding="utf8"))
    if inputs.get("interval")!=STEP or not inputs.get("record_economy") or not inputs.get("judge_revision"):
        raise ValueError("requires a pinned 16-frame ledger experiment")
    all_events=[]
    rejected=[]
    for row in summary["rows"]:
        opp=row["opponent"]
        if opp not in PLANNERS or row["outcome"] not in VALID:
            rejected.append(row["index"])
            continue
        d=path/f'{row["index"]:04d}'
        snapshots={"ares":read(d/"ares.jsonl"),"reference":read(d/(opp+".jsonl"))}
        for seat,other in [("reference","ares"),("ares","reference")]:
            for event in events(snapshots[seat],snapshots[other],window):
                event.update(index=row["index"],defender=seat,swap=row["swap"])
                all_events.append(event)
    return dict(schema=1,window=window,judge=inputs["judge_revision"],focus=inputs.get("focus"),
                public_defender=inputs.get("public_defender"),excluded_matches=rejected,
                groups=summarize(all_events),events=all_events)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run",type=Path,required=True)
    parser.add_argument("--window",type=int,default=384)
    parser.add_argument("--out",type=Path,required=True)
    args=parser.parse_args()
    d=args.run.resolve()
    if not d.is_relative_to((ROOT/"runs").resolve()) or not args.out.resolve().is_relative_to(d):
        parser.error("use a sealed run and a new output file below it")
    report=study(d,args.window)
    write(args.out,report)
    for g in report["groups"]:
        print(g["defender"],g["topic"],g["losses"],g["linked"],g["complete"],g["isolated"],g["median_delta"])


if __name__=="__main__":
    main()
