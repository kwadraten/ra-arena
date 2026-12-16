"""Offline multiplayer survival oracles. Run from the RA Arena root, see SURVIVAL.md."""
import argparse
from hashlib import sha256
from itertools import permutations
import json
from pathlib import Path
from rules_model import parse, enabled


def signed(value):
    return (value+2**31)%2**32-2**31


def admitted(i):
    return (i.get("game_mode",1)!=0 and i.get("frame",1)>0
            and not i.get("passive") and not i.get("defeated"))


def retail_defeat(i):
    if not admitted(i):
        return False
    buildings=i.get("buildings",0)
    if i.get("short_game",True):
        base=signed(sum(i.get("base_units",{}).get(str(k),0) for k in range(3)))
        return buildings<=0 and base<=0
    bonus=i.get("active_yarefn",0) if i.get("build_refinery_2",True) else 0
    return signed(buildings+bonus+sum(i.get(k,0) for k in
            ("active_infantry","active_units","active_aircraft")))==0


def extension_defeat(i):
    """Only when Rules were read the engine extension's way."""
    if not admitted(i) or i["keep_alive_count"]!=0:
        return False
    if i["short_game"]:
        return not any(i["counts"].get(str(idx),0) for idx in i["base_indices"]
                       if 0<=idx<i["capacity"])
    for category,key in (("unit","active_units"),("infantry","active_infantry"),
                         ("aircraft","active_aircraft")):
        if i[key] and any(x["owner"]=="ours" and (not x["limbo"] or x["parasite"])
                          for x in i["objects"][category]):
            return False
    return True


def tracked(short_skip, packed, gatherer):
    """Deltas for adding a building to (building,vehicle) counters."""
    if short_skip:
        return 0,0
    return (0,1) if packed or gatherer else (1,0)


def tracking_example(i):
    b,u=tracked(i.get("insignificant") or i.get("dont_score"),
                i.get("precheck"),i.get("undeploys_into",{}).get("resource_gatherer"))
    sign=1 if i["call"]=="add" else -1
    return b*sign,u*sign


def engine_done(alive, directed, living_human, ai_only=False):
    """Non-passive survivors and ordered alliance edges. Not the host score."""
    mutual=all((a,b) in directed for a,b in permutations(alive,2))
    return mutual or not (living_human or ai_only)


def one_side(survivors, teams):
    if not 0<len(survivors)<len(teams):
        return False
    sides={teams[k] for k in survivors}
    return len(survivors)==1 or (len(sides)==1 and None not in sides)


def judge(teams, defeated, lost, won, terminal=False, timeout=False):
    """Ordinary host only. A None result means still playing."""
    seats=set(teams)
    if not terminal and not one_side(seats-set(defeated),teams):
        return ("timeout",[]) if timeout else None
    active=seats-set(defeated)-set(lost)
    winners=active if one_side(active,teams) else active.intersection(won)
    return "finished",sorted(winners if winners!=seats else [])


def evidence(roster, confirmed):
    """The roster has precedence. No visible house is not proof of defeat."""
    if roster in ("alive","defeated"):
        return roster
    return "observed_support" if confirmed else "unknown"


def stock(rules,art):
    vehicles=set(rules["VehicleTypes"].values())
    bases=[x.strip() for x in rules["General"]["baseunit"].split(",")][:3]
    third=rules["AI"]["buildrefinery"].split(",")[2].strip()
    profiles={}
    for code in set(rules["BuildingTypes"].values()):
        if code not in rules:
            continue
        s=rules[code]
        into=s.get("undeploysinto")
        shape=art.get(s.get("image",code),{}).get("foundation","").lower()
        if into in vehicles and not shape:
            raise ValueError(f"unknown undeploy foundation: {code}")
        gatherer=into in vehicles and enabled(rules.get(into,{}),"resourcegatherer")
        skip=enabled(s,"insignificant") or enabled(s,"dontscore")
        b,u=tracked(skip,into in vehicles and shape=="1x1",gatherer)
        profiles[code]=dict(short=bool(b),vehicle=bool(u),long=bool(b or
                            code==third and not enabled(s,"dontscore")),
                            capture=enabled(s,"capturable"),undeploy=into)
    return dict(base_slots=bases,third_refinery=third,
                registered=len(set(rules["BuildingTypes"].values())),known=len(profiles),
                eligible=sum(v["short"] for v in profiles.values()),
                special={k:v for k,v in sorted(profiles.items()) if v["undeploy"] or
                         k.startswith("CA") and (v["capture"] or v["short"])})


def verify(path):
    read=lambda name: json.loads((path/(name+".json")).read_bytes())
    checks={
        "retail":(read("house_defeat_gate"),retail_defeat,lambda r:"mplayer_defeated" in r["events"]),
        "extension":(read("ares_house_survival")["survival_cases"],extension_defeat,
                     lambda r:"mplayer_defeated" in r["events"]),
        "tracking":([r for r in read("house_tracking") if r["input"]["rtti"]==6],
                    tracking_example,lambda r:(r["counts"]["buildings"],r["counts"]["units"])),
    }
    result={}
    for name,(rows,predict,expected) in checks.items():
        if not rows:
            raise ValueError(f"empty {name} oracle")
        bad=[]
        for row in rows:
            i=row["input"]
            if predict(i)!=expected(row):
                bad.append(dict(case=i["name"],prediction=predict(i),expected=expected(row)))
        result[name]=dict(total=len(rows),mismatches=bad)
    return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ini",type=Path,default=Path("ini/rulesmd.ini"))
    parser.add_argument("--art",type=Path,default=Path("ini/artmd.ini"))
    parser.add_argument("--oracle",type=Path,default=Path("third_party/vera20k/tools/spatial_oracle"))
    args=parser.parse_args()
    raw=args.ini.read_bytes()
    art=args.art.read_bytes()
    result=verify(args.oracle)
    print(json.dumps(dict(ini=sha256(raw).hexdigest(),art=sha256(art).hexdigest(),
                          oracles=result,stock=stock(parse(raw)[0],parse(art)[0])),indent=2))
    return int(any(row["mismatches"] for row in result.values()))


if __name__=="__main__":
    raise SystemExit(main())
