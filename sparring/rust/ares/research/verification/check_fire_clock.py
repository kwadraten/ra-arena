"""After the match, validate one stationary MTNK observing one damaged NAHAND.

Generate each --fixture from calibration_fixture.CALIBRATION using league.py with
--opponent script --side 0 --enemy-side 6 --ablate fronts --seed 42
--entry direct --mode yr:battle --no-shroud --record-economy --frames 320
--out ../../../runs/ares-cal-fit-near-b (substitute each fixture name).
Then python -B research/verification/check_fire_clock.py ../../../runs --suffix=-b
Only the attacker's public snapshots are used.
"""
from argparse import ArgumentParser
from collections import Counter
import json
from pathlib import Path
from statistics import median

from calibration_fixture import CALIBRATION, TARGET
from interventions import load, fingerprint

# Stock MTNK 105mm, 65 * AP 45% vs NAHAND steel, Strength 500.
DAMAGE, PERIOD, FULL = 29, 60, 500
WINDOW = (16,32,48,64)


def compatible(hp):
    """Enemy percentage is floored to five-point buckets."""
    if hp not in range(0,101,5):
        raise ValueError("invalid public bucket")
    return max(1,hp*5), min(FULL,hp*5+24)


def sample(row):
    ledger = row["ledger"]
    sources = [u for u in ledger["runners"] if u[0]=="MTNK"]
    sites = [s for s in ledger["sites"] if tuple(s[:3])==TARGET]
    if len(sources)!=1 or len(sites)!=1 or ledger["units"].get("MTNK")!=1:
        return None
    return tuple(sources[0][1:3]), sites[0][3]


def extract(rows):
    """Count only complete, non-overlapping 64-frame windows.

    Start at a submitted order which passed the runtime isolation filter.
    Any intervening ambiguity drops the window. Reorders can be followed by
    automatic fire, so subsequent windows do not estimate initial latency.
    """
    if any(row["frame"]!=i*16 for i,row in enumerate(rows)):
        raise ValueError("unsynchronized input")
    accepted, dropped, events = [], Counter(), []
    first_order = None
    for i,row in enumerate(rows):
        led=row["ledger"]
        hits=[x for x in led["attacks"] if x[0]=="MTNK" and tuple(x[3:6])==TARGET]
        if not hits:
            continue
        opening=first_order is None
        if opening:
            first_order=i
        run=rows[i:i+5]
        if len(run)!=5:
            dropped["tail"]+=1
            continue
        cells=list(map(sample,run))
        if None in cells or len({v[0] for v in cells})!=1:
            dropped["movement_or_ambiguity"]+=1
            continue
        if len(hits)!=1 or tuple(hits[0][1:3])!=cells[0][0]:
            raise ValueError("order origin does not match observed tank")
        if any(r["ledger"]["attacks"] for r in run[1:-1]):
            dropped["reissue"]+=1
            continue
        if any(cells[j][1]>cells[j-1][1] for j in range(1,5)):
            dropped["healed"]+=1
            continue
        if not any(v[:3]==["MTNK","NAHAND",DAMAGE] for v in row["calibration"]["forecast"]):
            dropped["unconfirmed_start"]+=1
            continue
        observations=[]
        for j,r in enumerate(run[1:],1):
            examples=[s for s in r["calibration"]["examples"] if
                      s[:4]==["MTNK","NAHAND",16*j,DAMAGE] and not s[7]]
            if len(examples)!=1:
                break
            a,b=compatible(cells[0][1])
            c,d=compatible(cells[j][1])
            lo,hi=max(0,a-d),b-c
            if examples[0][5:7]!=[lo,hi]:
                raise ValueError("inconsistent public interval")
            observations.append((lo,hi))
        if len(observations)!=4:
            dropped["runtime_filter"]+=1
            continue
        delays=[dt for dt,(lo,_) in zip(WINDOW,observations) if lo>0]
        previous=accepted[-1] if accepted and accepted[-1]["frame"]+64==i*16 else None
        prior=[t for t in events if i*16-64<t<=i*16] if previous else []
        age=16*i-prior[0] if len(prior)==1 else None
        clock=row["calibration"].get("clock",{}).get("predictions",[])
        point=[p for p in clock if p[:2]==["MTNK","NAHAND"] and p[4] is not None]
        if len(point)>1:
            raise ValueError("ambiguous online prediction")
        online=point[0][4] if point else None
        accepted.append(dict(frame=16*i,opening=opening and i==1 and cells[0][1]==100,age=age,online=online,
                             delay=min(delays,default=None),intervals=observations))
        for j in range(1,5):
            if cells[j][1]<cells[j-1][1]:
                events.append(16*(i+j))
    gaps=[v-u for u,v in zip(events,events[1:]) if
          any(x["frame"]<u<=x["frame"]+64 and v<=x["frame"]+128
              and any(y["frame"]==x["frame"]+64 for y in accepted) for x in accepted)]
    return dict(accepted=accepted,dropped=dict(dropped),visible_drops=events,intervals=gaps)


def fit(dataset):
    # The comparison model shifts the first shot only. Keep the stock ROF.
    # Right-censored starts must never be silently discarded.
    seen=[w["delay"] for name,rr in dataset.items() if CALIBRATION[name][0]=="fit"
          for w in rr["accepted"] if w["opening"]]
    if len(seen)<2 or None in seen:
        raise ValueError("insufficient stationary calibration starts")
    return round(median(seen))-8


def evaluate(windows, lag, carry=False):
    errors=[]
    for w in windows:
        delay=w["online"] if lag is None else lag
        if carry and w["age"] is not None:
            delay=max(0,PERIOD-w["age"]-8)
        for elapsed,(lo,hi) in zip(WINDOW,w["intervals"],strict=True):
            n=max(0,1+(elapsed-1-delay)//PERIOD)
            errors.append(max(0,lo-n*DAMAGE,n*DAMAGE-hi))
    return dict(n=len(errors),outside=sum(e>0 for e in errors),
                mean_minimum_error=round(sum(errors)/len(errors),2) if errors else None)


def run(root,suffix):
    dataset={}
    reference=None
    for name in CALIBRATION:
        path=root/("ares-"+name+suffix)
        inputs,_=load(path)
        if (inputs["fixture"]!=name or inputs["ablate"]!=["fronts"]
                or len(inputs["tasks"])!=1 or inputs["tasks"][0][3]!="script"):
            raise ValueError("requires one matched stationary intervention per run")
        signature=fingerprint(inputs)
        del signature["fixture"],signature["sha256"]["fixture.map"]
        if reference is not None and signature!=reference:
            raise ValueError("unequal binaries, settings or tasks")
        reference=signature
        with (path/"0000/ares.jsonl").open(encoding="utf8") as f:
            dataset[name]=extract([json.loads(line) for line in f])
    lag=fit(dataset)
    scores={}
    for split in ("fit","test","oblique"):
        for initial in (True,False):
            windows=[w for name,r in dataset.items() if CALIBRATION[name][0]==split
                     for w in r["accepted"] if w["opening"]==initial]
            scores[split+("-first" if initial else "-subsequent")]=dict(
                immediate=evaluate(windows,0),shifted=evaluate(windows,lag),
                phase=evaluate(windows,lag,True))
        online=[w for name,r in dataset.items() if CALIBRATION[name][0]==split
                for w in r["accepted"] if w["online"] is not None]
        scores[split+"-online"]=dict(immediate=evaluate(online,0),actual=evaluate(online,None))
    return dict(runs=dataset,lag=lag,scores=scores)


if __name__=="__main__":
    parser=ArgumentParser(description=__doc__)
    parser.add_argument("root",type=Path)
    parser.add_argument("--suffix",required=True)
    args=parser.parse_args()
    print(json.dumps(run(args.root,args.suffix)))
