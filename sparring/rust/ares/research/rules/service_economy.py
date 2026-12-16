"""P2 service channels. All prices and absolute frames are game quantities."""
import argparse
from collections import Counter
import json
import math
from pathlib import Path

from economy import deposit, infiltration, oil_income, stock_rate, transfer
from interactions import boolean
from matrix_p0 import Model, roster
from production_clock import quote
from rules_model import enabled, number
from technique_checks import briefing
from yard import ready


def ride(*,window,saved_frames,vehicle_value,occupied,rider_loss,vehicle_loss,
         alternative_flow=0,service_flow=0):
    """Cash-equivalent sensitivity for a surviving ride vs a specified alternative.
    Losses must be incremental vs walking, not the full purchase again.
    """
    if min(vehicle_value,alternative_flow,service_flow)<0 or not 0<=occupied<=window or window<=0:
        raise ValueError("invalid commitment")
    gain=saved_frames*service_flow
    withheld=occupied*alternative_flow
    return dict(earlier_service=gain,foregone=withheld,asset_time=vehicle_value*occupied/window,
                delta=gain-withheld-rider_loss-vehicle_loss)


def spy_kind(r,code):
    b=r[code]
    if not enabled(b,"spyable"):
        return "no_flag"
    if enabled(b,"radar"):
        return "radar"
    if int(b.get("power",0))>0:
        return "blackout"
    if code in {k.strip() for k in r.get("AI",{}).get("buildtech","").split(",")}:
        return "tech"
    if b.get("superweapon") in r.get("SuperWeaponTypes",{}).values():
        return "reset"
    if int(b.get("storage",0))>0:
        return "wallet"
    return {"unittype":"veteran_vehicle","infantrytype":"veteran_infantry"}.get(
            b.get("factory","").lower(),"other")


def espionage(r,target,balance,*,paid,entered):
    if balance<0 or paid<0:
        raise ValueError("invalid spy scenario")
    effect=spy_kind(r,target)
    active=entered and effect!="no_flag"
    received,left,requested=(0,balance,0)
    if active and effect=="wallet":
        received,left,requested=infiltration(0,balance,float(r["General"]["spymoneystealpercent"]))
    return dict(effect=effect if active else "none",received=received,requested=requested,
                denied=balance-left,cash_margin=received+(balance-left)-paid,
                blackout=int(r["General"]["spypowerblackout"]) if active and effect=="blackout" else 0)


def capture(price,engineer,*,held,window,neutral=False,also_earned=0,denied=0,
            consumed=True,alternative=0):
    if min(also_earned,denied,engineer,alternative)<0:
        raise ValueError("nonnegative inputs required")
    if not held and (also_earned or denied):
        raise ValueError("unconfirmed capture")
    swing,service=transfer(price,held,window,neutral=neutral,income_a=also_earned,
                           income_denied=denied,actor_loss=engineer if consumed else 0,
                           opportunity=alternative)
    return dict(cash_margin=swing.cash_a-swing.cash_b,terminal=swing.net,
                gross_asset_frames=service)


def deliveries(*,first,cycle,end,amount,stock,interrupted=()):
    """Cash from actual full loads against a finite pool. Misses skip one window."""
    if cycle<=0 or min(first,end,amount,stock)<0:
        raise ValueError("invalid delivery")
    count=max(0,1+(end-first)//cycle)
    count-=sum(first<=t<=end and (t-first)%cycle==0 for t in set(interrupted))
    return min(stock,count*amount)


def migration(*,end,stationary,relocated,cash_paid,builder_idle,risks):
    """Opportunity prices supplied by a paired scenario. No balance read."""
    if min(cash_paid,builder_idle,risks)<0:
        raise ValueError("negative costs")
    before=deliveries(end=end,**stationary)
    after=deliveries(end=end,**relocated)
    return dict(before=before,after=after,net=after-before-cash_paid-builder_idle-risks)


def service_threshold(cost,benefit,*,power_cost=0,queue_opportunity=0):
    if min(cost,benefit,power_cost,queue_opportunity)<0:
        raise ValueError("invalid benefits")
    return math.ceil((cost+power_cost+queue_opportunity)/benefit) if benefit else None


def shield(g,distance,*,friendly,qualified,avoided,outage_loss,opportunity=0):
    """Distance is engine-style 3D lepton distance. An executed empty shield can cost power."""
    if min(distance,avoided,outage_loss,opportunity)<0:
        raise ValueError("invalid shield scenario")
    benefit=friendly and qualified and distance<256*int(g["forceshieldradius"])
    return dict(in_scope=benefit,duration=int(g["forceshieldduration"]) if benefit else 0,
                blackout=int(g["forceshieldblackoutduration"]),
                margin=(avoided if benefit else 0)-outage_loss-opportunity)


def recharge(r,name):
    section=r[name]
    minutes=number(section.get("rechargetime"))
    return dict(kind=section.get("type"),requires_power=boolean(section,"ispowered",True),
                nominal_frames=int(minutes*900) if minutes and minutes>0 else None,
                unresolved=["enabled","building_present","charge_state","legal_target","avoided_loss"])


def profiles(model):
    r=model.r
    out={}
    for code,entity in model.units.items():
        if not entity["defined"]:
            out[code]=dict(defined=False)
            continue
        obj=r[code]
        base=dict(defined=True,power=number(obj.get("power",0)),
                  prerequisites=obj.get("prerequisite"),cost=entity["cost"],
                  own_line_frames=54*stock_rate(r,code) if entity["cost"] and
                  "traintime" not in obj and "buildtime" not in obj else None,
                  services=[])
        if model.kind[code]=="BuildingTypes":
            base.update(spy=spy_kind(r,code),explicit_capture=enabled(obj,"capturable"),
                        provides=boolean(obj,"basenormal",True),
                        free_unit=obj.get("freeunit"),unpacks=obj.get("undeploysinto"))
            for k in ("factory","factoryplant","orepurifier","cloning","grinding",
                      "infantryabsorb","superweapon","superweapon2","resourcedestination",
                      "producescash","producecashamount","spysat","radar","hospital",
                      "canbeoccupied","bunker","powersunit"):
                if k in obj and obj[k].lower() not in ("no","false","0","none"):
                    base["services"].append(k)
        if "deploysinto" in obj:
            base["deploys_into"]=obj["deploysinto"]
        for key in ("passengers","storage","sizelimit","size"):
            if key in obj:
                base[key]=number(obj[key])
        out[code]=base
    return out


def report(m):
    r=m.r
    g=r["General"]
    out=profiles(m)
    price=lambda code: int(r[code]["cost"])
    oil=sum(income for _,income in oil_income(r,1980))
    mine={}
    for k in ("CMIN","HARV","SLAV"):
        load=int(r[k]["storage"])
        mine[k]={}
        for name in ("0","1"):
            ore=r["Tiberiums"][name]
            v=int(r[ore]["value"])
            base=deposit(0,load,v)
            extra=deposit(0,load,v,scale=1+float(g["purifierbonus"]))-base
            mine[k][ore]=dict(base=base,extra=extra,break_even_full_loads=
                              service_threshold(price("GAOREP"),extra))
    factory={}
    for k in roster(m):
        if m.kind[k]!="VehicleTypes" or not m.units[k]["cost"]:
            continue
        delta=price(k)-quote(price(k),plant=float(r["NAINDP"]["unitscostbonus"]))
        factory[k]=dict(saving=delta,break_even_orders=service_threshold(price("NAINDP"),delta))
    examples=briefing(m)
    return dict(schema=1,sha256=m.i["sha256"],method="conditional stock economics",
        profiles=out,superweapons={k:recharge(r,k) for k in r["SuperWeaponTypes"].values() if k in r},
        spy_categories=Counter(x["spy"] for x in out.values() if "spy" in x),
        infiltration={code:{v:espionage(r,code,v,paid=price("SPY"),entered=True)
                       for v in (0,999,1000,1002,5000)} for code in
                      ("GAREFN","YAREFN","GAPOWR","YATECH","GAPILE","NAWEAP","NAMISL","GACNST")},
        neutral_oil=capture(0,price("ENGINEER"),held=1980,window=1980,neutral=True,also_earned=oil),
        retained_factory=capture(price("NAWEAP"),price("ENGINEER"),held=1980,window=1980),
        recaptured_factory=capture(price("NAWEAP"),price("ENGINEER"),held=500,window=1980),
        harvesting=mine,factory_savings=factory,
        living_slaves=int(r["YAREFN"]["slavesnumber"]),
        replacement_delay=int(r["YAREFN"]["slaveregenrate"]),
        grinder_prereq_met={"yard_only":ready(r,"YAGRND",{"YACNST"}),
                            "fully_served":ready(r,"YAGRND",{"YACNST","YABRCK","YAREFN","YATECH","YAPOWR","YAWEAP"})},
        full_power_cloning={k:service_threshold(price("NACLON"),price(k)) for k in ("E1","E2","INIT")},
        cast_shield={d:shield(g,distance=d,friendly=True,qualified=True,avoided=800,outage_loss=300)
                     for d in (1023,1024)},retail_checks=examples)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--ini",type=Path,required=True)
    p.add_argument("--out",type=Path,required=True)
    args=p.parse_args()
    result=report(Model(args.ini.read_bytes()))
    args.out.parent.mkdir(exist_ok=True,parents=True)
    with args.out.open("x",encoding="utf8") as f:
        json.dump(result,f,allow_nan=False)
    print(result["spy_categories"],len(result["superweapons"]),len(result["profiles"]))
