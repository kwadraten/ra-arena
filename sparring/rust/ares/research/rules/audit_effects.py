"""Independent native fixture replay. Pass third_party/vera20k/tools/spatial_oracle."""
from collections import Counter
import json
from math import isqrt
from pathlib import Path
import sys

from phase_effects import Spin


def distance(a,b):
    """Positive ordinary coordinates; truncate significand before square root.
    For small ranges (<8192) the integer part survives the table mantissa chop.
    """
    length=sum((x-y)**2 for x,y in zip(a,b))
    if length>=8192**2:
        raise ValueError("outside short range audit")
    shift=max(0,length.bit_length()-14)
    return isqrt((length>>shift)<<shift)


def warp(row):
    data=row["input"]
    attacks=data["attackers"]
    if data["name"]=="corrupt_head":
        return None
    first=attacks[0]
    leave=(first.get("open_topped") and
           distance(first["coords"],data["target"]["coords"])>7*256)
    hit=0 if leave else sum(x["damage"] for x in attacks[:52])
    return data["warp_remaining"]-hit


def replay(history,g):
    data=history["input"]
    params={**g["types"][data["type"]],**data.get("type_overrides",{})}
    s={**g["initial"],**data.get("initial",{})}
    stages=int(params["weapon_stages"])
    supported=(0<stages<=6 and 0<=s["stage"]<stages and
               all(c["op"] in ("increase","update") and 0<=c["arg"] for c in history["calls"]))
    if not supported:
        return None
    unit=dict(weaponstages=stages,rateup=params["rate_up"],ratedown=params["rate_down"])
    for i in range(stages):
        unit[f"stage{i+1}"]=params["stage"][i]
        unit[f"elitestage{i+1}"]=params["elite_stage"][i]
    state=Spin(s["stage"],s["value"])
    verdict=Counter()
    for c in history["calls"]:
        state=state.update(unit,"fire" if c["op"]=="increase" else "idle",c["arg"],s["veterancy"]>=2)
        verdict["pass" if (state.stage,state.value)==(c["stage"],c["value"]) else "mismatch"]+=1
    return verdict


def audit(folder):
    def load(name):
        return json.loads((folder/(name+".json")).read_bytes())
    results=Counter()
    failures=[]
    g=load("gattling_stage")
    for history in g["histories"]:
        verdict=replay(history,g)
        if verdict is None:
            results["spin_unsupported"]+=1
            continue
        results["spin_histories"]+=1
        results["spin_pass"]+=verdict["pass"]
        results["spin_mismatch"]+=verdict["mismatch"]
        if verdict["mismatch"]:
            failures.append(history["input"]["name"])
    for row in load("temporal_update"):
        value=warp(row)
        if value is None:
            results["warp_unsupported"]+=1
        elif value==row["attackers"][0]["warp_remaining"]:
            results["warp_pass"]+=1
        else:
            results["warp_mismatch"]+=1
            failures.append(row["input"]["name"])
    return dict(summary=results,failures=failures)


if __name__=="__main__":
    print(audit(Path(sys.argv[1])))
