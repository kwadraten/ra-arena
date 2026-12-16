"""Audit public production decisions and specialist utilization on finished runs.

python -B check_purchase.py --rules <rulesmd.ini> RUN/0000 [--control RUN-OFF/0000]
See PURCHASE.md. Neither decisions nor visible count changes prove spending.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from math import hypot
from pathlib import Path
from statistics import median

from review import lines, parse, TICK

OBJECTS = """CLEG YURI PTROOP YURIPR MIND TELE CAOS DRON SQD DOG ADOG YDOG YADOG IVAN
CIVAN TERROR DTRUCK CARRIER V3 DRED SPY ENGINEER SENGINEER YENGINEER SREF CMIN AMCV
SMCV PCV LCRF SAPC YHVR SHK GHOST TANY CCOMAND DESO BORIS DEST BSUB DISK FV YAPSYT
YAGGUN NABNKR NATBNK""".split()
SPECIAL = set(OBJECTS + "APOC HTK HTNK ZEP SCHP".split())
CLASSES = {"BuildingTypes":"building","VehicleTypes":"vehicle",
           "AircraftTypes":"aircraft","InfantryTypes":"infantry"}


def catalogue(raw):
    groups=defaultdict(dict)
    section=""
    for line in raw.decode("latin1").splitlines():
        clean=line.split(";",1)[0].strip()
        if clean.startswith("[") and clean.endswith("]"):
            section=clean[1:-1]
        elif "=" in clean:
            name, value=clean.split("=",1)
            groups[section][name.strip()]=value.strip()
    codes={}
    for key,kind in CLASSES.items():
        for code in groups[key].values():
            row=groups[code]
            price=row.get("Cost","")
            codes[code]=(kind,int(price) if price.isdecimal() else None)
    return codes


def measure(rows, codes):
    investments=Counter()
    classes=Counter()
    missing=set()
    evidence={}
    # Only 16-frame public snapshots. Do not use internal entity identity,
    # reservation counts as purchases, or target absence as kill evidence.
    for f,cash,_,_,_,_,d in rows:
        l=d["ledger"]
        if l["schema"]!=1 or l["balance"]!=cash:
            raise ValueError("unmatched public ledger")
        def unit(k):
            return evidence.setdefault(k,dict(orders=[],queue_samples=0,first=None,last=None,peak=0,
                sample_units=0,growth=0,previous=0,targets=Counter(),target_classes=Counter(),
                group_roles=Counter(),solo=0,distances=[],range_samples=0,building_contact=0,
                attack_windows=set(),first_attack=None,interactions=Counter(),tower=Counter(),
                tower_offers=0,placed=0))
        for action,k,*_ in l["build"]:
            if action=="place" and k in SPECIAL:
                unit(k)["placed"]+=1
            if action!="produce":
                continue
            kind,cost=codes.get(k,("unknown",None))
            investments[k]+=1
            if cost is None:
                missing.add(k)
            else:
                classes[kind]+=cost
            if k in SPECIAL:
                unit(k)["orders"].append((f,cash))
        for k in {q[1] for q in l["queues"]} & SPECIAL:
            unit(k)["queue_samples"]+=1
        roster=Counter(l["units"])
        roster.update(b[0] for b in l.get("assets",[]))
        for k in (roster.keys() & SPECIAL) | set(evidence):
            n=roster[k]
            if type(n) is not int or n<0:
                raise ValueError("invalid unit count")
            x=unit(k)
            if f:
                x["growth"]+=max(0,n-x["previous"])
            x["previous"]=n
            if n:
                if x["first"] is None:
                    x["first"]=f
                x["last"]=f
                x["peak"]=max(x["peak"],n)
                x["sample_units"]+=n
        for actor,_,_,target,*_ in l["attacks"]:
            if actor not in SPECIAL:
                continue
            if not l["units"].get(actor):
                raise ValueError("attacker missing from public roster")
            x=unit(actor)
            x["targets"][target]+=1
            x["target_classes"][codes.get(target,("unknown",None))[0]]+=1
            x["attack_windows"].add(f//160)
            if x["first_attack"] is None:
                x["first_attack"]=f
        for action,target,_,_,actor,_ in l.get("intents",[]):
            if actor in SPECIAL and action!="attack":
                unit(actor)["interactions"][action+"->"+target]+=1
        for actor,*_ in l.get("tower_targets",[]):
            if actor in SPECIAL:
                unit(actor)["tower_offers"]+=1
        for action,actor,_,_,target,*_ in l.get("tower_orders",[]):
            if actor in SPECIAL:
                unit(actor)["tower"][action+"->"+(target or "cell")]+=1
        sites=[(x,y) for name,x,y,_ in l["sites"] if codes.get(name,(None,))[0]=="building"]
        for group in d.get("squads",{}).get("groups",[]):
            for arms in group["arms"].values():
                for k,n in arms.items():
                    if k not in SPECIAL:
                        continue
                    x=unit(k)
                    x["group_roles"][group["role"]]+=n
                    if group["size"]!=1 or n!=1:
                        continue
                    x["solo"]+=1
                    if not sites or len(l["sites"])>=192:
                        continue
                    a,b=group["position"]
                    ds=[hypot(a-i,b-j) for i,j in sites]
                    x["distances"].append(min(ds))
                    if k=="V3" and any(5<=d<=18 for d in ds):
                        x["range_samples"]+=1
                    if k=="V3" and min(ds)<=18:
                        x["building_contact"]+=1
    for k,r in evidence.items():
        ds=r.pop("distances")
        r["solo_with_sites"]=len(ds)
        r["median_anchor_distance"]=round(median(ds),1) if ds else None
        r["attack_windows"]=len(r["attack_windows"])
        cost=codes.get(k,(None,None))[1]
        r["order_face_value"]=None if cost is None else cost*len(r["orders"])
        r["last_count"]=r.pop("previous")
        if k!="V3":
            del r["range_samples"], r["building_contact"]
        r["diagnostic"]=("not_observed" if r["first"] is None else
                         "short_exposure" if r["sample_units"]<32 else
                         "inspect_interactions" if r["interactions"] or r["tower"] else
                         "no_object_attack_record" if not r["targets"] else
                         "only_mobile_orders" if not r["target_classes"]["building"]
                         and not r["target_classes"]["unknown"] else "inspect_targets")
    return dict(order_counts=investments,known_order_face_value=classes,unknown_cost=sorted(missing),
                specialists=dict(sorted(evidence.items())))


def checked(path,raw):
    def summary(p):
        if not p.is_file() or p.stat().st_size>2097152:
            raise ValueError("missing or oversize summary, wait for complete run")
        return json.loads(p.read_bytes())
    info=summary(path/"summary.json")
    cfg=summary(path.parent/"inputs.json")
    hashes={Path(k.replace(chr(92),"/")).name:v for k,v in cfg["sha256"].items()}
    if (hashes.get("rulesmd.ini")!=hashlib.sha256(raw).hexdigest() or cfg["interval"]!=TICK
            or not cfg["record_economy"] or cfg["fixture"] or cfg["mode"]!="yr:battle"
            or info["outcome"] not in ("win","loss","timeout")):
        raise ValueError("unexpected run or rule fingerprint")
    rows=parse(lines(path/"ares.tsv"),lines(path/"ares.jsonl"))
    def full():
        count=0
        for row in rows:
            count+=1
            yield row
        if not count or count!=info["samples"] or count!=(info["frames"]+15)//16:
            raise ValueError("partial run")
    result=measure(full(),catalogue(raw))
    key=[info[k] for k in ("map","side","enemy_side","seed","swap","waypoints","opponent",
                            "planner","style","free")]
    settings={k:v for k,v in cfg.items() if k not in ("ablate","tasks","sha256")}
    result.update(frames=info["frames"],outcome=info["outcome"],disabled=cfg["ablate"])
    return (key,settings,hashes),result


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case",type=Path)
    parser.add_argument("--rules",type=Path,required=True)
    parser.add_argument("--control",type=Path)
    args=parser.parse_args()
    raw=args.rules.read_bytes()
    key,result=checked(args.case,raw)
    if args.control:
        other,control=checked(args.control,raw)
        if key!=other or result["disabled"] or control["disabled"]!=["exchange"]:
            parser.error("expected matching inputs, seat, seed, binary and exchange ablation")
        result=dict(current=result,control=control)
    print(json.dumps(result,indent=2,sort_keys=True))
