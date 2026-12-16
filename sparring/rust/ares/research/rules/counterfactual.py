"""Fresh-order envelopes, not estimates of an unseen enemy wallet."""
from dataclasses import dataclass,replace
from atlas import ROOT
from check_economy import load
from rules_model import parse
from production_clock import rate
from economy import curve,Queue,oil_income


@dataclass(frozen=True)
class Case:
    wallet:int=50000
    output:int=400
    drain:int=380
    factories:int=3
    oil:bool=True
    horizon:int=900
    policy:str="shared"
    phase:int=99


def without(rules,case,code):
    power=int(rules[code].get("power",0))
    if code=="GAPOWR" and case.output>=power:
        return replace(case,output=case.output-power)
    if code=="GAWEAP" and case.factories and case.drain>=-power:
        return replace(case,drain=case.drain+power,factories=case.factories-1)
    if code=="CAOILD" and case.oil:
        return replace(case,oil=False)
    raise ValueError("asset absent or unsupported")


def simulate(rules,c):
    if c.policy not in ("shared","building","separate") or not 0<=c.factories<=6 or not 0<c.horizon<=7200:
        raise ValueError("bad scenario")
    credits=oil_income(rules,c.horizon,False,first_due=c.phase) if c.oil else []
    count=min(c.factories,1) if c.policy=="shared" else c.factories
    clock=rate(rules,"MTNK",c.factories,c.output,c.drain,independent=c.policy=="separate") if count else 0
    price=int(rules["MTNK"]["cost"])
    orders=[Queue(price,clock,1+c.horizon//54)]*count
    result=curve(c.wallet,orders,credits,c.horizon)
    return dict(period=clock,finished=sum(map(len,result["finished"])),spent=result["spent"],
                cash=result["balance"],income=sum(n for _,n in credits),missed=result["stalls"])


def compare(rules,c):
    base=simulate(rules,c)
    for name in ("GAPOWR","GAWEAP","CAOILD"):
        if name=="GAWEAP" and not c.factories:
            continue
        alternate=simulate(rules,without(rules,c,name))
        yield name,base,alternate


if __name__=="__main__":
    r=parse(load(ROOT/"ini/rulesmd.ini"))[0]
    for c in (Case(),Case(policy="building"),Case(policy="separate"),Case(wallet=600),
              Case(wallet=0),Case(wallet=50000,output=200,drain=225,factories=2)):
        print(c)
        for name,base,alternate in compare(r,c):
            print(name,*[(base[k],alternate[k]) for k in ("period","finished","spent","cash")])
