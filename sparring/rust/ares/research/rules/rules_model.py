"""Offline rulesmd.ini index and nominal game exchange model. Python 3.10+."""
import argparse
import csv
import hashlib
import json
import math
import re
import sys
from collections import Counter
from pathlib import Path


REGISTERS = ("InfantryTypes", "VehicleTypes", "AircraftTypes", "BuildingTypes")
MAX_BYTES = 8 * 1024 * 1024
# The order is documented next to Verses in the original INI.
ARMORS = "none flak plate light medium heavy wood steel concrete special_1 special_2".split()
SLOT = re.compile(r"(?:elite)?(?:primary|secondary|weapon[0-9]+|occupyweapon)")
NONSTANDARD = ("parasite", "mindcontrol", "temporal", "electricassault",
               "airstrike", "ivanbomb", "spawner", "limbolaunch", "suicide",
               "makesdisguise", "islocomotor", "psychedelic", "drainweapon",
               "fireonce", "sabotagecursor", "areafire")


def parse(data):
    # Keep exact section spelling: [VIRUS] and [Virus] refer to different objects.
    sections, history, issues = {}, {}, []
    section = None
    for line_no, raw in enumerate(data.decode("utf-8-sig").splitlines(), 1):
        line = raw.partition(";")[0].strip()
        if not line or line.startswith("//"):
            continue
        if line.startswith("[") and "]" in line:
            section = line[1:line.index("]")].strip()
            sections.setdefault(section, {})
            history.setdefault(section, [])
        elif section is not None and "=" in line:
            key, value = map(str.strip, line.split("=", 1))
            if key.lower() in sections[section]:
                issues.append([line_no, "repeated_key", section, key])
            history[section].append([line_no, key, value])
            sections[section][key.lower()] = value
        else:
            issues.append([line_no, "unparsed"])
    return sections, history, issues


def number(value):
    try:
        n = float(value)
        return n if math.isfinite(n) else None
    except (ValueError, TypeError):
        return None


def positive(value):
    n = number(value)
    return n if n is not None and n > 0 else None


def ratio(a, b):
    return a / b if a is not None and b is not None and b > 0 else None


def enabled(attrs, key):
    return attrs.get(key, "").lower() in ("yes", "true", "1")


def country_gate(attrs, country):
    def names(key):
        return {x.strip().lower() for x in attrs.get(key, "").split(",") if x.strip()}

    name = country.lower()
    required = names("requiredhouses")
    if (required and name not in required) or name in names("forbiddenhouses"):
        return "excluded"
    if number(attrs.get("techlevel")) is None or not names("owner"):
        return "unknown"
    if name not in names("owner") or number(attrs["techlevel"]) < 0:
        return "excluded"
    return "candidate"


DAMAGE_GATES = {"radiation": "immunetoradiation", "psychicdamage": "immunetopsionicweapons",
                "poison": "immunetopoison"}


def immunities(attrs, building):
    result = []
    for key in (*DAMAGE_GATES.values(), "immunetopsionics", "immunetoveins"):
        default = building and key in ("immunetopsionics", "immunetopsionicweapons")
        token = attrs.get(key, "yes" if default else "no").lower()
        if token in ("true", "yes", "1"):
            result.append(key)
        elif token not in ("false", "no", "0"):
            raise ValueError((key, token))
    return result


def slot_profile(sections, code):
    action = sections.get(code, {})
    effect = sections.get(action.get("warhead"), {})
    profile = {"code": code, "effect": action.get("warhead"),
               "projectile": action.get("projectile")}
    profile["damage_channels"] = [key for key in DAMAGE_GATES if enabled(effect, key)]
    reasons = [key for key in NONSTANDARD if enabled(action, key) or enabled(effect, key)]
    if not action:
        reasons.append("no_action")
    damage = positive(action.get("damage"))
    cooldown = positive(action.get("rof"))
    burst = positive(action.get("burst", "1"))
    if not all((damage, cooldown, burst)):
        reasons.append("nonpositive_or_unknown")
    factors = []
    for token in effect.get("verses", "").split(","):
        token = token.strip()
        n = number(token.removesuffix("%"))
        if n is None or n < 0:
            reasons.append("nonstandard_verses")
            break
        factors.append(n / 100 if token.endswith("%") else n)
    if len(factors) != len(ARMORS):
        reasons.append("missing_armor_vector")
    profile["unmodeled"] = reasons
    if not reasons:
        profile["cooldown"] = cooldown
        profile["nominal_hp_per_cycle"] = {
            k: damage * burst * v for k, v in zip(ARMORS, factors)
        }
    return profile


def index_rules(data):
    if len(data) > MAX_BYTES:
        raise ValueError("INI exceeds 8 MiB")
    sections, history, issues = parse(data)
    missing = [k for k in ("General", "Countries", *REGISTERS) if k not in sections]
    if missing:
        raise ValueError(f"missing registers: {missing}")
    if len(sections["Countries"]) > 256 or sum(len(sections[g]) for g in REGISTERS) > 4096:
        raise ValueError("index exceeds 256 countries or 4096 registrations")
    countries = sections["Countries"]
    active = [c for c in countries.values() if enabled(sections.get(c, {}), "multiplay")]
    general = sections["General"]
    speed = positive(general.get("buildspeed"))
    entries, profiles = {}, {}
    counts = Counter()
    for group in REGISTERS:
        for key, code in sections[group].items():
            counts[group] += 1
            if code in entries:
                entries[code]["registrations"].append([group, key])
                continue
            attrs = sections.get(code, {})
            hp = positive(attrs.get("strength"))
            cost = number(attrs.get("cost"))
            if cost is not None and cost < 0:
                cost = None
            factor = positive(attrs.get("buildtimemultiplier", "1"))
            minutes = cost * speed * factor / 1000 if cost and speed and factor else None
            slots = {k: v for k, v in attrs.items() if SLOT.fullmatch(k)}
            for action in slots.values():
                if action not in profiles:
                    profiles[action] = slot_profile(sections, action)
            entries[code] = {
                "registrations": [[group, key]], "defined": code in sections,
                "hp": hp, "cost": cost, "armor": attrs.get("armor", "").lower(),
                "hp_per_credit": ratio(hp, cost), "nominal_queue_minutes": minutes,
                "countries": {c: country_gate(attrs, c) for c in active},
                "slots": slots, "immunities": immunities(attrs, group == "BuildingTypes")
                if code in sections else None,
            }
    summary = {
        "registration_counts": dict(counts), "unique_ids": len(entries),
        "duplicates": [k for k, v in entries.items() if len(v["registrations"]) > 1],
        "undefined": [k for k, v in entries.items() if not v["defined"]],
        "playable": active, "country_count": len(countries),
        "candidate_counts": {c: sum(e["countries"][c] == "candidate"
                                     for e in entries.values()) for c in active},
        "with_hp": sum(e["hp"] is not None for e in entries.values()),
        "with_cost": sum(e["cost"] is not None for e in entries.values()),
        "with_price_and_hp": sum(e["hp_per_credit"] is not None for e in entries.values()),
        "section_count": len(history), "assignments": sum(map(len, history.values())),
        "slot_codes": len(profiles),
        "numeric_profiles": sum(not p["unmodeled"] for p in profiles.values()),
        "parse_issues": issues,
    }
    return {"schema": 2, "sha256": hashlib.sha256(data).hexdigest(),
            "summary": summary, "country_ids": countries, "entities": entries,
            "profiles": profiles, "attributes": history}


def direction(index, a, b, slot):
    code = a["slots"].get(slot.lower())
    if code is None:
        return "no_slot", None, None
    p = index["profiles"][code]
    for channel in p["damage_channels"]:
        if DAMAGE_GATES[channel] in (b["immunities"] or ()):
            return "immune_" + channel, 0, None
    if p["unmodeled"]:
        return "+".join(p["unmodeled"]), None, None
    if b["hp"] is None or b["armor"] not in ARMORS:
        return "unknown_target", None, None
    hit = p["nominal_hp_per_cycle"][b["armor"]]
    if hit == 0:
        return "zero_factor", None, None
    cycles = max(1, math.ceil(round(b["hp"] / hit, 10)))
    return "nominal", hit, (cycles - 1) * p["cooldown"]


def exchange(index, left, right, left_slot="primary", right_slot="primary"):
    a, b = (index["entities"][i] for i in (left, right))
    sa, da, ta = direction(index, a, b, left_slot)
    sb, db, tb = direction(index, b, a, right_slot)
    row = {"a": left, "b": right, "a_slot": left_slot, "b_slot": right_slot,
           "a_status": sa, "b_status": sb, "a_cycle": da, "b_cycle": db,
           "a_finishes_at": ta, "b_finishes_at": tb}
    # Also expose one-direction conditional values for passive objects.
    for label, actor, target, amount in (("a", a, b, da), ("b", b, a, db)):
        loss = min(amount, target["hp"]) if amount is not None else None
        fraction = ratio(loss, target["hp"])
        cost = target["cost"]
        credits = None if fraction is None or cost is None else cost * fraction
        row[f"{label}_first_hp"] = loss
        row[f"{label}_first_credits"] = credits
        row[f"{label}_first_credits_per_cost"] = ratio(credits, actor["cost"])
    # Stop both streams at the same time. Missing effects never mean zero output.
    def lost(target, attacker, slot, damage, finish):
        if ta is None or tb is None:
            return None
        if finish == min(ta, tb):
            return target["hp"]
        period = index["profiles"][attacker["slots"][slot.lower()]]["cooldown"]
        return min(target["hp"], damage * (1 + math.floor(min(ta, tb) / period)))

    la = lost(a, b, right_slot, db, tb)
    lb = lost(b, a, left_slot, da, ta)
    for metric, field in (("hp", "hp"), ("credits", "cost"),
                          ("queue_minutes", "nominal_queue_minutes")):
        def value(entity, loss):
            amount = entity[field]
            return None if loss is None or amount is None else amount * (loss / entity["hp"])
        va, vb = value(a, la), value(b, lb)
        row[f"a_loss_{metric}"] = va
        row[f"b_loss_{metric}"] = vb
        row[f"b_over_a_{metric}"] = ratio(vb, va)
        row[f"net_for_a_{metric}"] = vb - va if va is not None and vb is not None else None
    for label, actor, finish in (("a", a, tb), ("b", b, ta)):
        row[f"{label}_replacement_credits"] = (
            None if ta is None or tb is None else actor["cost"] if finish == min(ta, tb) else 0
        )
    return row


def matrix(index, file, a_slot, b_slot):
    writer, totals = None, Counter()
    for a in index["entities"]:
        for b in index["entities"]:
            row = exchange(index, a, b, a_slot, b_slot)
            if writer is None:
                writer = csv.DictWriter(file, fieldnames=list(row))
                writer.writeheader()
            writer.writerow(row)
            totals["pairs"] += 1
            totals["a_first_hp"] += row["a_first_hp"] is not None
            totals["a_first_credits"] += row["a_first_credits"] is not None
            for metric in ("hp", "credits", "queue_minutes"):
                totals[metric] += row[f"b_over_a_{metric}"] is not None
    return dict(totals)


def main():
    if sys.argv[1:2]==["matrix"]:
        from matrix_p0 import generate
        cmd=argparse.ArgumentParser(description="P0 scenario matrix. Use a fresh local output directory.")
        cmd.add_argument("--ini",type=Path,required=True)
        cmd.add_argument("--out",type=Path,required=True)
        opts=cmd.parse_args(sys.argv[2:])
        try:
            with opts.ini.open("rb") as source:
                result=generate(source.read(MAX_BYTES+1),opts.out)
        except (OSError,ValueError) as error:
            cmd.error(str(error))
        print(json.dumps(result["candidate_units"],indent=2))
        return
    if sys.argv[1:2]==["legacy-primary"]:
        sys.argv.pop(1)
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("ini", type=Path)
    cli.add_argument("--index", type=Path, help="local JSON, contains game data")
    cli.add_argument("--matrix", type=Path, help="all ordered pairs, CSV")
    cli.add_argument("--pair", nargs=2, metavar=("A", "B"))
    cli.add_argument("--a-slot", default="primary")
    cli.add_argument("--b-slot", default="primary")
    args = cli.parse_args()
    try:
        with args.ini.open("rb") as source:
            index = index_rules(source.read(MAX_BYTES + 1))
    except (OSError, ValueError) as error:
        cli.error(str(error))
    output = {"sha256": index["sha256"], **index["summary"]}
    if args.pair:
        for key in args.pair:
            if key not in index["entities"]:
                cli.error(f"unknown game ID: {key}")
        output["pair"] = exchange(index, *args.pair, args.a_slot, args.b_slot)
    for path in (args.index, args.matrix):
        if path:
            if path.resolve() == args.ini.resolve():
                cli.error("output would overwrite input")
            path.parent.mkdir(parents=True, exist_ok=True)
    if args.index and args.matrix and args.index.resolve() == args.matrix.resolve():
        cli.error("outputs must be different")
    if args.index:
        with args.index.open("w", encoding="utf-8") as file:
            json.dump(index, file, allow_nan=False)
    if args.matrix:
        with args.matrix.open("w", newline="", encoding="utf-8") as file:
            output["matrix"] = matrix(index, file, args.a_slot, args.b_slot)
    print(json.dumps(output, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
