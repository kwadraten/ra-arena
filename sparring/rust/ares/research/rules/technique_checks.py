"""Independent stock probes. Sources and classifications live in TECHNIQUES.md.
python -B sparring/rust/ares/research/rules/technique_checks.py ini/rulesmd.ini
"""
from argparse import ArgumentParser
from dataclasses import asdict
from pathlib import Path
import json

from carrier import radio
from garrison import admits
from interactions import boolean
from matrix_p0 import Model, State, branchbook, control_ledger
from rules_model import enabled
from timing import first_shot, turn
from variants import fire, passive
from yard import refund


def charge(retained,*,online,sufficient):
    """After the building's prune and sample, no change in house totals."""
    if retained<0:
        raise ValueError("negative charger count")
    return dict(operational=online or retained>=2,
                boosted=retained>=3 or (retained>=1 and online and sufficient))


def chrono(g,distance):
    if distance<0:
        raise ValueError("negative distance")
    low=int(g["chronominimumdelay"])
    divisor=int(g["chronodistancefactor"])
    if not enabled(g,"chronotrigger") or distance<int(g["chronorangeminimum"]):
        return max(low,0)
    return max(low,0,distance//divisor if divisor>0 else 0)


def link_alive(*,distance,limit=0,controller_alive=True,target_alive=True,
               powered_tower_off=False,displaced=False):
    """Distance in cells for a positive type limit. Caller handles special removals."""
    return (controller_alive and target_alive and not powered_tower_off and
            not displaced and (limit<=0 or distance<=limit))


def moving_gate(m,code,count=0,angle=16384):
    """A moving vehicle and a visible object. Query passive and explicit gates separately."""
    obj=m.r[code]
    slot=m.r[obj["primary"]]
    proj=m.r.get(slot.get("projectile"),{})
    captor=m.traits[code]
    full=captor.capacity is not None and not captor.infinite and count>=captor.capacity
    can_scan=passive({"class":"unit","mission":"move","nav_com":"other",
                      "balloon_hover":False,"capture_full":full,
                      "opportunity_fire":enabled(obj,"opportunityfire"),
                      "can_passive_acquire":boolean(obj,"canpassiveaquire",True)})
    verdict=fire({"class":"unit","firer":dict(navcom=True),
                  "firer_type":dict(turret=enabled(obj,"turret"),mobile_fire=boolean(obj,"mobilefire",True)),
                  "verdicts":dict(direction_to_target=angle),
                  "projectile":dict(rot=int(proj.get("rot",0))),
                  "weapons":[dict(omni_fire=enabled(slot,"omnifire"),
                                  fire_while_moving=boolean(slot,"firewhilemoving",True))]})
    return dict(can_scan=can_scan,fire_slice=verdict,detect_disguise=enabled(obj,"detectdisguise"))


def rotate(*,ready,return_to_range,angle,rot,order=0):
    """Shot opportunity compared with an already aligned actor holding position."""
    aim=turn(0,angle,rot)
    still=first_shot(order,ready,0,order)
    moving=first_shot(order,ready,aim,return_to_range)
    return dict(aim=aim,earliest=moving,delay=moving-still)


def drain(obj,rules,*,first,end,spendable,output,linked=True,left=None):
    """Stock common-step interval [first,end), no other wallet changes.
    left is the first off-cell update. If cessation coincides with a debit,
    entity ordering matters, so report bounds. output is actual contribution.
    """
    if not 0<=first<=end or spendable<0 or output<0 or (left is not None and left<first):
        raise ValueError("invalid drain scenario")
    if not linked or not enabled(obj,"drainable"):
        return dict(link=False,transfer=[0,0],house_outage=False)
    step=int(rules["drainmoneyframedelay"])
    amount=int(rules["drainmoneyamount"])
    if step<=0 or amount<0:
        raise ValueError("nonstock debit")
    stops=None if left is None else left+(2-left)%16
    def debit(until):
        if not enabled(obj,"resourcedestination"):
            return 0
        count=(until-1)//step-(first-1)//step
        return min(max(0,count)*amount,spendable)
    lower=end if stops is None else min(stops,end)
    upper=end if stops is None else min(stops+1,end)
    return dict(link=True,recheck=stops,transfer=[debit(lower),debit(upper)],
                house_outage=output>0,sellable_while_linked=False)


def recycler(r,actor,*,cargo=(),arena=True,entered=True):
    """Flat list with actor and supplied first- or second-level contents.
    No live command inferred. Normal player, unit price factors both 1."""
    payload=(actor,*cargo)
    if arena and any(code.upper()=="BRUTE" for code in payload):
        return dict(status="arena_refused",credits=0)
    if not entered:
        return dict(status="no_entry",credits=0)
    percent=r["General"]["refundpercent"]
    if not percent.endswith("%"):
        raise ValueError("expected integer percent")
    credits=sum(refund(int(r[code]["cost"]),percent=int(percent[:-1]),
                       soylent=int(r[code].get("soylent","0"))) for code in payload)
    return dict(status="conditional_entry",credits=credits)


def briefing(model):
    r=model.r
    def pair(a,b,**args):
        return asdict(model.evaluate(a,b,State(**args)))
    def seats(transport,rider):
        car=r[transport]
        size=int(r[rider].get("size",1))
        slots=int(car["passengers"])
        return [n for n in range(slots) if radio(slots,[size]*n,size,int(car["sizelimit"]))==1]
    def hold(actor):
        tower=r["NABNKR"]
        return admits(occupier=enabled(r[actor],"occupier"),own_or_passive=True,
                    hp=600,strength=int(tower["strength"]),count=0,
                    capacity=int(tower["maxnumberoccupants"]))
    def power(count):
        plant=r["YAPOWR"]
        return int(plant["power"])+int(plant["extrapower"])*count
    def defensive(code):
        attrs=r[code]
        return dict(extends=boolean(attrs,"basenormal",True),powered=enabled(attrs,"powered"),
                    prime=pair("YURIPR",code)["mode"],disk=pair("DISK",code)["slot"])
    return dict(schema=1,sha256=model.i["sha256"],
        assumptions=["scenario_only","stock_unmodified","no_claim_of_live_action"],
        move={k:[moving_gate(model,k,count=3,angle=v) for v in (0,16384)]
              for k in ("MIND","HTNK","MTNK","APOC")},
        rotation=[rotate(ready=ready,return_to_range=back,angle=16384,rot=int(r["HTNK"]["rot"]))
                  for ready,back in ((0,0),(60,40),(60,80))],
        mental=dict(
            retained=[link_alive(distance=25),link_alive(distance=25,limit=7),
                      link_alive(distance=2,powered_tower_off=True)],
            replace=control_ledger(model,"YURI","E1",held_frames=48,window=96,
                                   count=1,replace_code="HTNK",released=True),
            overload=branchbook(model,"MIND")["branches"]["control"].get("overload"),
            tower_full=pair("YAPSYT","HTNK",links=3),
            immune=pair("YAPSYT","ROBO"),
            pulse={code:enabled(r[r[r[code]["secondary"]]["warhead"]],"affectsallies")
                   for code in ("YURI","YURIPR")},
            rear=pair("YURI","HTNK",distance=9),
            commando_elite=pair("PTROOP","HTNK",elite=True,links=1,distance=12),
            commando_c4=enabled(r["PTROOP"],"c4")),
        magnet={k:pair("TELE",k) for k in ("E1","HTNK","GAPOWR")},
        drains={k:drain(r[k],r["CombatDamage"],first=16,end=112,spendable=75,
                         output=max(0,int(r[k].get("power",0))),left=90)
                for k in ("GAREFN","NAREFN","YAREFN","NAPOWR","YAGGUN","NAWEAP")},
        grid=dict(charge_low=[charge(n,online=False,sufficient=False) for n in range(4)],
                  charge_high=[charge(n,online=True,sufficient=True) for n in range(4)],
                  full_hp_absorber=[power(n) for n in range(int(r["YAPOWR"]["passengers"])+1)]),
        defenses={k:defensive(k) for k in ("NABNKR","NATBNK","YAGGUN","YAPSYT","TESLA","GAPILL")},
        garrison={k:hold(k) for k in ("E1","E2","INIT","GGI","YURI")},
        refund={k:recycler(r,k) for k in ("BRUTE","E1","HTNK","LTNK")},
        baseline_brute=recycler(r,"BRUTE",arena=False),
        blocked_cargo=recycler(r,"SAPC",cargo=["BRUTE"]),
        nonentered=recycler(r,"HTNK",entered=False),
        chrono={cells:chrono(r["General"],cells*256) for cells in (2,6,18,40)},
        ifv={k:dict(action=r["FV"][pair("FV","E1",rider=k)["slot"]],outcome=pair("FV","E1",rider=k))
             for k in ("ENGINEER","YURI","PTROOP","CLEG","GGI","IVAN","TERROR")},
        size_only={t+"_"+u:len(seats(t,u)) for t,u in
                   (("HTK","SHK"),("HTK","DESO"),("HTK","TERROR"),("SAPC","DTRUCK"))},
        squid={k:pair("SQD",k) for k in ("DLPH","DEST","SQD","SUB")},
        # Conditional rerouting is tested by changing surface explicitly.
        sub={k:pair("BSUB",k) for k in ("NAWEAP","DEST","SUB","ORCA")})


if __name__=="__main__":
    parser=ArgumentParser(description=__doc__)
    parser.add_argument("ini",type=Path)
    args=parser.parse_args()
    print(json.dumps(briefing(Model(args.ini.read_bytes())),indent=2,allow_nan=False))
