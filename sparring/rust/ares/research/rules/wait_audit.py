"""Same-seat silence and repeated commands. This cannot prove counterfactual benefit."""
import argparse
from collections import Counter
import json
from pathlib import Path

from relay_review import view


def native():
    root=Path(__file__).resolve().parents[5]/"third_party/vera20k/tools/spatial_oracle"
    infantry=json.loads((root/"walk_first_path.json").read_text(encoding="utf8"))["gi_reissue"]
    tracked=json.loads((root/"track_destination.json").read_text(encoding="utf8"))
    out={}
    for key,stop in (("plain_A_A",True),("attack_same_A",False),("prone_A_A",True)):
        row,=[a for a in infantry if a["name"]==key]
        events=[e["kind"] for e in row["ordered_calls"] if e["kind"] in
                ("GI_SetDestination","Foot_SetDestination","GI_Stop","Walk_StopMoving")]
        expected=["GI_SetDestination","Foot_SetDestination","GI_SetDestination"]
        if stop:
            expected+=["GI_Stop","Walk_StopMoving"]
        if row["status"]!="PASS" or events!=expected+["Foot_SetDestination"]:
            raise ValueError("unexpected infantry oracle "+key)
        out[key]=events
    for family in ("drive","ship"):
        for force in (False,True):
            row,=[r for r in tracked if r["input"].get("family")==family
                  and r["input"].get("same_nav") and not r["input"].get("null")
                  and bool(r["input"].get("force_reassign"))==force]
            if row["path"][0]!=(-1 if force else 2) or ("clear_queue" in row["events"])!=force:
                raise ValueError("unexpected destination oracle "+family)
            out[f"{family}_force_{force}"]=row["events"]
    return out


def duplicates(commands, horizon):
    """Consecutive equal replay payloads for one actor, bounded by decision gap."""
    totals=Counter()
    repeated=Counter()
    held={}
    for frame,payload in commands:
        kind,=payload
        args=payload[kind]
        if not isinstance(args,dict):
            continue
        actor=next((args[key] for key in ("entity_id","engineer_id","attacker_id") if key in args),None)
        if actor is None:
            continue
        prev=held.get(actor)
        held[actor]=(frame,payload)
        if kind=="MegaMission":
            kind=args["mission"]
        if kind not in ("Move","Attack","AttackMove","CaptureBuilding","Harvest","Enter","Guard","Stop"):
            continue
        totals[kind]+=1
        if prev and prev[1]==payload and 0<frame-prev[0]<=horizon:
            repeated[kind]+=1
    return {k:[repeated[k],v] for k,v in totals.items()}


def activity(rows,steps):
    if set(steps)!=set(rows):
        raise ValueError("mismatched metrics")
    c=Counter()
    for f,n in steps.items():
        if n:
            continue
        c["empty"]+=1
        if f+16 not in rows:
            continue
        a,b=rows[f],rows[f+16]
        sites={tuple(x[:3]):x[3] for x in a.get("sites",[])}
        if any(x[3]<sites.get(tuple(x[:3]),0) for x in b.get("sites",[])):
            c["site_hp_drop"]+=1
        if a["queues"] and a["queues"]!=b["queues"]:
            c["queue_change"]+=1
        if a.get("harvest") and len(a["harvest"])==len(b["harvest"])==1:
            x,y=a["harvest"][0],b["harvest"][0]
            if x[0]==y[0] and x[4] is not None and y[4] is not None:
                if x[4]<y[4]:
                    c["single_load_increase"]+=1
                if x[4] and not y[4] and b["balance"]>a["balance"]:
                    c["single_empty_cash_up"]+=1
        roster={u[0]:u[1:4] for u in a.get("roster",[])}
        if any(i in roster and roster[i][0]==code and roster[i][1:]!=[x,y]
               for i,code,x,y,*_ in b.get("roster",[])):
            c["movement"]+=1
        if any(x[0]=="GAPILE" for x in b["assets"]) and not any(x[0]=="GAPILE" for x in a["assets"]):
            c["new_barracks"]+=1
    return dict(c)


def audit(folder):
    rows,commands,_=view(folder)
    with (folder/"ares.tsv").open(encoding="utf8") as f:
        steps={int(cols[0]):int(cols[5]) for cols in (line.rstrip("\n").split("\t") for line in f)}
    result=json.loads((folder/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    if result["bots"].get("p1")!="ares" or sum(steps.values())!=result["ordersSent"][0]:
        raise ValueError("need verified p1 order counts")
    return dict(path=str(folder),steps=len(steps),sent=sum(steps.values()),
                changes=activity(rows,steps),within96=duplicates(commands,96),
                within192=duplicates(commands,192))


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths",type=Path,nargs="+")
    paths=parser.parse_args().paths
    print(json.dumps(native()))
    for folder in paths:
        print(json.dumps(audit(folder)))
