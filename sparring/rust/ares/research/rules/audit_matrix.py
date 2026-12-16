"""Cross-check a matrix export in a trusted local directory.
Run: python -B audit_matrix.py runtime/ares/rules/p0-repeat
"""
from collections import Counter
import csv
import json
import math
from pathlib import Path
import sys


def require(condition,message):
    if not condition:
        raise ValueError(message)


def audit(folder):
    data=json.loads((folder/"coverage.json").read_text(encoding="utf8"))
    side=json.loads((folder/"mechanisms.json").read_text(encoding="utf8"))
    require(data["sha256"]==side["sha256"],"different rule versions")
    ids=side["entities"]
    ordered=list(ids)
    pool={k for k,obj in ids.items() if obj["kind"]!="BuildingTypes"
          and "candidate" in obj["countries"].values()}
    n=len(ids)
    rows=0
    profiles={"all_ids":Counter(),"candidate_units":Counter()}
    reciprocal={}
    memberships=Counter()
    with (folder/"matrix.csv").open(encoding="utf8",newline="") as f:
        for row in csv.DictReader(f):
            a,b=row["a"],row["b"]
            require(rows<n*n and (a,b)==(ordered[rows//n],ordered[rows%n]),"row missing or out of order")
            rows+=1
            value=row["ratio_b_over_a"]
            if value:
                require(row["a_mode"]==row["b_mode"]=="nominal","conditional paired price")
                va,vb=float(row["a_loss_credits"]),float(row["b_loss_credits"])
                require(0<va<=ids[a]["cost"] and 0<vb<=ids[b]["cost"],"outside fresh asset cap")
                require(math.isclose(float(value),vb/va),"inconsistent ratio")
                require(row["a_slot"] in ids[a]["slots"] and row["b_slot"] in ids[b]["slots"],"slot absent")
                reciprocal[a,b]=float(value)
            for group in profiles:
                if group=="candidate_units" and (a not in pool or b not in pool):
                    continue
                counts=profiles[group]
                counts["pairs"]+=1
                counts["legacy"]+=bool(row["legacy_primary_ratio"])
                counts["priced"]+=bool(value)
                if group=="candidate_units" and value:
                    memberships.update(k for k,state in ids[a]["countries"].items() if state=="candidate")
    require(rows==n*n,"truncated matrix")
    for (a,b),x in reciprocal.items():
        require(math.isclose(x*reciprocal.get((b,a),0),1),"missing reciprocal")
    for group,value in profiles.items():
        item=data[group]
        require(value["pairs"]==item["pairs"] and value["priced"]+sum(item["na"].values())==value["pairs"],
                "invalid aggregate or NA count")
        require(value["legacy"]==item["legacy_primary"]["two_way_credits"] and
                value["priced"]==item["static_nominal"]["two_way_credits"],"price count mismatch")
    for name,bucket in data["countries"].items():
        require(bucket["vs_all_candidates"]["static_nominal"]["two_way_credits"]==memberships[name],
                "country price count mismatch")
    variants=0
    for owner,cases in side["variants"].items():
        require(owner in ids,"unknown branch")
        for record in cases.values():
            targets=[k for members in record.values() for k in members]
            require(len(targets)==n and set(targets)==ids.keys(),"branch coverage mismatch")
            variants+=1
    return dict(version=data["sha256"],rows=rows,prices=len(reciprocal),countries=len(memberships),
                nominal_candidates=profiles["candidate_units"]["priced"],variant_rows=n*variants)


if __name__=="__main__":
    print(audit(Path(sys.argv[1])))
