"""Conditional local timing and action value for Ares, see INTERCEPT.md."""
from dataclasses import dataclass
import json
from math import isqrt

from atlas import ROOT
from check_economy import load
from mobility import speed
from timing import turn


def approach(row, distance):
    regular = (not row["controlled_by_human"] and not row["nav_com"]
               and (row["crusher"] or row["ability"]) and distance<row["crush"]
               and row["flags"]&1)
    omni = row["omni"] and not (row["passive"] and row["is_human"]) and row["flags"]&2
    return bool(row["has_target"] and not row["no_move"] and row["crushable"] and (regular or omni))


def retaliate(row,distance):
    return ((row["crusher"] or row["ability"]) and row["crushable"]
            and distance<=row["crush"] and row["difficulty"]!=2
            and row["iq"]>=row["iq_auto_crush"] and not row["disguised"])


def finish_contact(eligible,dx,dy,*,same_cell,same_layer,falling=False):
    return eligible and same_cell and same_layer and not falling and dx*dx+dy*dy < 128**2


def catch_time(gap, own, escape, *, delay=1, fraction=1, turn_frames=0):
    """Collinear distance to target centre, fixed speed. Unknown/block => None."""
    if min(gap,own,escape,delay,turn_frames)<0 or not 0<=fraction<=1:
        raise ValueError("invalid motion")
    relative = int(fraction*own)-escape
    if relative<=0:
        return None
    pre = delay+turn_frames
    return pre+(gap+escape*pre+relative-1)//relative


def intercept_window(points, ready_at, *, reserve=0):
    """Candidate (point, target arrival, route arrival); no extrapolation after last sight."""
    if min(ready_at,reserve)<0:
        raise ValueError("invalid time")
    for cell,target,route in points:
        if route is not None and max(ready_at,route)+reserve <= target:
            return cell,target
    return None


@dataclass(frozen=True)
class Shooter:
    ready: int
    period: int
    damage: int


def completion(group,hp,*,absent=None,back=0,horizon=2048):
    if not 0<=horizon<=8192 or hp<=0 or back<0 or len(group)>128:
        raise ValueError("invalid objective")
    hits = [0]*(horizon+1)
    for i,s in enumerate(group):
        if s.period<1 or min(s.ready,s.damage)<0:
            raise ValueError("bad clock")
        first = max(s.ready,back) if i==absent else s.ready
        for t in range(first,horizon+1,s.period):
            hits[t] += s.damage
    for t,amount in enumerate(hits):
        hp -= amount
        if hp<=0:
            return t
    return None


def diversion(group,hp,index,back,*,deadline,prize,loss,delay_price,base_risk,success):
    """Each cost is an increment relative to staying, measured in credits."""
    if (not 0<=index<len(group) or not 0<=success<=1 or
            min(deadline,prize,loss,delay_price,base_risk)<0):
        raise ValueError("invalid diversion")
    normal = completion(group,hp)
    changed = completion(group,hp,absent=index,back=back)
    if normal is None or changed is None or changed>deadline or not prize:
        return None
    cost = loss+(changed-normal)*delay_price+base_risk
    return dict(delay=changed-normal,break_even=cost/prize,net=success*prize-cost)


def audit(tools):
    q = json.loads(load(tools/"unit_crush_oracle.json"))
    stats = {}
    for key,fn,other in (("approach",approach,"target"),("should_crush_it",retaliate,"source")):
        misses, uncertain = [],[]
        for row in q[key]:
            i,o = row["input"],row["output"]
            d = isqrt(sum((a-b)**2 for a,b in zip(i["unit"],i[other])))
            actual = fn(i,d)
            expected = o["destination"]=="target" if key=="approach" else o["admits"]
            if actual!=expected:
                misses.append(i["name"])
            if abs(d-i["crush"])<=1:
                uncertain.append(i["name"])
        stats[key] = dict(total=len(q[key]),mismatches=misses,uncertain=len(uncertain),
                          outside_band=sorted(set(misses)-set(uncertain)))
    return stats


if __name__=="__main__":
    print(audit(ROOT/"third_party/vera20k/tools"))
    for angle in (0,16384,32768):
        rotation = turn(0,angle,5)
        print(angle,[catch_time(2*256,speed("7"),v,turn_frames=rotation) for v in (0,speed("4"))])
    for hp in (200,201,250):
        print(hp,diversion([Shooter(0,60,50)]*5,hp,0,75,deadline=120,prize=200,
                           loss=45,delay_price=2,base_risk=15,success=.7))
