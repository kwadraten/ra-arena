"""Static mineral reduction model. No command generation. See CLEARANCE.md."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

from rules_model import parse

ROOT = Path(__file__).resolve().parents[5]


def yes(row, key):
    return row.get(key, "").strip().lower() in ("1","yes","true","on")


def reduction(density, amount):
    """Post-state, extracted bales. None denotes no resource overlay."""
    if amount < 0 or density is not None and not 0 <= density <= 255:
        raise ValueError("requires nonnegative amount and byte density")
    if density is None:
        return None, 0
    return (density-amount if amount <= density else None), min(amount,density)


def animation(wh, damage):
    """Ordinary positive land detonation only. No alternate splash/crit list."""
    candidates = [s.strip() for s in wh.get("animlist","").split(",") if s.strip()]
    if not candidates or damage < 0 or yes(wh,"emeffect") or yes(wh,"animlist.pickrandom"):
        return None
    return candidates[min(damage//25,len(candidates)-1)]


def reduction_band(weapon, wh, ore, art, *, height=0, allow_area=True):
    """Reduction requests per matching event on one cell. No accuracy assumptions."""
    damage = int(weapon.get("damage","0"))
    area = (max(0,damage)//10 if allow_area and yes(wh,"tiberium") and
            yes(ore,"tiberium") and yes(ore,"chainreaction") else 0)
    anim = animation(wh,damage)
    config = art.get(anim)
    # No declaration for the selected animation or uncertain selection.
    if config is None:
        return dict(animation=anim, area=area, minimum=area, maximum=None, full=False)
    full = yes(config,"tiberiumchainreaction")
    crater = height < 30 and yes(config,"crater")
    return dict(animation=anim,area=area,full=full,
                minimum=area+6*int(crater and not yes(config,"scorch")),
                maximum=area+6*int(crater))


def hits(density, band):
    """Lower and upper EVENT counts conditional on all effect gates being met."""
    if not 0 <= density <= 255:
        raise ValueError("invalid density")
    if band["full"]:
        return (1,1)
    def count(rate):
        return density//rate+1 if rate else None
    return count(band["maximum"]), count(band["minimum"])


def harvest(density, space):
    if min(density,space)<0:
        raise ValueError("invalid stock or space")
    # Ordinary harvester takes at most one per extraction. Even a zero-data
    # tile requires *some* free space to dispatch the final clearing request.
    return dict(creditable=min(density,space), clear=space>density,
                attempts=min(density+1,space))


def audit_native(path):
    rows=json.loads(path.read_text(encoding="utf8"))["reduce"]
    failures=[]
    for row in rows:
        q = row["input"]
        xy = q["cell"]
        density = next((e[4] for e in q.get("ore",[]) if e[:2]==xy),None)
        after, removed = reduction(density,q["amount"])
        cell = row["state"]["cells"].get(",".join(map(str,xy)))
        actual = cell[1] if cell and cell[0]>=0 else None
        if (after,removed)!=(actual,row["removed"]):
            failures.append(q["name"])
    return dict(rows=len(rows),failed=failures)


def catalog(rules,art):
    ore={name:rules[name] for name in rules["OverlayTypes"].values()
         if name in rules and yes(rules[name],"tiberium")}
    rows=[]
    for code in dict.fromkeys(rules["VehicleTypes"].values()):
        t=rules.get(code,{})
        for key in sorted(t):
            if (key not in ("primary","secondary","eliteprimary","elitesecondary")
                    and not key.removeprefix("elite").removeprefix("weapon").isdigit()):
                continue
            weapon=rules.get(t[key],{})
            wh=rules.get(weapon.get("warhead"),{})
            if not weapon or not wh:
                continue
            band=reduction_band(weapon,wh,{},art)
            rows.append(dict(code=code,slot=key,weapon=t[key],wh=weapon["warhead"],
                             events_at_11=hits(11,band),**band))
    return dict(overlays=len(ore),
                chain=Counter(r.get("chainreaction","missing") for r in ore.values()),
                eligible=[k for k,r in ore.items() if yes(r,"chainreaction")],
                vehicles=rows)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--ini",type=Path,default=ROOT/"ini/rulesmd.ini")
    p.add_argument("--art",type=Path,default=ROOT/"ini/artmd.ini")
    p.add_argument("--out",type=Path)
    args=p.parse_args()
    rules,art=args.ini.read_bytes(),args.art.read_bytes()
    report=catalog(parse(rules)[0],parse(art)[0])
    report["sha256"]=[hashlib.sha256(data).hexdigest() for data in (rules,art)]
    report["oracle"]=audit_native(ROOT/"third_party/vera20k/tools/spatial_oracle/harvest_field.json")
    if args.out:
        with args.out.open("x",encoding="utf8") as f:
            json.dump(report,f,indent=2)
    print(json.dumps({k:v for k,v in report.items() if k!="vehicles"}))
    print("Ground crater candidates only, before action/target/projectile gates:",
          [r["code"] for r in report["vehicles"] if r["slot"]=="primary" and r["minimum"]])
    if report["oracle"]["failed"]:
        raise SystemExit("native reduction disagreement")


if __name__=="__main__":
    main()
