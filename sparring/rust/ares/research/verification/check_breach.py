"""Post-match only, including independent defender diagnostics.

From sparring/rust/ares run python -B research/verification/check_breach.py
--run ../../../runs/breach-on [--control ../../../runs/breach-off].
Scripted transfers and defense deployment are interventions, not human
reaction-time estimates. Loss of ownership does not identify its cause.
"""
from argparse import ArgumentParser
from collections import Counter
import json
from pathlib import Path

from breach_fixture import BREACHES, DEFENSE, GROUP, SITES
from impact import read, STEP
from interventions import fingerprint, load

KEYS = tuple(site[:3] for site in SITES)


def timeline(attack, defense):
    """Common samples plus changes in vehicle line availability and asset ownership.

    Never infer a kill from a zero bucket, or infer a completed unit from queue loss.
    """
    samples = []
    proposals = {}
    first_offer = {}
    previous = None
    for n,(row,other) in enumerate(zip(attack,defense,strict=True)):
        frame = n * STEP
        for plan in row.get("plans", []):
            for site in plan["sites"]:
                if tuple(site[0]) in KEYS:
                    first_offer.setdefault(site[0][0], frame)
            if plan["first"] and tuple(plan["first"]) in KEYS:
                proposals.setdefault(plan["first"][0], [frame, plan["eta"], len(plan["actors"])])
        queue = next((q[1:4] for q in other.get("queues", []) if q[0]=="vehicle"), None)
        assets = {k[0]:other["sites"][k][3] for k in KEYS if k in other["sites"]}
        state = (tuple(assets), queue and queue[0], other["units"].get("SENGINEER",0))
        if previous != state and samples and samples[-1]["frame"] != frame-STEP:
            samples.append(prior)
        prior = dict(frame=frame, assets=assets, vehicle=queue, engineer=state[2],
                     delivered=other.get("delivered"), htnk=other["units"].get("HTNK",0),
                     tanks=row["units"].get("MTNK",0),
                     hp=sum(r[3] for r in row["runners"] if r[0]=="MTNK"))
        if previous != state or frame in (16,128,256,512) or n == len(attack)-1:
            samples.append(prior)
        previous = state
    opening = attack[1]
    roles = Counter(u[5] for u in opening.get("front_units", []) if u[1] == "MTNK")
    submitted = Counter(code for actor, _, _, code, *_ in opening.get("attacks", [])
                        if actor == "MTNK")
    return dict(opening_roles=dict(roles), opening_submitted=dict(submitted),
                first_offer=first_offer, first_plan=proposals, samples=samples)


def report(attack, defense, fixture):
    count, fort, engineer = BREACHES[fixture]
    start = [(r[1], r[2]) for r in attack[0]["runners"] if r[0] == "MTNK" and r[3] == 100]
    if len(attack) != len(defense) or len(attack) < 5 or sorted(start) != sorted(GROUP[:count]):
        raise ValueError("invalid opening squad or incomplete interval")
    if [defense[1]["sites"].get(k, [None]*4)[3] for k in KEYS] != [40, 50, 100]:
        raise ValueError("wrong initial defender assets")
    pill = next((n*STEP for n, row in enumerate(defense) if DEFENSE in row["sites"]), None)
    if pill != (64 if fort else None) or defense[1]["units"].get("SENGINEER", 0) != int(engineer):
        raise ValueError("wrong intervention")
    seen = attack[1].get("contacts")
    if seen is not None and not set(KEYS).issubset(seen):
        raise ValueError("initial targets unseen")
    orders = Counter()
    first = {}
    corroborated = []
    losses = {}
    repairs = {}
    attempts = []
    sales = set()
    for n, (row, enemy) in enumerate(zip(attack, defense, strict=True)):
        for op, code, x, y, actor, _ in row["intents"]:
            key = (code, x, y)
            if op == "attack" and key in (*KEYS, DEFENSE) and actor == "MTNK":
                if row.get("contacts") is not None and key not in row["contacts"]:
                    raise ValueError("attack target not observed")
                orders[code] += 1
                first.setdefault(code, n*STEP)
        if not n:
            continue
        for op, code, x, y, actor, _ in enemy["intents"]:
            if op == "engineer_repair" and actor == "SENGINEER":
                repairs[(code, x, y)] = n
                attempts.append([code, n*STEP])
            if op == "sell" and (code, x, y) in KEYS:
                sales.add(code)
        last = defense[n-1]
        for key in KEYS:
            if key not in enemy["sites"]:
                losses.setdefault(key[0], n*STEP)
                continue
            if (key in repairs and 0 < n-repairs[key] <= 32 and key in last["sites"]
                    and last["sites"][key][3] <= 80 and enemy["sites"][key][3] == 100
                    and enemy["units"].get("SENGINEER", 0) < last["units"].get("SENGINEER", 0)):
                corroborated.append([key[0], repairs.pop(key)*STEP, n*STEP])
    return dict(frame=(len(attack)-1)*STEP, opening_contacts=seen is not None, pill=pill,
                repair_requests=attempts, **timeline(attack, defense),
                repair_evidence=corroborated, first_attack=first, orders=dict(orders),
                first_absence=losses, sale_orders=sorted(sales),
                final_hp={k[0]: defense[-1]["sites"].get(k, [None]*4)[3] for k in KEYS},
                mtnk=attack[-1]["units"].get("MTNK",0),
                mtnk_hp=sum(r[3] for r in attack[-1]["runners"] if r[0]=="MTNK"))


def audited(path):
    inputs, histories = load(path)
    if inputs["fixture"] not in BREACHES or any(t[3] != "script" for t in inputs["tasks"]):
        raise ValueError("requires scripted breach intervention")
    reports = []
    for i, attack in enumerate(histories):
        child = path / f"{i:04d}"
        with (child / "ares.jsonl").open(encoding="utf8") as f:
            for row, line in zip(attack, f, strict=True):
                data = json.loads(line)
                sites = data["ledger"].get("sites")
                row["plans"] = data.get("breach", [])
                row["front_units"] = data.get("fronts", {}).get("units", [])
                if sites is not None:
                    row["contacts"] = {tuple(v[:3]) for v in sites}
        reports.append(report(attack, read(child / "script.jsonl"), inputs["fixture"]))
    return inputs, reports


def compare(run, control):
    a, x = run
    b, y = control
    if (a["ablate"] or b["ablate"] != ["breach"] or fingerprint(a) != fingerprint(b)
            or len(x) != len(y) or any(r["frame"] != s["frame"] for r,s in zip(x,y))):
        raise ValueError("requires matched breach-only ablation and observation horizon")
    return [dict(active=r, control=s) for r,s in zip(x,y)]


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, required=True)
    parser.add_argument("--control", type=Path)
    args = parser.parse_args()
    active = audited(args.run)
    print(json.dumps(compare(active, audited(args.control)) if args.control else active[1]))
