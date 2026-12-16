"""Audit timed outpost interventions after both seats exit.

python -B research/verification/check_outpost.py --run ../../../runs/on
--control ../../../runs/off. See outpost_fixture.py for the two league runs.
Same-cell arrival and a defender count drop are distinct observations.
A crossing is not an engine death-reason enum. Both-seat comparisons are
offline only. No secondary seat state enters the bot.
"""
from argparse import ArgumentParser
from pathlib import Path
import json
import sys

from impact import read, STEP
from interventions import fingerprint, load
from outpost_fixture import CENTER, DISARM, OUTPOSTS, POSITIONS, SECONDS

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
from rules_model import parse


def near(a,b,radius):
    return sum((x-y)**2 for x,y in zip(a,b,strict=True)) <= radius**2


def crossed(own, other, i, action):
    source,x,y,code,a,b=action
    if not any(r[:3]==[source,x,y] for r in own[i]["harvest"]):
        raise ValueError("missing miner")
    if not any(r[:3]==[code,a,b] for r in own[i]["guards"]):
        raise ValueError("missing target")
    reached, lost, before = None, None, None
    for j in range(i+1,min(len(own),i+17)):
        cars = [r for r in own[j]["harvest"] if r[0]==source]
        if len(cars)!=1:
            break
        if cars[0][1:3] == [a,b] and reached is None:
            reached = j*STEP
        if reached is None:
            continue
        hp = next((r[3] for r in own[j-1]["guards"] if r[:3]==[code,a,b]),None)
        if (hp is not None and cars[0][1:3]==[a,b]
                and not any(r[:3]==[code,a,b] for r in own[j]["guards"])
                and other[j]["units"].get(code,0) < other[j-1]["units"].get(code,0)):
            lost, before = j*STEP,hp
            break
    return dict(sent=i*STEP,cell=[a,b],arrival=reached,paired_loss=lost,previous_hp=before)


def report(own,other,fixture):
    tower=fixture=="outpost-tower"
    start=((88 if tower else SECONDS)*15+STEP-1)//STEP
    if len(own)!=len(other) or len(own)<=start+1:
        raise ValueError("unpaired or short history")
    mcv=next((v for v in own[start]["vehicles"] if tuple(v[:3])==("SMCV",*CENTER)),None)
    guards=[(code, *( (39,78) if tower else POSITIONS[i])) for i,code in enumerate(OUTPOSTS[fixture])]
    if (mcv is None or not set(guards).issubset(tuple(g[:3]) for g in own[start]["guards"])
            or not any(k[0]=="NACNST" for k in own[start]["sites"])):
        raise ValueError("unverified MCV transfer, home yard or guards")
    site=tuple(mcv[3:6])
    events={}
    crossings=[]
    opened, depot, miner, first_load = None,None,None,None
    placed={}
    isolated=fixture.startswith("outpost-unarmed")
    for n,row in enumerate(own[start:],start):
        at=n*STEP
        for name in row["skills"]:
            if name.startswith(("bridgehead_","outpost_")):
                events.setdefault(name,at)
        if opened is None and site in row["sites"]:
            opened=at
        for op,code,x,y in row["build"]:
            if opened is not None and op=="place" and near((x,y),site[1:],14):
                placed[(code,x,y)]=at
        for key,sent in placed.items():
            if key in row["sites"] and at>sent and key[0]=="NAREFN" and depot is None:
                depot=[at,*key[1:]]
        cars=[r for r in row["harvest"] if r[0]=="HARV"]
        if depot and not miner and len(cars)==1 and at-depot[0]<=128 and near(cars[0][1:3],depot[1:],7):
            if not own[n-1]["harvest"] and cars[0][4]==0:
                miner=[at,*cars[0][1:3]]
        if miner and first_load is None and len(cars)==1 and (cars[0][4] or 0)>0:
            first_load=at
        for action in row["crossings"]:
            if action[0]=="HARV":
                if not miner:
                    raise ValueError("unverified new harvester")
                crossings.append(crossed(own,other,n,action))
        if isolated and n<=start+27:
            units=set(row["units"])-set(DISARM)-{"SMCV"}
            buildings=set(k[0] for k in row["sites"] if near(k[1:],site[1:],16))
            if units or buildings-{"NACNST","NAREFN","NAHAND","NAPOWR","NALASR"}:
                raise ValueError("additional potential damage source in isolation window")
    return dict(last=(len(own)-1)*STEP, transfer=start*STEP, deploy=bool(mcv[-1]), yard=opened,
                refinery=depot, gift=miner, loaded=first_load, crossings=crossings,
                events=events, isolated=isolated, final_miner=own[-1]["harvest"][:1],
                guards_at_end=[g for g in own[-1]["guards"] if tuple(g[:3]) in guards])


def audited(path):
    inputs,logs=load(path)
    name=inputs["fixture"]
    if name not in OUTPOSTS or any(t[1:4]!=[6,0,"script"] for t in inputs["tasks"]):
        raise ValueError("not a scripted outpost run")
    if name.startswith("outpost-unarmed"):
        rules=parse((path/"fixture.map").read_bytes().decode("latin1").encode())[0]
        for key in DISARM:
            if any(rules.get(key,{}).get(g)!="none" for g in ("primary","secondary","eliteprimary","elitesecondary")):
                raise ValueError("unverified isolation rules")
    result=[]
    for n,rows in enumerate(logs):
        child=path/f"{n:04d}"
        with (child/"ares.jsonl").open(encoding="utf8") as f:
            for row,line in zip(rows,f,strict=True):
                row["skills"]=json.loads(line)["skills"]
        result.append(report(rows,read(child/"script.jsonl"),name))
    return inputs,result


def compare(first,second):
    a,r=first
    b,s=second
    if (a["ablate"] or b["ablate"]!=["outpost"] or fingerprint(a)!=fingerprint(b)
            or len(r)!=len(s) or any(x["last"]!=y["last"] for x,y in zip(r,s))):
        raise ValueError("requires matched --ablate outpost with identical observation horizon")
    return [dict(active=x,control=y) for x,y in zip(r,s)]


if __name__=="__main__":
    p=ArgumentParser(description=__doc__)
    p.add_argument("--run",type=Path,required=True)
    p.add_argument("--control",type=Path,required=True)
    args=p.parse_args()
    print(json.dumps(compare(audited(args.run),audited(args.control))))
