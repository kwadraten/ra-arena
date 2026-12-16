"""P1 conditional game effects; run with --help from the RA Arena repository."""
import argparse
from collections import Counter
from dataclasses import dataclass
from fractions import Fraction
import json
from math import ceil
from pathlib import Path

import carrier
from garrison import rotation
from economy import chopped, i32
from matrix_p0 import Model, State, child_profile, factor, roster, trigger
from rules_model import enabled, number
from v3_exchange import damage_score


@dataclass(frozen=True)
class Spin:
    stage: int = 0
    value: int = 0

    def update(self,obj,event,ticks=1,elite=False):
        """One stock StageCall. A mission visit with many ticks still changes one stage."""
        if ticks<0:
            raise ValueError("negative ticks")
        if event=="board":
            return Spin()
        levels=[int(obj[("elite" if elite else "")+f"stage{i+1}"])
                for i in range(int(obj["weaponstages"]))]
        if not 0<=self.stage<len(levels):
            raise ValueError("bad stage")
        if event in ("fire","facing","rearm","rotating"):
            value=i32(self.value+ticks*int(obj["rateup"])) if self.value<levels[-1] else self.value
            up=self.stage<len(levels)-1 and self.value>=levels[self.stage]
            return Spin(self.stage+int(up),value)
        if event not in ("idle","invalid"):
            raise ValueError("expected a known unit firing outcome")
        step=i32(ticks*int(obj["ratedown"]))
        value=max(0,i32(self.value-step)) if step else 0
        down=self.stage>0 and value<levels[self.stage-1]
        return Spin(self.stage-int(down),value)


def temporal(strength,process):
    """An element is (consecutive active updates, live damage contributions).
    If the chain becomes empty prior progress is discarded. Transfer while
    another link persists preserves remaining. Starts after actual admission.
    """
    if strength<=0:
        raise ValueError("missing max health")
    remain=strength*10
    elapsed=0
    for ticks,owners in process:
        if ticks<0 or any(d<=0 for d in owners):
            raise ValueError("invalid link schedule")
        if not owners:
            remain=strength*10
        else:
            rate=sum(owners[:52])
            need=ceil(remain/rate)
            if ticks>=need:
                return dict(done=elapsed+need,remaining=0)
            remain-=rate*ticks
        elapsed+=ticks
    return dict(done=None,remaining=remain)


def window(start,end,*,now,eta,rearm=0,projection=0,interval=16):
    """[start,end) effect overlaps a fresh command plus approach, readiness, travel.
    Not a claim of targetability in a disabled state.
    """
    if min(start,now,eta,rearm,projection)<0 or end<start or interval<=0:
        raise ValueError("invalid timing")
    first_order=((now+interval-1)//interval)*interval
    arrival=first_order+max(eta,rearm)+projection
    return max(0,end-max(arrival,start))


def psychedelic(model,b,*,allied=False,available_partners=0):
    w,_,h=trigger(model.r,model.r["CAOS"]["primary"])
    target=model.units[b]
    if not enabled(h,"psychedelic") or not target["defined"]:
        return None
    if allied or model.kind[b]=="BuildingTypes" or model.traits[b].immune:
        return dict(state="refused",hp=0)
    weight=factor(h,target["armor"])
    if weight is None or weight<=0:
        return None
    return dict(state="conditional",hp=0,center_timer=int(float(w["damage"])*weight),
                same_side_possible=available_partners>0,guaranteed_crossfire=0)


def radiation(m,b,frame,level,*,high=False,frozen=False,limbo=False):
    """One supplied local level; no claim that a deployed emitter maintains this value."""
    if level<0 or frame<0:
        raise ValueError("negative state")
    r=m.r["Radiation"]
    if not m.units[b]["defined"]:
        return None
    if (frame%int(r["radapplicationdelay"]) or high or frozen or limbo
            or m.kind[b]=="BuildingTypes" or enabled(m.r[b],"immunetoradiation")):
        return 0
    raw=int(chopped(min(level,int(r["radlevelmax"]))*Fraction(float(r["radlevelfactor"]))))
    mult=factor(m.r[r["radsitewarhead"]],m.units[b]["armor"])
    return int(raw*mult) if mult is not None else None


def lift(*,ground,kind,size,strength,in_factory=False,protected=False,swapping=False):
    return (ground and kind in ("VehicleTypes","AircraftTypes") and not
            (in_factory or protected or swapping) and strength>size)


def intercept(slots,child_hp,hit,rof,exposure,*,first=0):
    """One ideal AA channel targeting a homogeneous group before first release.
    No retarget delay, all released together, synchronous damage; optimistic for AA.
    """
    if min(slots,child_hp,hit,rof)<=0 or min(exposure,first)<0:
        raise ValueError("invalid AA schedule")
    opportunities=0 if first>=exposure else 1+(exposure-first-1)//rof
    return int(slots-min(slots,opportunities//ceil(child_hp/hit)))


def terminal(r,actor,passenger=None):
    """Active object's normal fatal event; not a transport cargo UnInit."""
    event=carrier.fatal(r,actor,passenger)
    if event["death"] is None:
        return event
    w,_,h=trigger(r,event["death"])
    wh=w.get("warhead")
    if enabled(h,"ivanbomb"):
        wh=r["CombatDamage"]["ivanwarhead"]
    h=r.get(wh,{})
    event.update(effect_name=wh,
                 nominal_by_armor={a:event["effect"]*f for a in
                     ("none","flak","plate","light","medium","heavy","wood","steel",
                      "concrete","special_1","special_2") if (f:=factor(h,a)) is not None})
    return event


def parasite_events(r,code,health,strength,*,elite=False,visits=200,infantry=False):
    """After confirmed attachment. Consecutive victim AI calls, no ejection/repair.
    Clock starts at visit 1. Ordinary unprotected targets with full verses only.
    """
    if code not in ("SQD","DRON") or not 0<health<=strength or not 0<=visits<=10000:
        raise ValueError("invalid attachment")
    obj=r[code]
    gun=r[obj.get("eliteprimary",obj["primary"]) if elite else obj["primary"]]
    effect=r[gun["warhead"]]
    roll=enabled(obj,"naval") and enabled(obj,"organic")
    first,period=(70,40) if roll else (1,int(gun["rof"]))
    events=[]
    for visit in range(first,visits+1,period):
        if roll and enabled(effect,"culling"):
            key="conditionyellow" if elite else "conditionred"
            threshold=Fraction(r["AudioVisual"][key].rstrip("%"))/100
            if health<=threshold*strength:
                events.append((visit,"sink",health))
                break
        health=max(0,health-(health if infantry and not roll else int(gun["damage"])))
        events.append((visit,"hit",health))
        if not health:
            break
    return events


def observed_window(*,first,through,now,eta,rearm,projection,channel):
    """Only synchronous temporal contributors may continue an existing warp."""
    if channel=="warped":
        return 0
    if channel not in ("released","exposed","temporal_assist","disrupted"):
        raise ValueError("unknown coordination channel")
    return window(first,through+1,now=now,eta=eta,rearm=rearm,projection=projection)


def sortie(m,actor,target,block,*,elite=False):
    case=m.evaluate(actor,target,State(elite=elite))
    enemy=m.units[target]
    if case.mode!="spawn" or not enemy["hp"] or block.get("reason"):
        return None
    child=block["child"]
    if "sortie" in block:
        slot="eliteprimary" if elite and "eliteprimary" in block["sortie"] else "primary"
        primary=block["sortie"].get(slot) or {}
        d=primary.get("nominal_hp_per_cycle",{}).get(enemy["armor"])
        p=m.r.get(primary.get("projectile"),{})
        count=5 if p and int(p.get("rot","0"))<=1 and not enabled(p,"inviso") else None
    else:
        count=1
        d=block["elite" if elite else "normal"]["damage"].get(enemy["armor"])
    if d is None or count is None or not block["slots"]:
        return None
    survivors=[]
    for n in range(int(block["slots"])+1):
        hp=min(enemy["hp"],d*n*count)
        survivors.append(dict(delivered=n,center_hp=hp,
                              asset=damage_score(enemy["hp"],enemy["cost"],hp)))
    return dict(child=child,per_pass=count,by_delivered=survivors)


def aa_cases(m,block,window_frames):
    """Current rookie slot only. Projectiles and low altitude may shorten the window."""
    rows={}
    for code in m.units:
        shot=m.evaluate(code,block["child"],State(surface="air"))
        if shot.mode not in ("stage","nominal") or not shot.hp:
            continue
        rows[code]=dict(slot=shot.slot,cycle=shot.hp,rof=shot.recovery,
            survivors_by_window={t:intercept(int(block["slots"]),block["hp"],shot.hp,
                                             shot.recovery,t) for t in window_frames})
    return rows


def fragments(m,weapon,*,depth=0):
    """Count caps per successful parent impact; target availability supplied externally."""
    if depth>=3:
        return []
    _,projectile,_=trigger(m.r,weapon)
    secondary=projectile.get("shrapnelweapon")
    if not secondary:
        return []
    count=int(projectile["shrapnelcount"])
    if count<=0:
        raise ValueError("dynamic shrapnel count")
    w=m.r[secondary]
    return [dict(slot=secondary,max_children=count,raw=number(w["damage"]),reach=number(w.get("range"))),
            *fragments(m,secondary,depth=depth+1)]


def report(m):
    units=roster(m)
    beam=int(m.r["NeutronRifle"]["damage"])
    vehicle=int(m.r["CRNeutronRifle"]["damage"])
    effects={}
    for b,obj in m.units.items():
        if not obj["defined"]:
            continue
        hits=m.evaluate("CLEG",b)
        data=dict(radiation_500=radiation(m,b,16,500,high=m.surfaces[b]=="air"),
                  gas=psychedelic(m,b),surface=m.surfaces[b])
        if hits.mode=="conditional" and "temporal" in hits.reason and obj["hp"]:
            s=int(obj["hp"])
            data["warp_calls"]=dict(solo=ceil(10*s/beam),pair=ceil(10*s/(2*beam)),fv=ceil(10*s/vehicle))
        effects[b]=data
    spin={}
    for key in ("YTNK","YAGGUN"):
        for elite in (False,True):
            s=Spin()
            changes=[]
            for tick in range(1,621):
                next_state=s.update(m.r[key],"rearm" if tick<=600 else "invalid",elite=elite)
                if next_state.stage!=s.stage:
                    changes.append([tick,next_state.stage,next_state.value])
                s=next_state
            spin[key+("_elite" if elite else "")]=changes
    air={}
    for actor in ("V3","CARRIER","DRED","BSUB","DEST"):
        block=child_profile(m,actor)
        normal={}
        elite={}
        for b in m.units:
            for branch,rank in ((normal,False),(elite,True)):
                result=sortie(m,actor,b,block,elite=rank)
                if result:
                    branch[b]=result
        air[actor]=dict(normal=normal,elite=elite,aa=aa_cases(m,block,(0,16,32,64,128)))
    r=m.r
    delay=int(r["CombatDamage"]["ivantimeddelay"])
    group=int(r["NABNKR"]["maxnumberoccupants"])
    timing={k:terminal(r,k) for k in ("TERROR","DTRUCK","IVAN","CIVAN")}
    for rider in ("ENGINEER","IVAN","TERROR","E1"):
        timing["FV_"+rider]=terminal(r,"FV",rider)
    return dict(schema=1,sha256=m.i["sha256"],assumption="isolated effect scenarios, no paired ratios",
                attached={a+("_elite" if elite else ""):parasite_events(r,a,hp,hp,elite=elite,visits=2000)
                          for a,hp in (("DRON",int(r["HTNK"]["strength"])),("SQD",int(r["DEST"]["strength"])))
                          for elite in (False,True)},
                fatal=timing,attachment=dict(end=delay,at_end=carrier.attached(delay,delay),
                    later=carrier.attached(delay+1,delay),loaded=carrier.attached(delay+1,delay,limbo=True)),
                garrison={k:{n:rotation(r,[(k,False)]*n,group) for n in range(1,group+1)}
                          for k in ("E1","E2","INIT")},
                channels=effects,spin=spin,sorties=air,
                fragments={k:fragments(m,m.r["SREF"][k]) for k in ("weapon1","eliteweapon1")},
                candidate_outcomes=Counter(effects[k]["gas"]["state"] if effects[k]["gas"] else
                                           "unknown" for k in units))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--ini",type=Path,required=True)
    p.add_argument("--out",type=Path,required=True)
    args=p.parse_args()
    data=report(Model(args.ini.read_bytes()))
    args.out.parent.mkdir(exist_ok=True,parents=True)
    with args.out.open("x",encoding="utf8") as f:
        json.dump(data,f,allow_nan=False)
    print(data["spin"],data["candidate_outcomes"])
    print({a:(len(x["normal"]),len(x["aa"])) for a,x in data["sorties"].items()})
