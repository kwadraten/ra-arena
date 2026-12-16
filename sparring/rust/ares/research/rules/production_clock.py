"""Stock factory clocks with mutable rates. See PRODUCTION.md."""
from collections import defaultdict
from dataclasses import dataclass
from fractions import Fraction
import json
from atlas import ROOT
from check_economy import load, reference_duration
from economy import chopped, f32, step_rate, duration
from rules_model import parse, enabled


def rate(rules, code, count, output, drain, country=1, independent=False):
    if not 1 <= count <= 256 or min(output,drain)<0:
        raise ValueError("no producer or invalid power")
    g,obj = rules["General"],rules[code]
    wall = f32(g["wallbuildspeedcoefficient"]) if enabled(obj,"wall") else 1
    return step_rate(duration(int(obj["cost"]),f32(g["buildspeed"]),f32(country),
                  f32(obj.get("buildtimemultiplier",1)),output,drain,
                  f32(g["lowpowerpenaltymodifier"]),f32(g["minlowpowerproductionspeed"]),
                  f32(g["maxlowpowerproductionspeed"]),1 if independent else count,
                  f32(g["multiplefactory"]),wall))


def slot(building):
    name = building.get("factory","").lower()
    if name=="unittype":
        return "ship" if enabled(building,"naval") else "vehicle"
    return {"infantrytype":"infantry","buildingtype":"building","aircrafttype":"aircraft"}.get(name)


def quote(cost, plant=1, country=1):
    return int(chopped(chopped(cost*Fraction(f32(plant)))*Fraction(f32(country))))


@dataclass
class Clock:
    debt: int
    period: int
    start: int
    stage: int = 0
    paused: bool = False
    latch: bool = True
    stall: bool = False

    def __post_init__(self):
        if self.debt<0 or not 1<=self.period<=255 or not 0<=self.stage<=54:
            raise ValueError("invalid production state")
        self.duration = self.period

    def refresh(self, period):
        if not 1<=period<=255:
            raise ValueError("invalid rate")
        self.period = period

    def suspend(self, frame, user=True):
        if self.paused:
            return False
        self.paused,self.latch = True,user
        self.period,self.start,self.duration = 0,frame,0
        return True

    def resume(self, frame, period, cash, held=False):
        if not self.paused or self.stage==54:
            return False
        self.refresh(period)
        self.paused,self.start,self.duration = False,frame,period
        if cash < self.debt//(54-self.stage):
            return False
        self.latch = True
        if held:
            self.suspend(frame)
        return True

    def tick(self, frame, cash):
        if self.paused or frame<self.start+self.duration or self.stage>=54:
            return None
        if frame!=self.start+self.duration:
            raise ValueError("skipped factory pass")
        self.start,self.duration = frame,self.period
        amount = self.debt//max(1,53-self.stage)
        self.stall = amount>cash
        if self.stall:
            return 0
        self.debt -= amount
        self.stage += 1
        if self.stage==54:
            self.suspend(frame)
        return amount

    def cancel_delta(self, current_cost):
        return current_cost-self.debt


def sweep(clocks, frame, cash):
    """One frame, clocks in factory creation order. No implied head promotion."""
    for c in clocks:
        cash -= c.tick(frame,cash) or 0
    return cash


def check(root):
    def corpus(name):
        return json.loads(load(root/(name+".json")))
    matches = defaultdict(int)
    misses = []
    def compare(key,id,actual,expected):
        if actual==expected:
            matches[key]+=1
        else:
            misses.append((key,id,actual,expected))

    raw = corpus("spatial_oracle/factory_cadence")
    for i,row in enumerate(raw["holds"]):
        r = step_rate(reference_duration(row))
        c = Clock(row["cost"],r,raw["start_frame"])
        wallet = row["credits"]
        orders = defaultdict(list)
        for k,op in row["orders"]:
            orders[k].append(op)
        deposits = dict(row["deposits"])
        seen, attempted = [],[]
        for frame in range(c.start+1,row["last_frame"]+1):
            wallet += deposits.get(frame,0)
            for op in orders[frame]:
                result = c.suspend(frame) if op=="suspend" else c.resume(frame,r,wallet)
                seen.append([frame,op,result,c.period,c.start,c.duration,c.stage,c.paused])
            payment = c.tick(frame,wallet)
            if payment is not None:
                wallet -= payment
                attempted.append([frame,c.stage,c.stall,wallet])
        compare("order_sequence",i,seen,row["order_results"])
        compare("attempt_count",i,len(attempted),len(row["attempts"]))
        for n,(a,b) in enumerate(zip(attempted,row["attempts"])):
            compare("payments",(i,n),a,b)
        compare("final",i,(c.stage,c.debt,wallet),tuple(row["final"][k] for k in ("stage","balance","credits")))
    for i,row in enumerate(corpus("spatial_oracle/house_power_consumers")["rewrite_controls"]):
        r = step_rate(reference_duration(row["input"]))
        compare("power",i,[r,r,r,1,77],row["rates"])
        compare("armed_timer_unchanged",i,row["timer_bytes_before"],row["timer_bytes_after"])
    for row in corpus("sidebar_oracle/factory_sale_queue")["controls"]:
        old = row["initial"]
        origin = old["credits"]
        name = row["name"]
        keep = row["surviving_barracks"]
        for phase,retain in (("after_selling",True),("after_limbo",keep)):
            current = row[phase]
            expected = [current[k] for k in ("factory_present","credits","queue")]
            compare("sale",(name,phase),[retain,origin if retain else origin+100-old["balance"],
                    old["queue"] if retain else []],expected)
    for row in corpus("sidebar_oracle/factory_system_hold")["resume"]:
        for p in row["phases"]:
            if p["name"]!="resume_kernel":
                continue
            b,a = (p[s]["factory"] for s in ("before","after"))
            c = Clock(b["balance"],1,b["timer_start"],b["stage"],b["suspended"],b["latch"])
            c.resume(p["after"]["frame"],1,b["credits"],row["inputs"]["held_start"])
            compare("resume",row["name"],[c.paused,c.latch,c.period,c.start,c.duration],
                    [a[k] for k in ("suspended","latch","rate","timer_start","timer_duration")])
    return dict(matched=dict(matches),mismatches=misses)


if __name__=="__main__":
    r = parse(load(ROOT/"ini/rulesmd.ini"))[0]
    for code in "E1 E2 MTNK HTNK APOC NAPOWR GACNST GAREFN GAPILL".split():
        print(code,[rate(r,code,n,100,100) for n in range(1,5)],
              [rate(r,code,1,s,100) for s in (99,70,0)])
    result = check(ROOT/"third_party/vera20k/tools")
    print(json.dumps(result))
    raise SystemExit(bool(result["mismatches"]))
