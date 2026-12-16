"""Postgame-only audit of two separate productive districts.

python -B research/verification/check_squads.py --run ../../../runs/on
--control ../../../runs/off. See squads_fixture.py for scenario flags.
The script seat is used only after a match. Command submission, local
assignment, motion and observed return are four different measurements.
A public track can break under ambiguity. Never stitch discontinuous IDs.
"""
import argparse
from collections import Counter
import json
from pathlib import Path

from impact import STEP,read
from interventions import load,fingerprint
from squads_fixture import SQUADS, DISTRICTS, GUARDS, waves

CENTERS=[group[0][1:] for group in DISTRICTS]
LIMIT=192


def dist(a,b):
    return (a[0]-b[0])**2+(a[1]-b[1])**2


def inside(position,side):
    return dist(position,CENTERS[side])<=15**2


def attackers(row,side):
    return [v for v in row["runners"] if v[0]=="HTNK" and inside(v[1:3],side)]


def frame(seconds_frames):
    return (seconds_frames+STEP-1)//STEP


def opening(own,other,name):
    if len(own)!=len(other) or len(own)<48:
        raise ValueError("short or unmatched district history")
    placed={tuple(v[1:4]) for row in own[4:6] for v in row["front"]}
    if not all(unit in placed for guard in GUARDS for unit in guard):
        raise ValueError("missing mixed garrison at frames 64-80")
    events=waves(name)
    start=frame(events[0][1])
    if any(r["units"].get("HTNK",0) for r in other[:start]):
        raise ValueError("attacker activated prematurely")
    for group in DISTRICTS:
        for site in group:
            if any(r["sites"].get(site,[None]*4)[3]!=100 for r in own[1:start+1]):
                raise ValueError("missing or damaged district before first wave")
    for side,f,expected in events:
        n=frame(f)
        actual={tuple(v[1:3]) for v in attackers(other[n],side) if v[3]==100}
        if not set(expected).issubset(actual) or attackers(other[n-1],side):
            raise ValueError("misplaced or damaged wave")
    return events


def assignment_history(own,start,side):
    members={}
    local,attacked,moved,rejoin,restored,returned=set(),set(),set(),set(),set(),set()
    regrouped=set()
    arrived, reassigned=set(),set()
    arms=Counter()
    peak=0
    for i,row in enumerate(own[start:],start):
        entries={s[0]:s for s in row["squad"]}
        if len(entries)!=len(row["squad"]) or len(entries)>LIMIT:
            raise ValueError("ambiguous squad assignment")
        count=0
        cells=Counter(tuple(s[1:4]) for s in entries.values())
        for track,s in entries.items():
            _,code,x,y,hp,group,arm,mode,origin,rx,ry=s
            pos=(x,y)
            key=members.get(track)
            if key is not None and (key["last"]!=i-1 or key["code"]!=code):
                del members[track]
                key=None
            if mode=="local" and inside((rx,ry),side):
                count+=1
                if track not in local:
                    arms[arm]+=1
                    local.add(track)
                if key is None:
                    key=members[track]=dict(last=i,code=code,origin=origin,rally=(rx,ry),pos=pos)
                if cells[code,x,y]==1 and any(tuple(a[:3])==(code,x,y) and a[3]=="HTNK" and inside(a[4:6],side)
                       for a in row["attacks"]):
                    attacked.add(track)
            if key is None:
                continue
            key["last"]=i
            if mode=="local" and dist(pos,key["rally"])<dist(key["pos"],key["rally"]):
                moved.add(track)
            if mode=="rejoin":
                rejoin.add(track)
                if "return_pos" not in key:
                    key.update(return_pos=pos,return_rally=(rx,ry))
            if mode=="mission" and group==key["origin"]:
                restored.add(track)
                if "return_pos" in key and dist(pos,(rx,ry))<=16:
                    regrouped.add(track)
            if mode=="mission" and "return_pos" in key:
                if group!=key["origin"]:
                    reassigned.add(track)
                if dist(pos,key["return_rally"])<=16:
                    arrived.add(track)
            if "return_pos" in key and mode in ("mission","rejoin"):
                destination=key["return_rally"]
                if dist(pos,destination)<dist(key["return_pos"],destination):
                    returned.add(track)
        peak=max(peak,count)
    return dict(local_track_hypotheses=len(local),peak=peak,arms=dict(arms),
                local_attack=len(attacked),toward_local=len(moved),rejoin=len(rejoin),
                mission_restored=len(restored),toward_rejoin=len(returned),
                restored_within_four_cells=len(regrouped),
                mission_at_initial_return_point=len(arrived),
                mission_with_new_group=len(reassigned))


def assess(own,other,name):
    events=opening(own,other,name)
    summary=[]
    for side,f,positions in events:
        start=frame(f)
        indexed=list(enumerate(zip(own,other),0))[start:]
        counter=[]
        damage=[]
        enemy=[]
        targeting_assets=0
        responders=Counter()
        early={}
        first_clear=None
        clear=0
        for n,(row,op) in indexed:
            hits=[a for a in row["attacks"] if a[3]=="HTNK" and inside(a[4:6],side)]
            counters=[a for a in op["attacks"] if a[0]=="HTNK" and inside(a[1:3],side)]
            counter.extend([n*STEP]*len(hits))
            enemy.extend([n*STEP]*len(counters))
            targeting_assets+=sum(tuple(a[3:6]) in DISTRICTS[side] for a in counters)
            responders.update(a[0] for a in hits)
            if n-start<=8:
                for a in hits:
                    early[a[0]]=early.get(a[0],0)+1
            hp=[row["sites"].get(k,[None,None,None,0])[3] for k in DISTRICTS[side]]
            damage.append(hp)
            clear=0 if attackers(op,side) else clear+1
            if clear==3 and first_clear is None:
                first_clear=(n-2)*STEP
        summary.append(dict(side="east" if side else "west",at=start*STEP,attackers=len(positions),
            hostile_orders=len(enemy),against_assets=targeting_assets,first_hostile=min(enemy,default=None),
            response_mix=dict(responders),
            responding_orders=len(counter),first_response=min(counter,default=None),early=early,
            no_local_tanks_3_steps=first_clear,asset_min=list(map(min,zip(*damage))),
            asset_last=damage[-1],assignments=assignment_history(own,start,side)))
    return dict(last=(len(own)-1)*STEP,waves=summary,
        friendly_tanks=own[-1]["units"].get("MTNK",0),remaining_raiders=other[-1]["units"].get("HTNK",0))


def audited(path):
    inputs,logs=load(path)
    name=inputs["fixture"]
    if name not in SQUADS or any(t[1:4]!=[0,6,"script"] for t in inputs["tasks"]):
        raise ValueError("expected a scripted district intervention")
    result=[]
    for n,rows in enumerate(logs):
        child=path/f"{n:04d}"
        with (child/"ares.jsonl").open(encoding="utf8") as f:
            for row,line in zip(rows,f,strict=True):
                o=json.loads(line)
                row["front"]=o["fronts"]["units"]
                row["squad"]=o.get("squads",{}).get("units",[])
        result.append(assess(rows,read(child/"script.jsonl"),name))
    return inputs,result


def compare(active,control):
    a,x=active
    b,y=control
    if (a["ablate"] or b["ablate"]!=["squads"] or fingerprint(a)!=fingerprint(b)
            or len(x)!=len(y) or any(m["last"]!=n["last"] for m,n in zip(x,y))):
        raise ValueError("expected matched --ablate squads runs")
    return [dict(active=m,control=n) for m,n in zip(x,y)]


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--run",type=Path,required=True)
    p.add_argument("--control",type=Path,required=True)
    args=p.parse_args()
    print(json.dumps(compare(audited(args.run),audited(args.control))))
