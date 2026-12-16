"""Conditional P0 game channels. Invoke through rules_model.py matrix."""
import csv
import json
from collections import Counter, defaultdict
from dataclasses import dataclass

import carrier
import interactions as links
from rules_model import (ARMORS, DAMAGE_GATES, direction, enabled, exchange, index_rules,
                         number, parse, ratio)
import v3_exchange as v3


@dataclass(frozen=True)
class State:
    """One directed evaluation. None infers a representative target surface."""
    surface: str | None = None
    rider: str | None = None
    stage: int = 0
    elite: bool = False
    deployed: bool = False
    powered: bool = True
    occupied: bool = False
    links: int = 0
    protected: bool = False
    controlled: bool = False
    installed: bool = False
    infected: bool = False
    mission: str = "idle"
    distance: float | None = None
    moving: bool = False
    loaded: bool = True
    same_owner: bool = False
    visible: bool = True
    draining: bool = False


@dataclass(frozen=True)
class Effect:
    mode: str
    slot: str = ""
    reason: str = ""
    hp: float | None = None
    recovery: float | None = None


def group(entity):
    return entity["registrations"][0][0]


def face(entity,attrs):
    if group(entity)=="AircraftTypes" or enabled(attrs,"balloonhover") or enabled(attrs,"hoverattack"):
        return "air"
    if enabled(attrs,"underwater"):
        return "submerged"
    return "water" if enabled(attrs,"naval") else "land"


def slot_name(obj,n,elite):
    base=("weapon"+str(n+1) if "weaponcount" in obj or "weapon1" in obj else
          ("primary" if n==0 else "secondary" if n==1 else ""))
    return "elite"+base if elite and "elite"+base in obj else base


def factor(effect,armor):
    if armor not in ARMORS:
        return None
    items=effect.get("verses","").split(",")
    if len(items)!=len(ARMORS):
        return None
    s=items[ARMORS.index(armor)].strip()
    value=number(s.removesuffix("%"))
    return value/100 if value is not None and s.endswith("%") else value


def trigger(r,slot):
    action=r.get(slot,{})
    return action,r.get(action.get("projectile"),{}),r.get(action.get("warhead"),{})


def select(r,obj,target,armor,surface,state,building):
    """Representative hostile Techno selector. Position/visibility gates follow."""
    n=lambda k: slot_name(obj,k,state.elite)
    if enabled(obj,"deployfire") and state.deployed:
        return n(int(obj.get("deployfireweapon",1)))
    if enabled(obj,"gunner"):
        if state.rider is not None and state.rider not in r:
            return ""
        return n(int(r.get(state.rider,{}).get("ifvmode",0)))
    if enabled(obj,"isgattling"):
        if not 0<=state.stage<int(obj.get("weaponstages",1)):
            return ""
        return n(state.stage*2+int(surface=="air"))
    if int(obj.get("turretcount",0)) or enabled(obj,"deployfire"):
        return n(0)
    secondary,projectile,wh=trigger(r,obj.get(n(1)))
    if not secondary or enabled(secondary,"neveruse"):
        return n(0)
    _,_,main=trigger(r,obj.get(n(0)))
    if enabled(secondary,"areafire") or enabled(wh,"electricassault"):
        return n(0)
    if enabled(main,"islocomotor") and building:
        return n(1)
    if (enabled(secondary,"drainweapon") and enabled(target,"drainable")
            and not state.draining and not state.same_owner):
        return n(1)
    if factor(wh,armor)==0:
        return n(0)
    if factor(main,armor)==0:
        return n(1)
    if surface in ("water","submerged"):
        rule=int(obj.get("navaltargeting",0))
        if rule==1:
            return n(int(enabled(target,"underwater")))
        if rule==3:
            return n(int(enabled(target,"organic") or enabled(target,"unnatural")))
        if rule==4:
            return n(int(target.get("speedtype","").lower()!="hover" and not enabled(target,"organic")))
        return n(0)
    if surface=="land" and obj.get("landtargeting")=="2":
        return n(1)
    return n(int(surface=="air" and enabled(projectile,"aa")))


class Model:
    def __init__(self,raw):
        self.i=index_rules(raw)
        self.r=parse(raw)[0]
        self.units=self.i["entities"]
        self.kind={k:group(v) for k,v in self.units.items()}
        self.surfaces={k:face(v,self.r.get(k,{})) for k,v in self.units.items()}
        self.traits={k:links.traits(self.r,k,self.kind[k]) for k in self.units if k in self.r}
        # Resolve only unique projectile references. Never fold the section table.
        by_name=defaultdict(list)
        for name in self.r:
            by_name[name.casefold()].append(name)
        self.aliases={}
        for code in self.i["profiles"]:
            w=self.r.get(code,{})
            p=w.get("projectile")
            if p and p not in self.r and len(by_name[p.casefold()])==1:
                resolved=by_name[p.casefold()][0]
                self.aliases[p]=resolved
                w["projectile"]=resolved

    def evaluate(self,a,b,state=State()):
        src,tgt=self.units[a],self.units[b]
        if not src["defined"] or not tgt["defined"]:
            return Effect("unknown","","undefined_id")
        r=self.r
        obj,target=r[a],r[b]
        surface=state.surface or self.surfaces[b]
        if surface not in ("air","land","water","submerged"):
            return Effect("unknown","","surface")
        slot=select(r,obj,target,tgt["armor"],surface,state,self.kind[b]=="BuildingTypes")
        action=src["slots"].get(slot)
        def reject(reason):
            return Effect("blocked",slot,reason)
        if not action or action.lower()=="none":
            return Effect("inactive",slot,"no_slot")
        if not state.visible or state.protected or enabled(target,"immune"):
            return reject("not_exposed")
        if not state.powered and enabled(obj,"powered"):
            return reject("offline")
        if state.occupied:
            return Effect("conditional",slot,"occupant_context")
        w,p,h=trigger(r,action)
        if not w:
            return Effect("unknown",slot,"undefined_slot")
        spawn=enabled(w,"spawner")
        if state.distance is not None:
            reach=number(w.get("range"))
            if reach is None or reach<0:
                return Effect("conditional",slot,"special_range")
            if not float(w.get("minimumrange",0))<=state.distance<=reach:
                return reject("range")
        if not state.loaded:
            return reject("not_ready")
        if enabled(w,"drainweapon"):
            return Effect("drain",slot,"money_if_resource_destination" if
                          enabled(target,"resourcedestination") else "check_power_or_function")
        if surface=="land" and obj.get("landtargeting")=="1":
            return reject("water_only")
        if surface in ("water","submerged"):
            naval=int(obj.get("navaltargeting",0))
            if naval==6 or (naval==0 and surface=="submerged") or (naval==2 and not enabled(target,"underwater")):
                return reject("naval_targeting")
        if surface=="air" and not enabled(p,"aa"):
            return reject("no_aa")
        if spawn:
            if state.moving:
                return reject("moving_carrier")
            child=obj.get("spawns","")
            if child not in r:
                return Effect("unknown",slot,"child_missing")
            return Effect("spawn",slot,child)
        if not p:
            return Effect("unknown",slot,"missing_projectile")
        if surface!="air" and not links.boolean(p,"ag",True):
            return reject("no_ag")
        if factor(h,tgt["armor"])==0:
            return reject("zero_factor")
        for flag,guard in DAMAGE_GATES.items():
            if enabled(h,flag) and guard in (tgt["immunities"] or []):
                return reject("immune_"+flag)
        if enabled(h,"mindcontrol"):
            admitted=links.control(self.traits[a],self.traits[b],count=state.links,
                controlled=state.controlled,installed=state.installed,mission=state.mission,
                same_owner=state.same_owner)
            if admitted in ("admit","replace"):
                return Effect("control",slot,admitted)
            if admitted=="unknown_or_no_manager":
                return Effect("unknown",slot,admitted)
            return reject("control_"+admitted)
        if enabled(h,"parasite"):
            if (self.kind[b]=="BuildingTypes" or not links.boolean(target,"parasiteable",True)
                    or state.infected or state.installed):
                return reject("parasite_host")
            if enabled(obj,"naval") and surface!="water" and surface!="submerged":
                return reject("water_set")
            return Effect("parasite",slot,"organic_or_contact" if self.kind[b]=="InfantryTypes" else "attach")
        status,hit,_=direction(self.i,src,tgt,slot)
        if status!="nominal":
            return Effect("conditional",slot,status)
        if state.same_owner:
            return reject("friendly_context")
        if obj.get("ammo") not in (None,"-1") or self.kind[a]=="AircraftTypes":
            return Effect("conditional",slot,"ammo_or_sortie")
        if enabled(obj,"isgattling"):
            return Effect("stage",slot,"variable_rof",hit,float(w["rof"]))
        return Effect("nominal",slot,"center_only",hit,float(w["rof"]))


def roster(model,country=None,buildings=False):
    return [k for k,v in model.units.items()
            if (buildings or group(v)!="BuildingTypes") and
            ("candidate" in v["countries"].values() if country is None else
             v["countries"].get(country)=="candidate")]


def child_profile(m,code):
    r=m.r
    obj=r[code]
    name=obj["spawns"]
    record=dict(child=name,slots=number(obj.get("spawnsnumber")),
                regen=number(obj.get("spawnregenrate")),reload=number(obj.get("spawnreloadrate")),
                limitations=["survival","launch_window","moving_target","interception","reassignment"],
                evidence="rules+conditional")
    if name not in r:
        return dict(record,reason="missing_child")
    x=r[name]
    record.update(hp=number(x.get("strength")),armor=x.get("armor"))
    if not enabled(x,"missilespawn"):
        record.update(ammo=number(x.get("ammo")),sortie={})
        for slot in ("primary","eliteprimary","secondary"):
            if slot in x:
                record["sortie"][slot]=m.i["profiles"].get(x[slot])
        record["limitations"]+=["return","collision_not_normal_attack"]
        return record
    general=r["General"]
    for prefix in ("v3rocket","dmisl","cmisl"):
        if general.get(prefix+"type")==name:
            break
    else:
        return dict(record,reason="unsupported_missile_family")
    if any(k.startswith("missile.") for k in x):
        return dict(record,reason="custom_payload")
    record["pause"]=number(general.get(prefix+"pauseframes"))
    record["tilt"]=number(general.get(prefix+"tiltframes"))
    try:
        for elite in (False,True):
            key="elite" if elite else "normal"
            if prefix=="v3rocket" and code=="V3":
                record[key]=v3.payload(r,elite)
                record["evidence"]="rules+native_fixture_trace_see_V3.md"
                continue
            channel=prefix+("elite" if elite else "")
            warhead=r["CombatDamage"][channel+"warhead"]
            damage=int(general[channel+"damage"])
            record[key]=dict(section=warhead,base=damage,
                    damage={k:int(damage*f) for k,f in v3.vector(r[warhead]).items()})
    except (KeyError,ValueError,ArithmeticError) as error:
        record["reason"]="unresolved_payload "+str(error)
    return record


def table(g):
    return {k:[int(n) for n in g["overload"+k].split(",")]
            for k in ("count","damage","frames") if "overload"+k in g}


def control_ledger(m,a,b,*,held_frames,window,count=0,replace_code=None,released=False):
    """Temporary asset occupancy only. No simulation credit or cash transfer."""
    if window<=0 or not 0<=held_frames<=window:
        raise ValueError("invalid window")
    event=m.evaluate(a,b,State(links=count))
    if event.mode!="control":
        return dict(status=event.reason)
    old=0
    if event.reason=="replace":
        old=m.units[replace_code]["cost"] if replace_code else None
    value=m.units[b]["cost"]
    delta=(value-old if value is not None and old is not None else None)
    return dict(status=event.reason,cash_delta=0,link_value_delta=delta,
                asset_time_per_side=delta*held_frames/window if delta is not None else None,
                active_at_end=None if delta is None else (0 if released else delta),
                restored_target=released)


def branchbook(m,code):
    r=m.r
    entity=m.units[code]
    obj=r.get(code,{})
    record=dict(kind=group(entity),surface=m.surfaces[code],slots=entity["slots"],
                evidence="rules",cost=entity["cost"],hp=entity["hp"],
                armor=entity["armor"],countries=entity["countries"],
                immunities=entity["immunities"],branches={})
    if code not in m.traits:
        record["evidence"]="undefined"
        return record
    branches=record["branches"]
    if "spawns" in obj:
        branches["spawn"]=child_profile(m,code)
    traits=m.traits[code]
    if traits.capacity is not None:
        c=dict(capacity=traits.capacity,infinite=traits.infinite,requires_power=enabled(obj,"powered"),
               hold_limit_cells=number(obj.get("mindcontrolrangelimit","0")),
               counter=["immune","protected","installed_vehicle","already_controlled","construction","selling"],
               release=["controller_death","single_replaced","powered_tower_off","positive_range_limit"],
               evidence="capture_manager+interactions")
        values=table(r.get("CombatDamage",{}))
        if traits.infinite and len(values)==3:
            c["overload"]={n:links.overload(values,dict(captives=n,calls=96))
                           for n in sorted({0,*(i+1 for i in values["count"])})}
        branches["control"]=c
    if enabled(obj,"gunner"):
        seats=defaultdict(list)
        for rider,category in m.kind.items():
            if category=="InfantryTypes" and rider in r:
                seats[slot_name(obj,int(r[rider].get("ifvmode",0)),False)].append(rider)
        branches["passenger"]=dict(mapped_only=seats,requires=["boarding","seat_free","observed_passenger"])
    if enabled(obj,"canbeoccupied") or enabled(obj,"bunker") or enabled(obj,"opentopped"):
        branches["crew"]=dict(interior=enabled(obj,"canbeoccupied"),tank=enabled(obj,"bunker"),
                              passengers_fire=enabled(obj,"opentopped"),
                              seats=number(obj.get("maxnumberoccupants",obj.get("passengers"))),
                              requires=["actual_occupants","fire_index","mission"])
    if enabled(obj,"isgattling"):
        stages=int(obj.get("weaponstages",1))
        branches["stages"]=[dict(stage=n,ground=slot_name(obj,n*2,False),
                                 air=slot_name(obj,n*2+1,False),
                                 threshold=number(obj.get(f"stage{n+1}")),
                                 elite_threshold=number(obj.get(f"elitestage{n+1}")))
                            for n in range(stages)]
        branches["rate"]=[number(obj.get(k)) for k in ("rateup","ratedown")]
    if enabled(obj,"deployfire"):
        branches["deploy_slot"]=slot_name(obj,int(obj.get("deployfireweapon",1)),False)
    if any(enabled(trigger(r,w)[2],"parasite") for w in entity["slots"].values()):
        branches["parasite"]=dict(water_set=enabled(obj,"naval"),
             blocked=["installed","already_infected","not_parasiteable","limbo","not_alive"],
             requires="live_foot_in_contact")
        if code=="DRON":
            branches["parasite"]["non_naval_outcomes"]={
                event:carrier.drone(event,remaining=n) for event,n in
                (("repair",0),("self_heal",0),("iron_curtain",0),("grinder",0),("teleport",1),("sonic",0))}
        if code=="SQD":
            branches["parasite"]["stock_outcomes"]=dict(sonic="release",
                iron_curtain="release_then_organic_death",held_move="refused",
                owner_death="paralysis_may_persist",evidence="world/squid_grapple_tests.rs")
    return record


def sweeps(m):
    """Evaluate explicit nondefault state variants against every registered target."""
    out={}
    for a,e in m.units.items():
        r=m.r.get(a,{})
        variants={}
        if enabled(r,"gunner"):
            for b,k in m.kind.items():
                if k=="InfantryTypes" and b in m.traits:
                    variants.setdefault("passenger_mode_"+m.r[b].get("ifvmode","0"), State(rider=b))
        if enabled(r,"isgattling"):
            for i in range(min(16,int(r.get("weaponstages",1)))):
                variants[f"stage_{i}"]=State(stage=i)
                variants[f"elite_stage_{i}"]=State(stage=i,elite=True)
        if any(k.startswith("elite") for k in e["slots"]):
            variants["elite"]=State(elite=True)
        if enabled(r,"deployfire"):
            variants["deployed"]=State(deployed=True)
        if enabled(r,"powered") and e["slots"]:
            variants["unpowered"]=State(powered=False)
        if a in m.traits and m.traits[a].capacity:
            variants["full"]=State(links=m.traits[a].capacity)
        if variants:
            out[a]={}
            for key,state in variants.items():
                grouped=defaultdict(list)
                for b in m.units:
                    effect=m.evaluate(a,b,state)
                    grouped["|".join([effect.mode,effect.slot,effect.reason])].append(b)
                out[a][key]=grouped
    return out


def book(m):
    return dict(schema=1,sha256=m.i["sha256"],aliases=m.aliases,
                effects={code:dict(profile=profile,
                            range=number(m.r.get(code,{}).get("range")),
                            minimum=number(m.r.get(code,{}).get("minimumrange","0")),
                            aa=enabled(trigger(m.r,code)[1],"aa"),
                            ag=links.boolean(trigger(m.r,code)[1],"ag",True),
                            fragments=trigger(m.r,code)[1].get("shrapnelweapon"))
                         for code,profile in m.i["profiles"].items()},
                variants=sweeps(m),entities={k:branchbook(m,k) for k in m.units})


class Count:
    def __init__(self,ids):
        self.ids=set(ids)
        self.modes=Counter()
        self.reasons=Counter()
        self.n=0
        self.any=set()
        self.rows=Counter()
        self.before=set()
        self.before_n=0
        self.add=0
        self.remove=0
        self.unpriced=Counter()
        self.retired=Counter()

    def add_pair(self,a,b,e,reverse,valid,legacy):
        self.modes[e.mode]+=1
        self.reasons[e.reason]+=1
        if valid:
            self.n+=1
            self.any.add(a)
        if legacy:
            self.before_n+=1
            self.before.add(a)
        self.add+=valid and not legacy
        self.remove+=legacy and not valid
        self.rows[(a,e.mode)]+=1
        if not valid:
            modes={e.mode,reverse.mode}
            if "unknown" in modes:
                self.unpriced["unknown"]+=1
            elif modes=={"nominal"}:
                self.unpriced["missing_cost"]+=1
            elif modes.issubset({"blocked","inactive","nominal"}):
                self.unpriced["closed_or_inactive"]+=1
            else:
                self.unpriced["special_context"]+=1
            if legacy:
                self.retired["|".join(sorted([e.mode,reverse.mode]))]+=1

    def finish(self,columns=None):
        size=len(self.ids)
        assert sum(self.modes.values())==size*(size if columns is None else columns)
        return dict(count=size,pairs=sum(self.modes.values()),modes=self.modes,reasons=self.reasons,
                    legacy_primary=dict(two_way_credits=self.before_n,with_duel=len(self.before)),
                    static_nominal=dict(two_way_credits=self.n,with_duel=len(self.any)),
                    gained=self.add,removed=self.remove,na=self.unpriced,retired=self.retired,
                    without_nominal_duel=sorted(self.ids-self.any),
                    per_source={a:{mode:self.rows[a,mode] for mode in self.modes if self.rows[a,mode]}
                                for a in sorted(self.ids)})


def compare(m,a,b,ea,eb):
    if ea.mode!="nominal" or eb.mode!="nominal":
        return None,None,None
    row=exchange(m.i,a,b,ea.slot,eb.slot)
    return row["a_loss_credits"],row["b_loss_credits"],row["b_over_a_credits"]


def matrix_report(m,f):
    """All rows refer to the same fixture assumptions. No access to game state."""
    all_ids=list(m.units)
    if len(all_ids)>1024:
        raise ValueError("P0 limit of 1024 unique objects")
    counts=Count(all_ids)
    pool=Count(roster(m))
    nations={country:Count(roster(m,country)) for country in m.i["summary"]["playable"]}
    within={country:Count(bucket.ids) for country,bucket in nations.items()}
    grouped={a:[(bucket,within[c]) for c,bucket in nations.items() if a in bucket.ids]
             for a in pool.ids}
    writer=csv.writer(f)
    writer.writerow(["a","b","a_mode","b_mode","a_slot","b_slot","a_reason","b_reason",
                     "a_cycle_hp","b_cycle_hp","a_loss_credits","b_loss_credits",
                     "ratio_b_over_a","legacy_primary_ratio"])
    table_by_id={a:{b:m.evaluate(a,b) for b in all_ids} for a in all_ids}
    for a in all_ids:
        for b in all_ids:
            ea,eb=table_by_id[a][b],table_by_id[b][a]
            va,vb,quotient=compare(m,a,b,ea,eb)
            legacy=exchange(m.i,a,b)["b_over_a_credits"]
            valid=quotient is not None
            old=legacy is not None
            counts.add_pair(a,b,ea,eb,valid,old)
            if a in pool.ids and b in pool.ids:
                pool.add_pair(a,b,ea,eb,valid,old)
                for bucket,same in grouped[a]:
                    bucket.add_pair(a,b,ea,eb,valid,old)
                    if b in same.ids:
                        same.add_pair(a,b,ea,eb,valid,old)
            writer.writerow([a,b,ea.mode,eb.mode,ea.slot,eb.slot,ea.reason,eb.reason,
                             ea.hp,eb.hp,va,vb,quotient,legacy])
    return dict(schema=1,sha256=m.i["sha256"],all_ids=counts.finish(),
                candidate_units=pool.finish(),countries={
                    c:dict(vs_all_candidates=b.finish(len(pool.ids)),within=within[c].finish(),
                           candidate_including_buildings=len(roster(m,c,True)))
                    for c,b in nations.items()})


def generate(raw,path):
    m=Model(raw)
    files=[path/name for name in ("matrix.csv","mechanisms.json","coverage.json")]
    if any(file.exists() for file in files):
        raise ValueError("choose a new output directory; existing results are retained")
    side=book(m)
    path.mkdir(parents=True,exist_ok=True)
    with files[0].open("x",newline="",encoding="utf8") as f:
        report=matrix_report(m,f)
    for filename,data in zip(files[1:],(side,report)):
        with filename.open("x",encoding="utf8") as f:
            json.dump(data,f,indent=2,allow_nan=False)
    return report
