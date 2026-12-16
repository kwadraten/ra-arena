"""Public opening and counter-siege evidence. See PRISM.md. Never runs games."""
from __future__ import annotations

import argparse
from collections import Counter
from fractions import Fraction
import json
from pathlib import Path

from review import GROUPS, TICK, lines, parse

SNAP = 256
TANKS = GROUPS["basic_tanks"]
FACTORIES = GROUPS["factory"]
ARMOR = "none flak plate light medium heavy wood steel concrete special_1 special_2".split()


def read_sections(text):
    """Only literal keys needed by the stock comparison. No inheritance or mod support."""
    sections = {}
    section = None
    for line in text.splitlines():
        active = line.partition(";")[0].strip()
        if active.startswith("[") and active.endswith("]"):
            section = sections.setdefault(active[1:-1], {})
        elif section is not None and "=" in active:
            key, _, value = active.partition("=")
            section[key.strip()] = value.strip()
    return sections


def profile(ini, code, target):
    unit = ini[code]
    weapon = ini[unit["Weapon1" if int(unit.get("TurretCount", 0)) > 0 else "Primary"]]
    warhead = ini[weapon["Warhead"]]
    if any(weapon.get(k, "").lower() in ("yes", "true", "1") or
           warhead.get(k, "").lower() in ("yes", "true", "1")
           for k in ("IsLocomotor", "MindControl", "Parasite", "Temporal")):
        raise ValueError("non-damage effect")
    victim = ini[target]
    fraction = warhead["Verses"].split(",")[ARMOR.index(victim["Armor"].lower())].strip()
    factor = Fraction(fraction.rstrip("%")) / (100 if fraction.endswith("%") else 1)
    raw = int(weapon["Damage"]) * factor
    if raw < 1:
        raise ValueError("requires positive effective damage")
    hp = int(victim["Strength"])
    low, high = int(raw), -(-raw.numerator // raw.denominator)
    return dict(nominal=str(raw), hit_bounds=[(hp + v - 1) // v for v in (high, low)],
                primary_range=weapon["Range"], reload=int(weapon["ROF"]))


def stock(text):
    ini = read_sections(text)
    oil = ini["CAOILD"]
    price = int(ini["ENGINEER"]["Cost"])
    payout = int(oil["ProduceCashAmount"])
    if payout <= 0:
        raise ValueError("no positive tick")
    payments = (price + payout - 1) // payout
    pairs = [(k, "SREF") for k in ("HTNK", "MTNK", "LTNK", "ORCA", "BEAG")]
    pairs += [("SREF", k) for k in ("HTNK", "GAWEAP", "GATECH", "SREF")]
    return dict(direct_hits={f"{a}->{b}": profile(ini, a, b) for a, b in pairs},
                startup=int(oil["ProduceCashStartup"]),
                nominal_recovery=payments * int(oil["ProduceCashDelay"]),
                spy_blackout=int(ini["General"]["SpyPowerBlackout"]))


def count(items, codes):
    return sum(item[0] in codes for item in items)


def analyze(metrics, diagnostics):
    first = {}
    oil, power, focus = [], [], Counter()
    open_outage = None
    last_cash = last_shield = last_frame = previous_factory_hp = None
    last_oil, observed = None, {}
    snapshots = ledger_samples = peak_oil = peak_factories = own_factories = 0
    early_tanks, enemy_hp, milestones = {}, {}, {}
    pre_oil_claims = first_attack_count = low_cash = 0
    early_enemy_min = None
    for f, cash, stocks, orders, _, _, row in parse(metrics, diagnostics):
        last_frame = f
        own_factories = max(own_factories, stocks["factory"])
        peak_oil = max(peak_oil, stocks["oil"])
        if stocks["oil"] > 0:
            first.setdefault("oil", f)
        if f in (3200, 4800, 6400):
            milestones[f] = [cash, stocks["oil"], stocks["basic_tanks"]]
        if "oil" not in first:
            pre_oil_claims += row["skills"].count("engineer_claim")
        if f < 6500 and 0 <= cash < 100:
            low_cash += TICK
        if f <= 10240:
            first_attack_count += sum(z.endswith(":attack:GAWEAP") for z in row["combat"])
        if any(":superweapon:ForceShieldSpecial:" in s for s in row["requests"]):
            last_shield = f
        for order in orders:
            if order == "produce-ORCA" or order == "produce-BEAG":
                first.setdefault("plane_order", f)
        if 6300 <= f <= 8400:
            for s in row["combat"]:
                parts = s.split(":")
                if len(parts) == 3 and parts[0] in TANKS and parts[1] == "attack":
                    focus[parts[2]] += 1
        if f % SNAP == 0:
            snapshots += 1
            # A visible enemy count is an observation, not a census or a kill.
            seen = row["visible"]
            enemy = [v for v in seen if v[4] is True]
            n = count(enemy, FACTORIES)
            peak_factories = max(n, peak_factories)
            for threshold in range(1, 4):
                if n >= threshold:
                    first.setdefault(f"enemy_factory_{threshold}", f)
            for code in ("MTNK", "SREF", "GATECH", "ORCA", "SHAD"):
                if any(v[0] == code for v in enemy):
                    first.setdefault("enemy_" + code, f)
            values = [v[3] for v in enemy if v[0] in FACTORIES and v[3] is not None]
            if f <= 10240:
                hp = [v[3] for v in enemy if v[0] == "GAWEAP" and v[3] is not None]
                if hp:
                    early_enemy_min = min(min(hp), 100 if early_enemy_min is None else early_enemy_min)
            if 6144 <= f <= 10240:
                early_tanks[f] = stocks["basic_tanks"]
            if values:
                low = min(values)
                if previous_factory_hp is None or low < previous_factory_hp:
                    previous_factory_hp = low
                    enemy_hp[f] = low
            for v in seen:
                if v[0] == "CAOILD" and type(v[4]) is bool:
                    observed[tuple(v[1:3])] = (f, "enemy" if v[4] else "non_enemy")
        if "ledger" in row:
            ledger_samples += 1
            ledger = row["ledger"]
            if ledger["balance"] != cash:
                raise ValueError("inconsistent balance")
            assets = ledger["assets"]
            current = {tuple(v[1:3]) for v in assets if v[0] == "CAOILD"}
            if last_oil is not None:
                for cell in sorted(current - last_oil):
                    old_frame, prior = observed.get(cell, (None, None))
                    if old_frame is None or f - old_frame > SNAP:
                        prior = None
                    delta = cash - last_cash if min(cash, last_cash) >= 0 else None
                    oil.append(dict(frame=f, prior=prior, net_change=delta))
            last_oil = current
            last_cash = cash
            charging = sum(a[4] > 0 for a in assets)
            outage = ledger["output"] == 0 and ledger["drain"] > 0 and charging > 0
            if outage and open_outage is None:
                units = ledger["units"]
                open_outage = dict(start=f, sources=charging,
                                   dogs=units.get("DOG", 0) + units.get("ADOG", 0),
                                   shield=last_shield is not None and f-last_shield <= TICK,
                                   duration=None)
                power.append(open_outage)
            elif not outage and open_outage is not None:
                if ledger["output"] > 0:
                    open_outage["duration"] = f - open_outage["start"]
                open_outage = None
    if last_frame is None or ledger_samples not in (0, last_frame // TICK + 1):
        raise ValueError("missing samples or partial ledger")
    lead = {}
    for i in (2, 3):
        f = first.get(f"enemy_factory_{i}")
        s = first.get("enemy_SREF")
        lead[i] = s - f if f is not None and s is not None else None
    return dict(first=first, snapshot_count=snapshots, lead=lead, last=last_frame,
                own_factory_peak=own_factories, enemy_factory_peak=peak_factories,
                milestones=milestones, pre_oil_claims=pre_oil_claims,
                low_cash_before_6500=low_cash, early_gaweap_attacks=first_attack_count,
                early_gaweap_min_hp=early_enemy_min,
                own_oil_peak=peak_oil, first_record_low_factory_hp=enemy_hp,
                basic_tanks=early_tanks, early_targets=dict(focus),
                zero_output=power if ledger_samples else None,
                oil_observations=oil if ledger_samples else None)


def run(root):
    totals = Counter()
    paths = sorted(root.glob("[0-9][0-9][0-9][0-9]"))
    if not paths:
        raise ValueError("no numbered case")
    for path in paths:
        p = path / "summary.json"
        if p.stat().st_size > 1024 * 1024:
            raise ValueError("oversized result")
        info = json.loads(p.read_text(encoding="utf-8-sig"))
        outcome = info["outcome"]
        if outcome not in ("loss", "timeout", "win", "invalid"):
            raise ValueError("unknown outcome")
        totals[outcome] += 1
        if outcome == "invalid":
            continue
        report = analyze(lines(path/"ares.tsv"), lines(path/"ares.jsonl"))
        if not 0 <= info["frames"] - report["last"] <= TICK:
            raise ValueError("truncated ending")
        first = report["first"]
        totals["early_two"] += first.get("enemy_factory_2", 6401) <= 6400
        totals["three"] += report["enemy_factory_peak"] >= 3
        totals["prism"] += "enemy_SREF" in first
        if "enemy_SREF" in first:
            totals["prism_before_lab_or_lab_unseen"] += (
                "enemy_GATECH" not in first or first["enemy_SREF"] < first["enemy_GATECH"])
        print(json.dumps(dict(case=path.name, outcome=outcome, side=info["side"],
                              map=info["map"], seed=info["seed"], swap=info["swap"], **report)))
    print(json.dumps(dict(totals=totals)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rules", type=Path)
    parser.add_argument("runs", nargs="*", type=Path)
    args = parser.parse_args()
    if not args.runs and not args.rules:
        parser.error("supply --rules or a run directory")
    try:
        if args.rules:
            if args.rules.stat().st_size > 8 * 1024 * 1024:
                raise ValueError("oversized rules")
            print(json.dumps(stock(args.rules.read_text(encoding="latin-1"))))
        for root in args.runs:
            print(json.dumps({"run": root.name}))
            run(root)
    except (OSError, ValueError, TypeError, IndexError, KeyError, ZeroDivisionError) as e:
        parser.error(f"{type(e).__name__}: {e}")


if __name__ == "__main__":
    main()
