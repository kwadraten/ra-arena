"""Single-dock conditional cash windows and public trajectory audit. See SETTLEMENT.md."""
import argparse
from dataclasses import dataclass
import json
from math import ceil, hypot, isfinite
from pathlib import Path

from rules_model import parse

ROOT=Path(__file__).resolve().parents[5]
VEHICLES=("CMIN","HARV")
CAPACITY={"CMIN":20,"HARV":40}


@dataclass(frozen=True)
class Window:
    earliest: int
    typical: int
    cautious: int
    ore_equivalent: int
    committed: int=0


def round_up(frames):
    return 16*ceil(frames/16)


def speed(n):
    return min(255,max(0,n)*256//100)


def uninterrupted(code, previous, cargo):
    """Frames to full assuming successive attempts all succeed, without moving."""
    if code not in CAPACITY or previous<0 or previous+1!=cargo or cargo>CAPACITY[code]:
        return None
    last=19*(CAPACITY[code]-cargo)
    return max(0,last-15),last


def window(code, cargo, pad_distance, *, manual, eligible, warp_confirmed=False,
           at_pad=False, full=False, committed_return=False, known_mixed=False,
           base_speed=4, nominal_ore=25):
    """Conditional estimate from first confirmed return, not a completion guarantee.

    warp_confirmed denotes a usable free compatible bay within the distance
    gate, not the mere existence of Teleporter=yes. Do not re-arm every step.
    """
    if (code not in VEHICLES or not eligible or not isfinite(pad_distance)
            or pad_distance<0 or not speed(base_speed) or nominal_ore<=0):
        return None
    if not 0<cargo<=CAPACITY[code] or (full and cargo!=CAPACITY[code]):
        return None
    if not (manual or full or committed_return or at_pad):
        return None
    if at_pad:
        if pad_distance!=0:
            raise ValueError("inconsistent observed pad")
        lo,mid,hi=16,64,112
    elif code=="CMIN":
        if not warp_confirmed:
            return None
        lo,mid,hi=(32,64,128) if manual else (48,96,160)
    else:
        travel=round_up(256*pad_distance/speed(base_speed))
        lo=max(32,travel-32)
        mid=travel+(96 if manual else 128)
        hi=round_up(1.5*travel)+(128 if manual else 192)
    if known_mixed:
        hi+=32
    return Window(lo,mid,hi,cargo*nominal_ore)


def receipts(rows, code, *, controlled):
    """First single-miner trip only. The target is known to the fixture, not to a bot."""
    capacity=CAPACITY[code]
    if not rows or [r["f"] for r in rows]!=list(range(0,len(rows)*16,16)):
        raise ValueError("irregular samples")
    start=next((i for i,r in enumerate(rows)
                if len(r["trucks"])==1 and r["dock"] and
                (any(":enter:" in s for s in r["sent"]) if controlled else
                 r["trucks"][0][3]==capacity)),None)
    if start is None:
        raise ValueError("missing departure")
    departure=rows[start]
    uid,x,y,cargo=departure["trucks"][0][:4]
    def dist(b):
        return hypot(x-(b[1]+3),y-(b[2]+1))
    depot=min(departure["dock"],key=dist)
    pad=[depot[1]+3,depot[2]+1]
    arrival=None
    for i in range(start,len(rows)):
        r=rows[i]
        if (len(r["trucks"])!=1 or r["trucks"][0][0]!=uid
                or not any(b[0]==depot[0] for b in r["dock"])):
            raise ValueError("ambiguous public evidence")
        if arrival is None and r["trucks"][0][1:3]==pad:
            arrival=r["f"]
        if r["trucks"][0][3]==0:
            if (arrival is None or i==start or r["money"]-rows[i-1]["money"]!=25*cargo
                    or any(q["trucks"][0][3]!=cargo or q["money"]!=departure["money"]
                           for q in rows[start:i])):
                raise ValueError("not a single pure-ore payment")
            observed=r["f"]-departure["f"]
            w=window(code,cargo,dist(depot),manual=controlled,eligible=True,
                     full=cargo==capacity,warp_confirmed=dist(depot)<=45,
                     at_pad=dist(depot)==0)
            if not w:
                raise ValueError("outside calibrated gate")
            return dict(f=departure["f"],distance=round(dist(depot),2),pad=pad,
                        to_pad=arrival-departure["f"],wait=r["f"]-arrival,total=observed,
                        ordinary=w.ore_equivalent,lo=w.earliest,hi=w.cautious,
                        error=w.typical-observed,covered=w.earliest<=observed<=w.cautious)
    raise ValueError("no settlement")


def waves(rows,gap=256):
    """Group observed positive wallet changes in a single-source Yuri fixture."""
    groups=[]
    for a,b in zip(rows,rows[1:]):
        diff=b["money"]-a["money"]
        if diff<=0:
            continue
        if not groups or b["f"]-groups[-1][1]>gap:
            groups.append([b["f"],b["f"],diff])
        else:
            groups[-1][1]=b["f"]
            groups[-1][2]+=diff
    return groups


def cycle(rows, code):
    """Break down the first uninterrupted automatic cycle into observed frame gaps."""
    if not rows or [r["f"] for r in rows]!=list(range(0,len(rows)*16,16)):
        raise ValueError("irregular samples")
    times=[]
    uid=None
    for r in rows:
        if not times and not r["trucks"]:
            continue
        if len(r["trucks"])!=1 or (times and r["trucks"][0][0]!=uid):
            raise ValueError("changed or lost miner")
        uid,_,_,cargo=r["trucks"][0][:4]
        if (cargo==0,cargo>0,cargo==CAPACITY[code],cargo==0,cargo>0)[len(times)]:
            times.append(r["f"])
            if len(times)==5:
                return [b-a for a,b in zip(times,times[1:])]
        elif not times:
            raise ValueError("missing empty start")
    raise ValueError("incomplete cycle")


def check_native(folder):
    slave=json.loads((folder/"slave_manager.json").read_text(encoding="utf8"))
    dock=json.loads((folder/"refinery_dock.json").read_text(encoding="utf8"))
    actual={r["input"]["name"]:r["state"]["balance"] for r in slave["deposit"]}
    payments={"dep_ore":75,"dep_gems":100,"dep_mixed":100,"dep_purifier":125,"dep_empty":0}
    for name,value in payments.items():
        if actual.get(name)!=value:
            raise ValueError("unexpected slave deposit: "+name)
    for r in slave["slave_harvest"]:
        expected=1 if r["input"]["name"] in ("h_full","h_off_ore","h_no_storage") else 150
        if r["delay"]!=expected:
            raise ValueError(r["input"]["name"])
    visits={r["input"]["name"]:r["state"] for r in dock["mission_unload"]}
    for name,value in (("ore",1000),("gems",500),("ore_purifier",1250),("mixed",187)):
        if visits["unload_gate_"+name]["balance"]!=value:
            raise ValueError(name)
    if visits["unload_gate_mixed"]["storage"]!=[0,10,0,0]:
        raise ValueError("mixed cargo not preserved")
    return dict(slave_deposits=len(payments),slave_harvest=len(slave["slave_harvest"]),dock=4)


def trial(path):
    result=json.loads((path.parent/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    rows=[json.loads(x) for x in path.read_text(encoding="utf8").splitlines()]
    if result["faults"] or result["frames"][0]!=16*len(rows):
        raise ValueError("incomplete public match")
    return rows


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--recorded",type=Path,default=ROOT/"runs/ares-unload")
    p.add_argument("--extra",type=Path,default=ROOT/"runs/ares-settlement-a")
    args=p.parse_args()
    rules=parse((ROOT/"ini/rulesmd.ini").read_bytes())[0]
    print("nominal", {k:speed(int(rules[k]["speed"])) for k in (*VEHICLES,"SMIN","SLAV")})
    print(check_native(ROOT/"third_party/vera20k/tools/spatial_oracle"))
    out=[]
    for k in VEHICLES:
        for group,case in (("b","auto"),("b","full"),("b","partial"),("b","low"),
                           ("c","far"),("retail","live"),("retail","live-full"),
                           ("retail","live-partial"),("extra","cross"),("extra","mix"),
                           ("extra","weak"),("c","blocked")):
            d=args.extra if group=="extra" else Path(str(args.recorded)+"-"+group)
            rows=trial(d/k/case/(case+".jsonl"))
            if case=="live":
                print(k,"cycle",cycle(rows,k))
            manual=case in ("full","partial","far","low","live-full","live-partial","blocked")
            result=receipts(rows,k,controlled=manual)
            print(k,case,json.dumps(result))
            if case!="blocked":
                out.append(result)
    print("observations",len(out),"in band",sum(r["covered"] for r in out),
          "absolute mean error",sum(abs(r["error"]) for r in out)/len(out))
    # Stress cases violate the first-full criterion. Never pool with ordinary trials.
    late=[]
    for code,limit in (("CMIN",80),("HARV",208)):
        for delay in range(16,limit+1,16):
            path=Path(str(args.recorded)+"-n"+str(delay))/code/"natural/natural.jsonl"
            if path.exists():
                result=receipts(trial(path),code,controlled=True)
                late.append(result)
                if not result["covered"]:
                    print("late exception",code,delay,result)
    print("late stress",len(late),"in band",sum(r["covered"] for r in late))
    y=trial(args.extra/"SLAV/yuri/yuri.jsonl")
    print("slave windows",waves(y))


if __name__=="__main__":
    main()
