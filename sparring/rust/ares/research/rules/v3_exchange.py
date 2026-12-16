"""Offline, game-only conditional V3 profiles; no action rights or learned win rate.
Run at repo root: python -B sparring/rust/ares/research/rules/v3_exchange.py
--ini ini/rulesmd.ini --oracle third_party/vera20k/tools/rocket_oracle
--out runtime/ares/rules/v3.json [--seat runs/.../0000/ares.jsonl].
"""
import argparse
from collections import Counter
from decimal import Decimal
import hashlib
import json
import math
from pathlib import Path

from rules_model import ARMORS, direction, enabled, index_rules, number, parse
from economy import duration, f32, step_rate


def vector(wh):
    tokens = wh["verses"].split(",")
    if len(tokens)!=len(ARMORS):
        raise ValueError("missing versus channel")
    values = [Decimal(s.strip().removesuffix("%"))/(100 if "%" in s else 1) for s in tokens]
    if any(not n.is_finite() or n<0 for n in values):
        raise ValueError("unsupported armor channel")
    return dict(zip(ARMORS,values))


def payload(r,elite):
    g,v=r["General"],r["V3"]
    child=v["spawns"]
    slot=r[v.get("eliteprimary",v["primary"]) if elite else v["primary"]]
    if (not enabled(slot,"spawner") or g["v3rockettype"]!=child or not enabled(r[child],"missilespawn")
            or int(v["spawnsnumber"])!=1 or any(k.startswith("missile.") for k in r[child])):
        raise ValueError("custom spawn pool or payload requires another model")
    section=r.get("CombatDamage",{}).get("v3elitewarhead" if elite else "v3warhead","V3EWH" if elite else "V3WH")
    wh=r[section]
    wait=int(g["v3rocketpauseframes"])+int(g["v3rockettiltframes"])
    regen=int(v["spawnregenrate"])
    rof=int(slot["rof"])
    base=int(g["v3rocketelitedamage" if elite else "v3rocketdamage"])
    if min(base,regen,rof)<=0 or wait<0:
        raise ValueError("invalid cycle")
    return dict(base=base, section=section, damage={a:int(f*base) for a,f in vector(wh).items()},
                radius=float(wh["cellspread"]),edge=float(wh["percentatmax"]),
                ranges=[float(slot["minimumrange"]),float(slot["range"])],
                regen=regen,wait=wait,rof=rof,nominal=max(rof,regen+wait),child=child)


def shots(hp,d):
    return math.ceil(hp/d) if hp and d and d>0 else None


def damage_score(hp,price,hit):
    if not hp or price is None or hit is None:
        return None
    return round(min(hp,hit)*price/hp,3)


def cycle_frames(r,k):
    obj=r[k]
    if "traintime" in obj or "buildtime" in obj:
        return None
    raw=duration(int(obj["cost"]),f32(r["General"]["buildspeed"]),1,
                 f32(obj.get("buildtimemultiplier","1")),1,1,0,1,1,1,1)
    return step_rate(raw)*54


def opportunities(horizon,first,interval):
    return 0 if first>horizon else 1+(horizon-first)//interval


def escape(speed,frames):
    # Perfect unimpeded motion is a stress case; terrain and turning may slow it.
    if speed is None or speed<0:
        return None
    return math.floor(speed*256/100)*frames/256


def defended(hit,retention,through,launched):
    # Explicit independent conditional scenarios, not samples or fit parameters.
    if hit is None or not all(0<=s<=1 for s in (retention,through,launched)):
        raise ValueError("invalid scenario")
    return hit*retention*through*launched


def approach(r,distance):
    """Fast straight line to an unobstructed point. No turning or collision."""
    obj=r["HTNK"]
    step=escape(number(obj.get("speed")),1)
    reach=number(r[obj["primary"]].get("range"))
    if not step or reach is None:
        return None
    return math.ceil(max(0,distance-reach)/step)


def anti_air(index,r,obj):
    """Slot feasibility only. Does not guarantee simultaneous or automatic AA."""
    results={}
    for slot,action in obj["slots"].items():
        weapon=r.get(action,{})
        projectile=r.get(weapon.get("projectile"),{})
        if not enabled(projectile,"aa"):
            continue
        child=index["entities"][r["V3"]["spawns"]]
        status,d,_=direction(index,obj,child,slot)
        cycles=shots(child["hp"],d)
        rof=number(weapon.get("rof"))
        results[slot]=dict(status=status,amount=d,cycles=cycles,
                           reach=number(weapon.get("range")),rof=rof,
                           cycle_gap_frames=(cycles-1)*rof if cycles and rof else None)
    return results


def classify(obj,attrs):
    if not obj["defined"] or not obj["hp"] or obj["armor"] not in ARMORS:
        return "unknown"
    if enabled(attrs,"immune") or enabled(attrs,"insignificant") and enabled(attrs,"invisible"):
        return "unsupported"
    group=obj["registrations"][0][0]
    if group=="AircraftTypes" or enabled(attrs,"balloonhover"):
        return "air_conditional"
    return "structure" if group=="BuildingTypes" else "mobile_conditional"


def profile(index,r,code,normal,elite,flight):
    obj=index["entities"][code]
    attrs=r.get(code,{})
    mode=classify(obj,attrs)
    hp,cost,armor=obj["hp"],obj["cost"],obj["armor"]
    result=dict(mode=mode,hp=hp,cost=cost,armor=armor,
                aa_slots=anti_air(index,r,obj))
    if mode in ("unknown","unsupported","air_conditional"):
        return result
    stationary=mode=="structure"
    speed=0 if stationary else number(attrs.get("speed"))
    result["max_straight_cells"]=[escape(speed,f) for f in flight]
    for key,block in (("normal",normal),("elite",elite)):
        damage=block["damage"][armor]
        n=shots(hp,damage)
        distance=result["max_straight_cells"][0]
        value=damage_score(hp,cost,damage)
        result[key]=dict(center=damage,center_shots=n,
            early_continuous_escape=distance>block["radius"] if distance is not None else None,
            frames_to_leave_point_radius=(math.floor(block["radius"]/escape(speed,1))+1
                                         if speed and escape(speed,1) else None),
            center_hp_credit=value,one_hit_credit_per_launcher=(round(value/float(r["V3"]["cost"]),4)
                   if value is not None else None),
            per_frame_center_hp=round(damage/block["nominal"],4),
            scenario_hp_credit=[defended(value,*s) for s in ((1,1,1),(1,.5,1),(.5,.5,1),(0,1,1))]
                if value is not None else None)
    status,hit,_=direction(index,index["entities"]["HTNK"],obj,"primary")
    result["regular_alternative"]=dict(code="HTNK",status=status,center=hit,center_shots=shots(hp,hit))
    return result


def comparison(row,r,portfolio):
    """Equal production budgets against a stream of identical, undamaged targets.

    Replacement equivalents are bounded by one target per opportunity.
    No second count for destroyed production or experience. A procurement
    saving requires a nonzero field use of the freed line, so keep it separate.
    """
    if not row.get("cost") or not row.get("regular_alternative",{}).get("center"):
        return None
    regular=row["regular_alternative"]
    hp,cost=row["hp"],row["cost"]
    v3,alt=portfolio["V3"],portfolio["HTNK"]
    if not v3 or not alt:
        return None
    def value(d):
        return min(1,d/hp)*cost
    # At 12 cells the conventional alternative must approach or cannot fire.
    rate=value(regular["center"])
    ref=alt["opportunities"]*rate
    answer=dict(alt_credit_if_always_in_range=round(ref,2),
                alt_credit_when_excluded=0,freed_line_frames=alt["line_frames"]-v3["line_frames"])
    for key in ("normal","elite"):
        center=value(row[key]["center"])
        ideal=v3["opportunities"]*center
        # Write P_v = P_launch * P_retain_given_launch * P_effective_given_retain.
        # Indifference includes the extra replacement losses of one portfolio.
        extra=int(r["V3"]["cost"])
        thresholds=[]
        for exposure in (0,.25,1):
            thresholds.append(dict(regular_exposure=exposure,
                equal_loss=(round(ref*exposure/ideal,5) if ideal else None),
                one_more_launcher_lost=(round((ref*exposure+extra)/ideal,5) if ideal else None)))
        answer[key]=dict(ideal_stream_credit=round(ideal,2),required_effective_fraction=thresholds,
                         isolated_target_cap=cost)
    return answer


def incremental_commitment(r,code,grid,spare,*,existing=False):
    """Increment of one response over a baseline with the same grid.

    One already-available power provider type, no change to discounts, assumes
    all unlocks. Capacity occupation is a separate vector, not extra cash.
    """
    item=r[code]
    load=max(0,-int(item.get("power","0"))) if not existing else 0
    if spare<0:
        raise ValueError("preexisting brownout needs a separate baseline")
    extra=max(0,load-spare)
    plants=math.ceil(extra/int(r[grid]["power"])) if extra else 0
    cash=0 if existing else int(item["cost"])
    return dict(item=code,existing=existing,grid=grid,spare=spare,load=load,
                missing=extra,plants=plants,base_cash=cash,prerequisite=item.get("prerequisite"),
                line="defense" if item.get("buildcat","").lower()=="combat" else
                    ("structure" if "buildcat" in item else "vehicle"),
                line_frames=0 if existing else cycle_frames(r,code),
                power_cash=plants*int(r[grid]["cost"]) if plants else 0,
                power_line_frames=plants*cycle_frames(r,grid) if plants else 0)


def marginal(entry,base,after,alternative,*,shared,grid_shared,price_gap=0):
    """All monetary inputs are HP-replacement scenarios, never match scores.

    base/after include the respective losses of either strategy. A decision
    still needs causal evidence, so the default induced credit is zero.
    """
    if not 0<=shared<=1 or not 0<=grid_shared<=1:
        raise ValueError("invalid reusable fraction")
    q=(1-shared)*entry["base_cash"]+(1-grid_shared)*entry["power_cash"]
    gap=base-alternative-price_gap
    slope=after-base+q
    root=-gap/slope if slope else None
    return dict(response_only_cash_equivalent=q,without_induced=gap,
                if_induced=gap+slope,slope=slope,
                tie_at=root if root is not None and 0<=root<=1 else None,
                assumed_shared=shared,assumed_grid_shared=grid_shared,
                conditional_margin={str(p):gap+p*slope for p in (0,.25,.5,.75,1)},
                empirical_induction_credit=0)


def defense_cases(r,index,rows):
    """Not a probability model. A stock one-launch window for sensitivity."""
    if not all(k in r for k in ("NAPOWR","NAFLAK","NARADR","NAWEAP")):
        return {}
    row=rows["NAWEAP"]
    if not row.get("normal",{}).get("center_hp_credit"):
        return {}
    unopposed=row["normal"]["center_hp_credit"]
    # One already reachable replacement-credit goal, five regular impacts.
    alt=min(row["cost"],5*damage_score(row["hp"],row["cost"],
                                       row["regular_alternative"]["center"]))
    out=dict(reference="NAWEAP",base=unopposed,interrupted=0,alternative=alt,
             radar=incremental_commitment(r,"NARADR","NAPOWR",0),cases={})
    for code in ("NAFLAK","HTK","NASAM","FV","YAGGUN"):
        if code not in r or code not in index["entities"]:
            continue
        grid={"NAFLAK":"NAPOWR","NASAM":"GAPOWR"}.get(code)
        cases={}
        for state,spare in (("existing",50),("new",50),("new_without_headroom",0)):
            if not grid and not spare:
                continue
            entry=incremental_commitment(r,code,grid,spare,existing=state=="existing")
            base=0 if state=="existing" else unopposed
            cases[state]=dict(commitment=entry,
                curves=[marginal(entry,base,0,alt,shared=s,grid_shared=t)
                        for s,t in ((0,0),(.25,1),(.75,1),(1,1))])
        out["cases"][code]=cases
    return out


def purchase(r,index,code,horizon,budget,first):
    obj=index["entities"][code]
    cycle=cycle_frames(r,code)
    if cycle is None or not obj["cost"] or obj["cost"]<=0:
        return None
    trainable=min(int(budget//obj["cost"]),horizon//cycle)
    if trainable>512:
        raise ValueError("oversized scenario")
    if code=="V3":
        period=payload(r,False)["nominal"]
    else:
        period=int(r[r[code]["primary"]]["rof"])
    windows=sum(opportunities(horizon,(i+1)*cycle+first,period) for i in range(trainable))
    return dict(vehicles=trainable,remaining=budget-trainable*obj["cost"],
                line_frames=trainable*cycle,cycle=cycle,opportunities=windows,
                first_after_delivery=first)


def oracle(path):
    """Native move/flight traces are separate from live public seat data."""
    records={}
    checksums={}
    for kind in ("flight","spawn_manager"):
        raw=(path/(kind+".json")).read_bytes()
        checksums[kind]=hashlib.sha256(raw).hexdigest()
        records[kind]={v["name"]:v for v in json.loads(raw)}
    flights={}
    for k,v in records["flight"].items():
        if not k.startswith("v3_"):
            continue
        frames=v["output"]["frames"]
        damage=[(i+1,e[1],e[2],e[3]) for i,s in enumerate(frames)
                for e in s["events"] if e[0]=="area_damage"]
        flights[k]=dict(speed=v["input"]["type_speed"],frames=len(frames),impact=damage)
    s=records["spawn_manager"]["v3_cycle"]["output"]["steps"]
    ev=[e for step in s for e in step["events"]]
    return dict(sha256=checksums,flights=flights,launch=[e[0] for e in ev if e[1]=="launch"],
                refill=[e[0] for e in ev if e[1]=="create_object"])


def validate_oracle(data,normal,elite):
    """Checks against the bundled game traces, not asserted for a custom mod."""
    flights=data["flights"]
    early=flights["v3_dead_on_the_rail"]["impact"]
    late=flights["v3_shot_down_in_cruise"]["impact"]
    checks=dict(
        same_destination=flights["v3_second_move_to_is_ignored"]==flights["v3_east"],
        early_air_event=bool(early and early[0][1][2]>0),
        cruise_air_event=bool(late and late[0][1][2]>0),
        censored=sum(not item["impact"] for item in flights.values())==2,
    )
    for key,record in flights.items():
        elite_test=key=="v3_elite_turns_north"
        block=elite if elite_test else normal
        checks[key]=(record["speed"]==38 and
            all(frame==record["frames"] and d==block["base"] and wh==block["section"]
                for frame,_,d,wh in record["impact"]))
    launch,refill=data["launch"],data["refill"]
    checks.update(scripted_cycle=refill[0]-launch[0]==normal["wait"]+normal["regen"],
                  relaunch=launch[1]>refill[0],interrupted=refill[1]-launch[1]<normal["nominal"])
    return checks


def view(rows):
    orders=[]
    prior={}
    last={}
    drops=[]
    other=0
    for i,r in enumerate(rows):
        if r["frame"]!=16*i:
            raise ValueError("missing observation")
        l=r["ledger"]
        now={}
        for c,x,y,hp in l["sites"]:
            k=(c,x,y)
            if k in now:
                raise ValueError("ambiguous target")
            now[k]=hp
            if k in last and hp<last[k] and k in prior:
                drops.append([r["frame"],*k,last[k],hp])
        for k in list(prior):
            if k not in now:
                del prior[k]
            else:
                for order in prior[k]:
                    order["through"]=r["frame"]
        for actor,_,_,c,x,y,hp in l["attacks"]:
            if actor=="V3":
                order=dict(frame=r["frame"],site=[c,x,y],hp=hp,through=None)
                orders.append(order)
                if (c,x,y) in now:
                    order["through"]=r["frame"]
                    key=(c,x,y)
                    if key not in prior or prior[key][0]["frame"]!=r["frame"]:
                        prior[key]=[]
                    prior[key].append(order)
            else:
                other+=1
        last=now
    return dict(orders=orders,drops_on_previously_ordered_site=drops,other_attacks=other)


def build(raw,flight=(172,306),budget=7200,horizon=9600):
    r=parse(raw)[0]
    index=index_rules(raw)
    a,b=payload(r,False),payload(r,True)
    out={k:profile(index,r,k,a,b,flight) for k in index["entities"]}
    summary=Counter(x["mode"] for x in out.values())
    portfolios={k:purchase(r,index,k,horizon,budget,delay) for k,delay in
                (("V3",max(flight)),("HTNK",32))}
    travel=approach(r,12)
    portfolios["HTNK_12_cells"]=purchase(r,index,"HTNK",horizon,budget,32+travel) if travel is not None else None
    for row in out.values():
        row["comparison"]=comparison(row,r,portfolios)
    return dict(schema=1,sha256=index["sha256"],summary=summary,targets=out,normal=a,elite=b,
                air_defense=defense_cases(r,index,out),
                budget=budget,horizon=horizon,portfolios=portfolios,flight_scenarios=flight)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--ini",type=Path,required=True)
    p.add_argument("--oracle",type=Path,required=True)
    p.add_argument("--out",type=Path,required=True)
    p.add_argument("--seat",type=Path,nargs="*")
    args=p.parse_args()
    report=build(args.ini.read_bytes())
    report["native"]=oracle(args.oracle)
    report["trace_checks"]=validate_oracle(report["native"],report["normal"],report["elite"])
    report["seats"]={}
    for seat in args.seat or ():
        with seat.open(encoding="utf8") as f:
            report["seats"][str(seat)]=view(json.loads(row) for row in f)
    args.out.parent.mkdir(exist_ok=True,parents=True)
    args.out.write_text(json.dumps(report,ensure_ascii=False,allow_nan=False),encoding="utf8")
    print(report["summary"],report["portfolios"])
    print(report["native"]["launch"],report["native"]["refill"])
