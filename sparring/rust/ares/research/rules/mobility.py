"""Offline game rule features and bounded timeline tests. No policy inputs."""
import argparse
import json
import re
import struct
from collections import Counter
from pathlib import Path

from check_economy import load
from economy import i32
from rules_model import enabled, index_rules, parse


def raw_integer(value):
    text = value.strip()
    hexadecimal = text.startswith("$")
    match = re.match(r"[0-9a-fA-F]+", text[1:]) if hexadecimal else re.match(r"[+-]?\d+", text)
    return i32(int(match[0], 16 if hexadecimal else 10)) if match else 0


def speed(raw, previous=0):
    n = -1 if raw is None else raw_integer(raw)
    return previous if n == -1 else min(255, max(0, min(n, 100)) * 256 // 100)


def eta(leptons, base, fraction=1.0):
    if min(leptons, base) < 0:
        raise ValueError("negative distance or speed")
    step = int(base * min(1., max(0., fraction)))
    if not leptons:
        return 0
    return (leptons + step - 1) // step if step else None


def movement_gate(nav, hover, moving, mobile, while_moving, particles, temporal):
    """Only U7..U10 for stock UnitClass. 'pass' does not establish action legality."""
    if nav and not mobile:
        return "U7"
    if (moving if hover else nav) and not while_moving:
        return "U8"
    if nav and particles:
        return "U9"
    if nav and temporal:
        return "U10"
    return "pass"


def mcv_status(death_frame, emp):
    return death_frame == -1 and emp <= 0


def deployment(group, attrs):
    if attrs.get("deploysinto"):
        return "convert"
    if attrs.get("undeploysinto"):
        return "pack"
    if group == "InfantryTypes" and enabled(attrs, "deployer"):
        return "infantry"
    if group == "VehicleTypes":
        if enabled(attrs, "issimpledeployer"):
            return "simple"
        if enabled(attrs, "deployfire") and int(attrs.get("passengers", 0)) < 1:
            return "trigger"
    return "not_described"


def opportunities(horizon, period, ready, intervals):
    """Count starts in sorted disjoint half-open windows with persistent cooldown."""
    if period < 1 or ready < 0 or horizon < 0:
        raise ValueError("invalid timing")
    last, events = 0, 0
    for begin, end in intervals:
        if not last <= begin <= end <= horizon:
            raise ValueError("overlapping or out-of-range window")
        first = max(ready, begin)
        if first < end:
            count = 1 + (end - 1 - first) // period
            events += count
            ready = first + count * period
        last = end
    return events


def features(data):
    sections = parse(data)[0]
    index = index_rules(data)
    result, kinds, slot_counts = {}, Counter(), Counter()
    for code, row in index["entities"].items():
        if not row["defined"]:
            result[code] = None
            continue
        group = row["registrations"][0][0]
        obj = sections[code]
        deploy = deployment(group, obj)
        kinds[deploy] += 1
        slots = {}
        if group == "VehicleTypes":
            for name, ref in row["slots"].items():
                w = sections.get(ref)
                if not w:
                    slots[name] = "unspecified"
                else:
                    slots[name] = movement_gate(
                        True, enabled(obj, "balloonhover"), True,
                        enabled({"mobilefire": "yes", **obj}, "mobilefire"),
                        enabled({"firewhilemoving": "yes", **w}, "firewhilemoving"),
                        enabled(w, "usesparkparticles") or enabled(w, "usefireparticles"),
                        enabled(sections.get(w.get("warhead"), {}), "temporal"),
                    )
                slot_counts[slots[name]] += 1
        result[code] = {
            "speed": obj.get("speed"), "base_leptons": speed(obj.get("speed")),
            "speed_type": obj.get("speedtype"), "movement_zone": obj.get("movementzone"),
            "deploy": deploy, "convert_to": obj.get("deploysinto"),
            "pack_to": obj.get("undeploysinto"), "land_first": enabled(obj, "deploytoland"),
            "deploy_fire": enabled(obj, "deployfire"), "deploy_time_raw": obj.get("deploytime"),
            "opportunity_fire": enabled(obj, "opportunityfire"),
            "passive": enabled({"canpassiveaquire": "yes", **obj}, "canpassiveaquire"),
            "moving_slot_gates": slots,
        }
    valid = [v for v in result.values() if v]
    return {"sha256": index["sha256"], "summary": {
        "defined": len(valid), "positive_base_speed": sum(v["base_leptons"] > 0 for v in valid),
        "deployment": dict(kinds), "moving_slot_gates": dict(slot_counts),
        "opportunity_fire": sum(v["opportunity_fire"] for v in valid),
    }, "features": result}


def examples(data, profiles):
    """Named assumptions for the stock demonstration only, separate from extraction."""
    index = index_rules(data)

    def value(code, slot, horizon, windows):
        p = index["profiles"][index["entities"][code]["slots"][slot]]
        n = opportunities(horizon, int(p["cooldown"]), 0, windows)
        return {"cycles": n, "uncapped_hp": n * p["nominal_hp_per_cycle"]["none"]}

    return {
        "ideal_10_cells": {k: eta(2560, profiles[k]["base_leptons"])
                           for k in ("MTNK", "HTNK", "DRON")},
        "E1_normal": value("E1", "primary", 90, [(0, 90)]),
        "E1_deploy_delay_15": value("E1", "secondary", 90, [(15, 90)]),
        "E1_deploy_delay_75": value("E1", "secondary", 90, [(75, 90)]),
        "MTNK_continuous": value("MTNK", "primary", 150, [(0, 150)]),
        "MTNK_pause": value("MTNK", "primary", 150, [(0, 40), (100, 150)]),
        "MTNK_short_pause": value("MTNK", "primary", 150, [(0, 40), (55, 150)]),
    }


def audit_movement(root):
    out = {}

    def test(group, key, actual, reference):
        stats = out.setdefault(group, {"matched": 0, "mismatches": []})
        if actual == reference:
            stats["matched"] += 1
        else:
            stats["mismatches"].append({"id": key, "actual": actual, "expected": reference})

    def fixture(name):
        return json.loads(load(root / (name + ".json")))

    v = 0
    for i, r in enumerate(fixture("spatial_oracle/base_defense_response")["speed_history"]):
        v = speed(r["raw"], v)
        test("speed", i, v, r["output"]["types"]["MTNK"]["speed"])
    for i, r in enumerate(fixture("spatial_oracle/foot_speed_owner")):
        source, expected = r["input"], r["output"]
        if "requested" in source:
            actual = min(1., max(0., source["requested"]))
            test("fraction", i, actual, expected["applied"])
        else:
            n = struct.unpack(">d", bytes.fromhex(source["requested_bits"]))[0]
            actual = struct.pack(">d", min(1., max(0., n))).hex()
            test("fraction", i, actual, expected["applied_bits"].lower())
    for i, r in enumerate(fixture("mcv_deploy_oracle")["deploy_admission"]):
        test("mcv_status", i, mcv_status(r["death_frame"], r["emp_counter"]),
             r["result"]["allowed"])
    for i, r in enumerate(fixture("spatial_oracle/unit_simple_deploy")["readers"]["deploy_dir"]):
        raw = r["raw"]
        value = r["initial_raw"] if raw is None else i32(raw_integer(raw) * 32)
        test("simple_deploy_dir", i, value, r["native_raw"])
    fire = fixture("spatial_oracle/fire_error")
    default = fire["defaults"]
    for r in fire["rows"]:
        item = r["input"]
        if not item["name"].startswith(("U7.", "U8.", "U9.", "U10.")):
            continue
        f = default["firer"] | item.get("firer", {})
        t = default["firer_type"] | item.get("firer_type", {})
        w = default["weapons"][0] | item.get("weapons", [{}])[0]
        ver = default["verdicts"] | item.get("verdicts", {})
        gate = movement_gate(f["navcom"], t["balloon_hover"], ver["locomotor_moving"],
                             t["mobile_fire"], w["fire_while_moving"],
                             w["use_spark_particles"] or w["use_fire_particles"],
                             f["temporal"] is not None)
        test("movement_gate", item["name"], 0 if gate == "pass" else 7, r["code"])
    return out


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("ini", type=Path)
    cli.add_argument("oracle_dir", type=Path)
    args = cli.parse_args()
    try:
        data = load(args.ini)
        profile = features(data)
        profile["model_only"] = examples(data, profile["features"])
        rows = audit_movement(args.oracle_dir)
    except (OSError, ValueError, KeyError, TypeError, struct.error) as err:
        cli.error(str(err))
    print(json.dumps({"oracle": rows, **profile}, indent=2, allow_nan=False))
    raise SystemExit(int(any(not s["matched"] or s["mismatches"] for s in rows.values())))
