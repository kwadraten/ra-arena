"""Stock YR troop and vehicle cover, see GARRISON.md."""
from collections import Counter
from fractions import Fraction
import json

from atlas import ROOT
from check_economy import load
from economy import chopped, f32, i32
from rules_model import enabled, parse
from timing import cooldown


def admits(*, occupier, own_or_passive, hp, strength, count, capacity, controlled=False,
           stable=True, red_percent=25):
    return (occupier and stable and own_or_passive and not controlled and strength>0
            and hp*100>strength*red_percent and 0<=count<capacity)


def vehicle_type_gate(*, bunkerable, turret, weapon, speed_type, parasite):
    return bunkerable and turret and weapon and speed_type!=3 and not parasite


def weapon(obj,elite):
    return (obj.get("elite_occupy_weapon" if elite else "occupy_weapon")
            or (obj.get("elite_primary") if elite else None) or obj.get("primary"))


def projection(i,w,h):
    crew = i["occupants"]
    occupied = bool(i["can_be_occupied"] and i["can_occupy_fire"] and crew)
    half = min(w,h)//2
    ring = i32(half+i["occupy_range"]+1) if occupied else i["previous_ring"]
    if occupied and 0<=i["fire_index"]<len(crew):
        actor = crew[i["fire_index"]]
        gun = weapon(actor,actor["veterancy"]>=2)
    else:
        b = i["building_weapons"]
        key = "secondary" if i["building_turret_count"] and i["current_weapon_number"] else "primary"
        gun = (b.get("elite_"+key) if i["building_veterancy"]>=2 else None) or b.get(key)
    return [occupied,half,ring,gun]


def rotation(rules,crew,capacity):
    """One cycle of ordinary single-round YR occupant shots, no target acquisition."""
    if not 1<=len(crew)<=capacity<=256:
        raise ValueError("bad occupancy")
    multipliers = rules["CombatDamage"]
    scale = Fraction(f32(multipliers["occupydamagemultiplier"]))
    haste = Fraction(f32(multipliers["occupyrofmultiplier"]))
    guns = []
    for code,elite in crew:
        obj = rules[code]
        if not enabled(obj,"occupier"):
            raise ValueError(code)
        name = weapon(dict(occupy_weapon=obj.get("occupyweapon"),
            elite_occupy_weapon=obj.get("eliteoccupyweapon"),primary=obj.get("primary"),
            elite_primary=obj.get("eliteprimary")),elite)
        gun = rules[name]
        if int(gun.get("burst",1))!=1:
            raise ValueError("burst not modeled")
        guns.append((name,int(gun["damage"]),int(gun["rof"])))
    result = []
    for j,(name,damage,_) in enumerate(guns):
        nxt = guns[(j+1)%len(guns)]
        timer = tuple(int(chopped(Fraction(v//len(guns))/haste)) if haste>0 else v//len(guns)
                      for v in cooldown(nxt[2],1,0))
        result.append((name,int(chopped(damage*scale)),timer))
    return result


def refuge_delta(price, outside_loss, inside_loss, missed_value, exit_cost):
    if not 0<=outside_loss<=1 or not 0<=inside_loss<=1 or min(price,missed_value,exit_cost)<0:
        raise ValueError("invalid hypothesis")
    return price*(outside_loss-inside_loss)-missed_value-exit_cost


def audit(root):
    q = json.loads(load(root/"garrison_oracle/weapon_range.json"))
    dims = {r["foundation_id"]:(r["width"],r["height"]) for r in q["foundations"]}
    misses = []
    for r in q["cases"]:
        i = r["input"]
        prediction = projection(i,*dims[i["foundation_id"]])
        truth = [r[k] for k in ("occupied","half_foundation","ring_bound_cells","current_weapon_id")]
        if prediction!=truth:
            misses.append([i["name"],prediction,truth])
    tanks = json.loads(load(root/"team_recruit_oracle.json"))["tank_bunker"]
    for j,row in enumerate(tanks):
        if vehicle_type_gate(**row["admission"])!=bool(row["admitted"]):
            misses.append(["tank",j])
    return dict(weapon_queries=len(q["cases"]),vehicles=len(tanks),
                vehicle_inputs=len({tuple(sorted(r["admission"].items())) for r in tanks}),
                mismatches=misses)


if __name__=="__main__":
    rules = parse(load(ROOT/"ini/rulesmd.ini"))[0]
    print(Counter(rules[n]["maxnumberoccupants"] for n in set(rules["BuildingTypes"].values())
                  if enabled(rules.get(n,{}),"canbeoccupied")))
    for code in ("E1","E2","INIT"):
        print(code,[rotation(rules,[(code,False)]*n,10)[0] for n in (1,5,10)])
    print(rotation(rules,[("E1",False),("E2",False)],5))
    rows = audit(ROOT/"third_party/vera20k/tools")
    print(rows)
    raise SystemExit(bool(rows["mismatches"]))
