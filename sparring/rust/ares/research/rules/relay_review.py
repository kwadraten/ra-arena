"""Read-only same-seat review of engineer runs. See RELAY_REVIEW.md."""
import argparse
import json
from pathlib import Path


def view(folder):
    def read(name):
        return json.loads((folder/name).read_text(encoding="utf-8-sig"))
    cfg=read("config.json")
    seat,=[i for i,s in enumerate(cfg["lineup"]) if s["bot"]=="ares"]
    result=read("match/results.jsonl")
    if result["faults"] or cfg["intervalFrames"]!=16:
        raise ValueError("need uninterrupted 16-frame trial")
    with (folder/"ares.jsonl").open(encoding="utf8") as f:
        rows={r["frame"]:r["ledger"] for r in map(json.loads,f)}
    if list(rows)!=list(range(0,result["frames"][seat],16)):
        raise ValueError("missing seat observations")
    commands=[(c["execute_tick"]-1,c["payload"])
              for t in read("match/replays/round-1.json")["ticks"]
              for c in t["commands"] if c["owner"]==seat]
    return rows,commands,result["reason"]


def engineer(row):
    units=[x[1:4] for x in row["runners"] if x[0]=="SENGINEER"]
    if len(units)>1:
        raise ValueError("ambiguous infantry")
    return units[0] if units else None


def progress(samples):
    if not samples:
        raise ValueError("empty track")
    same=longest=0
    for a,b in zip(samples,samples[1:]):
        if b[0]-a[0]!=16:
            raise ValueError("non-contiguous track")
        same=same+16 if a[1:3]==b[1:3] else 0
        longest=max(longest,same)
    return longest


def review(folder,target):
    rows,commands,reason=view(folder)
    shots={}
    for frame,p in commands:
        c=p.get("CaptureBuilding")
        if c and c["target_building_id"]==target:
            shots.setdefault(c["engineer_id"],[]).append(frame)
    if not shots:
        raise ValueError("no such target")
    result={"path":str(folder),"reason":reason,"attempts":[]}
    for actor,frames in shots.items():
        track=[]
        for f in range(frames[0],max(rows)+1,16):
            u=engineer(rows[f])
            if not u:
                break
            track.append([f,*u])
        if not track or track[-1][0]<frames[-1]:
            raise ValueError("cannot link this repeated order to one public trajectory")
        last=track[-1][0]
        changed=[(f,p["CaptureBuilding"]["target_building_id"]) for f,p in commands
                 if frames[0]<f<=last and p.get("CaptureBuilding",{}).get("engineer_id")==actor
                 and p["CaptureBuilding"]["target_building_id"]!=target]
        result["attempts"].append(dict(orders=[s for s in track if s[0] in frames],
             still=progress(track),last=track[-1],hurt=next((s for s in track if s[3]<100),None),
             changed=changed,disappeared=last+16 if last+16 in rows else None))
    result["primary"]=[f for f,p in commands if p.get("TogglePrimaryFactory",{}).get("entity_id")==target]
    result["asset"]={code:next(([f,*x[1:3]] for f,l in rows.items() for x in l["assets"]
                        if x[0]==code),None) for code in ("GAPILE","GACNST")}
    if result["primary"]:
        start=result["primary"][0]
        result["orders"]=[f for f,l in rows.items() if start<=f<=start+640
                          and any(b[:2]==["produce","SENGINEER"] for b in l["build"])]
        result["deliveries"]=[[f,*engineer(l)] for f,l in rows.items() if start<f<=start+640
                              and engineer(l) and not engineer(rows[f-16])]
    return result


if __name__=="__main__":
    args=argparse.ArgumentParser(description=__doc__)
    args.add_argument("paths",type=Path,nargs="+")
    args.add_argument("--target",type=int,required=True,help="replay token for this run only")
    opt=args.parse_args()
    for path in opt.paths:
        print(json.dumps(review(path,opt.target)))
