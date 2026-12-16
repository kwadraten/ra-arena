"""Independent post-match audit for the matched tests in volley_fixture.py.

python -B research/verification/check_volley.py --run ../../../runs/on
--control ../../../runs/off. Read only submitted attacks to measure concentration;
a proposal or a change of aim is not a shot. Defender records remain offline.
The opening proxy assumes one immediate primary hit per assigned attacker.
It omits turning, projectile flight, repair and new fire from other sources.
Range is center-to-center on tanks only. Buildings use orders, not range claims.
Per-target rows: [type,x,y,public_hp,min_hits,max_hits,orders,in_range_or_null].
For the two tank groups the observed [count,sum_of_health_percentages] is
from the owner's own ledger. Losing an anchor need not mean its destruction.
"""
import argparse
from collections import Counter
from decimal import Decimal
from itertools import combinations
import json
from pathlib import Path
import sys

from impact import STEP, read
from interventions import fingerprint, load
from league import ROOT, sha
from volley_fixture import VOLLEYS, SITES, TANKS, positions

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"rules"))
from rules_model import parse

ARMOR = "none flak plate light medium heavy wood steel concrete special_1 special_2".split()
STRUCTURES = [t[:3] for t in SITES]
VEHICLES = [t[:3] for t in TANKS]
WINDOW = 128


def costs(path):
    if path.stat().st_size>8*1024*1024:
        raise ValueError("oversized rules")
    rules=parse(path.read_bytes())[0]
    slot=rules[rules["MTNK"]["primary"]]
    verses=rules[slot["warhead"]]["verses"].split(",")
    if int(slot.get("burst",1))!=1 or int(slot["damage"])<=0:
        raise ValueError("need a positive single shot")
    table={}
    for code,x,y in VEHICLES+STRUCTURES:
        row=rules[code]
        rate=verses[ARMOR.index(row["armor"].lower())].strip()
        factor=Decimal(rate.rstrip("%"))/(100 if rate.endswith("%") else 1)
        damage=int(int(slot["damage"])*factor)
        if damage<=0:
            raise ValueError("ineffective target in fixture")
        table[code]=int(row["strength"]),damage
    return float(slot["range"]),table


def demand(full,pct,damage):
    if (type(pct)!=int or pct%5 or not 0<=pct<=100 or damage<=0 or full<1):
        raise ValueError("invalid public bucket or hit")
    low=max(1,(full*pct+99)//100)
    high=min(full,(full*(pct+5)+99)//100-1)
    if low>high:
        raise ValueError("empty health bucket")
    return [(n+damage-1)//damage for n in (low,high)]


def in_range(src,key,reach):
    return (src[0]-key[1])**2+(src[1]-key[2])**2<=reach**2


def cover_bound(sources,due,reach):
    """Max fully allocated tanks by complete subsets + bipartite matching."""
    if len(due)>8 or len(sources)>32 or len(set(sources))!=len(sources):
        raise ValueError("unbounded or ambiguous opening")
    for count in range(len(due),0,-1):
        for group in combinations(due,count):
            if sum(due[g] for g in group)>len(sources):
                continue
            owner={}
            def assign(g,visited):
                for p in sources:
                    if p in visited or not in_range(p,g,reach):
                        continue
                    visited.add(p)
                    if p not in owner or assign(owner[p],visited):
                        owner[p]=g
                        return True
                return False
            if all(assign(g,set()) for g in group for _ in range(due[g])):
                return count
    return 0


def opening(row,reach,table):
    contacts={tuple(c[:3]):c[3] for c in row["guards"]+row["visible"]}
    sources=[tuple(u[1:3]) for u in row["runners"] if u[0]=="MTNK"]
    due={}
    for key in VEHICLES+STRUCTURES:
        if key not in contacts:
            raise ValueError("missing opening contact")
        hp,damage=table[key[0]]
        due[key]=demand(hp,contacts[key],damage)
    orders,close=Counter(),Counter()
    used=set()
    for actor,x,y,target,tx,ty,pct in row["attacks"]:
        if actor!="MTNK":
            continue
        p=(x,y)
        key=(target,tx,ty)
        if p in used or p not in sources or key not in due or pct!=contacts[key]:
            raise ValueError("mismatched command or target")
        used.add(p)
        orders[key]+=1
        if key in VEHICLES and in_range(p,key,reach):
            close[key]+=1
    return dict(
        orders=len(used),distinct=len(orders),tank_range_proxy=sum(close.values()),
        excess_orders=[sum(max(0,n-due[k][j]) for k,n in orders.items()) for j in (1,0)],
        tank_covered=sum(close[g]>=due[g][1] for g in VEHICLES),
        tank_bound=cover_bound(sources,{g:due[g][1] for g in VEHICLES},reach),
        per_target=[[ *g, contacts[g], *due[g], orders[g], close[g] if g in VEHICLES else None]
                    for g in VEHICLES+STRUCTURES])


def evaluate(own,enemy,name,model):
    if (len(own)!=len(enemy) or len(own)<=WINDOW//STEP
            or sorted(tuple(u[1:3]) for u in own[0]["runners"] if u[0]=="MTNK")!=sorted(positions(name))
            or any(k not in enemy[1]["sites"] for k in STRUCTURES)
            or sorted(tuple(u[:3]) for u in enemy[1]["runners"] if u[0]=="HTNK")!=VEHICLES):
        raise ValueError("incomplete intervention")
    initial=opening(own[1],*model)
    window=own[1:WINDOW//STEP+1]
    if any(r["crossings"] for r in window):
        raise ValueError("crush commands in opening window")
    def status(i):
        def condition(row,unit):
            hp=[x[3] for x in row["runners"] if x[0]==unit]
            if len(hp)!=row["units"].get(unit,0):
                raise ValueError("incomplete tank ledger")
            return [len(hp),sum(hp)]
        return dict(frame=i*STEP,own=condition(own[i],"MTNK"),enemy=condition(enemy[i],"HTNK"),
                    remaining=[k[0] for k in STRUCTURES if k in enemy[i]["sites"]])
    return dict(opening=initial,
                first_absence={k[0]:next((i*STEP for i,row in enumerate(enemy[1:],1)
                                if k not in row["sites"]),None) for k in STRUCTURES},
                sale_orders=[(i*STEP,a[1]) for i,row in enumerate(enemy)
                             for a in row["intents"] if a[0]=="sell" and tuple(a[1:4]) in STRUCTURES],
                proposed_shifts=sum(v[-1] for r in window for v in r["volley"]),
                first_shifts=sum(v[-1] for v in own[1]["volley"]),
                repairs=sum(1 for r in enemy[1:WINDOW//STEP+1] for v in r["intents"] if v[0]=="repair"),
                observed=[status(i) for i in sorted({5,WINDOW//STEP,len(own)-1})])


def audited(path):
    inputs,logs=load(path)
    if inputs["fixture"] not in VOLLEYS or any(t[1:4]!=[0,6,"script"] for t in inputs["tasks"]):
        raise ValueError("need a scripted volley fixture")
    pairs=[]
    for n,rows in enumerate(logs):
        child=path/f"{n:04d}"
        with (child/"ares.jsonl").open(encoding="utf8") as f:
            for row,line in zip(rows,f,strict=True):
                obs=json.loads(line)
                row["visible"]=obs["ledger"]["sites"]
                row["volley"]=obs.get("volley",[])
        pairs.append((rows,read(child/"script.jsonl")))
    return inputs,pairs


def compare(active,control,rules):
    a,x=active
    b,y=control
    if (a["ablate"] or b["ablate"]!=["volley"] or len(x)!=len(y)
            or fingerprint(a)!=fingerprint(b) or fingerprint(a)["sha256"].get(rules.name.lower())!=sha(rules)):
        raise ValueError("mismatched rules or control")
    result=[]
    model=costs(rules)
    for on,off in zip(x,y):
        if len(on[0])!=len(off[0]) or any(r["volley"] for r in off[0]):
            raise ValueError("unexpected horizon or control")
        first,second=(evaluate(*p,a["fixture"],model) for p in (on,off))
        if [r[:6] for r in first["opening"]["per_target"]]!=[r[:6] for r in second["opening"]["per_target"]]:
            raise ValueError("mismatched initial contacts")
        result.append(dict(active=first,disabled=second))
    return dict(fixture=a["fixture"],range_proxy=model[0],hp_and_hit=model[1],pairs=result)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--run",type=Path,required=True)
    p.add_argument("--control",type=Path,required=True)
    p.add_argument("--rules",type=Path,default=ROOT/"ini/rulesmd.ini")
    args=p.parse_args()
    print(json.dumps(compare(audited(args.run),audited(args.control),args.rules)))
