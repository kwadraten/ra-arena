"""Offline YR contact predicates and control timing. Only local game data."""
import argparse
from bisect import bisect_left
from collections import Counter
from dataclasses import asdict, dataclass
import json
from pathlib import Path
from rules_model import MAX_BYTES, index_rules, parse


@dataclass(frozen=True)
class Traits:
    kind: str
    crusher: bool
    omni: bool
    resistant: bool
    crushable: bool
    deployed_crushable: bool
    immune: bool
    capacity: int | None
    infinite: bool


def boolean(section, key, default=False):
    if key not in section:
        return default
    token = section[key].casefold()
    if token in ("yes", "true", "1"):
        return True
    if token in ("no", "false", "0"):
        return False
    raise ValueError((key, token))


def traits(sections, code, group):
    s = sections[code]
    slot = sections.get(s.get("primary", s.get("weapon1")), {})
    effect = sections.get(slot.get("warhead"), {})
    cap = int(slot["damage"]) if boolean(effect, "mindcontrol") else None
    return Traits(group, boolean(s,"crusher"), boolean(s,"omnicrusher"),
                  boolean(s,"omnicrushresistant"), boolean(s,"crushable",group=="InfantryTypes"),
                  boolean(s,"deployedcrushable",True),
                  boolean(s,"immunetopsionics",group=="BuildingTypes"),
                  cap, cap is not None and boolean(slot,"infinitemindcontrol"))


def contact(a, b, *, deployed=False, allied=False, iron=False):
    """Already in contact. No claims about reachability, command or outcome."""
    ordinary = b.crushable and not (
        deployed and b.kind == "InfantryTypes" and not b.deployed_crushable)
    extra = a.omni and b.kind != "BuildingTypes" and not b.resistant
    return (a.crusher or a.omni) and (ordinary or extra) and not (allied or iron)


def control(a, b, *, count=0, same_owner=False, installed=False, controlled=False,
            transfer=False, protected=False, mission="idle"):
    """Stock YR manager gate only. Separate from range and target selection."""
    if count < 0:
        raise ValueError("negative links")
    if a.capacity is None:
        return "unknown_or_no_manager"
    if same_owner or b.immune or (installed and b.kind=="VehicleTypes") or controlled or transfer:
        return "blocked"
    if protected or mission in ("selling","construction"):
        return "blocked"
    if a.infinite or count < a.capacity:
        return "admit"
    return "replace" if a.capacity == 1 else "full"


def overload(table, spec):
    """Predict (manager update number, nominal HP amount) with end-of-countdown checks."""
    if not spec.get("infinite", True):
        return []
    t = spec.get("tables", table)
    bounds, losses, waits = (t[k] for k in ("count","damage","frames"))
    if not bounds or len(bounds)!=len(losses) or len(bounds)!=len(waits) or sorted(bounds)!=bounds:
        raise ValueError("invalid overload table")
    n, left = spec["captives"], 30
    events = []
    for tick in range(1,spec["calls"]+1):
        n = spec.get("captives_at",{}).get(str(tick), n)
        if left > 0:
            left -= 1
            continue
        tier = min(bisect_left(bounds,n),len(bounds)-1)
        left = waits[tier]
        if losses[tier] > 0:
            events.append((tick,losses[tier]))
            if spec.get("kill"):
                break
    return events


def audit(data, cases, include_records=False):
    index = index_rules(data)
    sections, _, _ = parse(data)
    objects = {k:traits(sections,k,v["registrations"][0][0])
               for k,v in index["entities"].items() if v["defined"]}
    t = {key:list(map(int,sections["CombatDamage"]["overload"+key].split(",")))
         for key in ("count","frames","damage")}
    failures = []
    if not cases:
        raise ValueError("empty oracle")
    for case in cases:
        spec = case["input"]
        actual = [(f["frame"],e["damage"]) for f in case["frames"] for e in f["events"] if "damage" in e]
        predicted = overload(t,spec)
        if predicted != actual:
            failures.append((spec["name"],predicted,actual))
    # Reference contrasts: a legal contact predicate is not a predicted kill.
    contrasts = {}
    for left, right in [("HTNK","GGI"),("HTNK","E1"),("BFRT","GGI"),("BFRT","BFRT")]:
        contrasts[left+"/"+right] = [contact(objects[left],objects[right],deployed=d) for d in (False,True)]
    report = {"sha256":index["sha256"],"defined":len(objects),
            "static_true":Counter(k for o in objects.values() for k,v in vars(o).items() if v is True),
            "control_slots":{k:[v.capacity,v.infinite] for k,v in objects.items() if v.capacity is not None},
            "contact_standing_deployed":contrasts,"overload":t,"traces":len(cases),"mismatches":failures}
    if include_records:
        report["entities"] = {k: asdict(objects[k]) if k in objects else None for k in index["entities"]}
    return report


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("rules",type=Path)
    p.add_argument("oracle",type=Path)
    p.add_argument("--records",action="store_true",help="include all trait records; keep in runtime only")
    args=p.parse_args()
    with args.rules.open("rb") as f:
        result=audit(f.read(MAX_BYTES+1),json.loads(args.oracle.read_text(encoding="utf8")),args.records)
    print(json.dumps(result))
    raise SystemExit(bool(result["mismatches"]))
