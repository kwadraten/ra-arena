"""After paired --fixture kite-ifv or kite-ifv-shock runs using --record-economy.

Run once with --ablate kiting, leaving every other parameter unchanged.
python -B research/verification/check_kite.py --run ../../../runs/kite-on --control ../../../runs/kite-off
Cell centres and health buckets are public proxies. Missing objects are not kills.
"""
import argparse
import json
import math
from pathlib import Path
import sys

from field import KITES
from impact import STEP
from interventions import fingerprint, load
from league import ROOT, sha

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
from rules_model import parse

WINDOW = 192


def ranges(path, code):
    if path.stat().st_size > 8 * 1024 * 1024:
        raise ValueError("oversized rules")
    rules = parse(path.read_bytes())[0]
    weapon = rules["FV"].get("weapon1", rules["FV"]["primary"])
    return float(rules[weapon]["range"]), float(rules[rules[code]["primary"]]["range"])


def audited(path):
    inputs, logs = load(path)
    for i, rows in enumerate(logs):
        with (path / f"{i:04d}" / "ares.jsonl").open(encoding="utf8") as f:
            for row, line in zip(rows, f, strict=True):
                obs = json.loads(line)
                row["kites"] = obs.get("kites", [])
                row["combat"] = obs["combat"]
                if len(row["kites"]) != obs.get("kiteOrders", 0):
                    raise ValueError("missing kiting diagnostics")
    return inputs, logs


def observed(rows, fixture, reach):
    foe, gap = KITES[fixture]
    if len(rows) <= WINDOW // STEP:
        raise ValueError("need more than 192 frames")
    own_range, their_range = reach
    positions = []
    contacts = []
    lost = None
    missing = None
    for i, r in enumerate(rows):
        frame = i * STEP
        cars = [v for v in r["runners"] if v[0] == "FV"]
        if (r["units"].get("FV") != 1 or len(cars) != 1
                or cars[0][4] or cars[0][5] or type(cars[0][3]) is not int):
            lost = frame
            break
        car = cars[0]
        positions.append(car[1:4])
        opponents = [o for o in r["guards"] if o[0] == foe]
        if missing is not None:
            continue
        if len(opponents) != 1 or type(opponents[0][3]) is not int:
            missing = frame
            continue
        enemy = opponents[0][1:4]
        dist = math.dist(positions[-1][:2], enemy[:2])
        contacts.append((enemy, dist))
    if (not contacts or positions[0] != [84, 66, 100]
            or contacts[0][0] != [84, 66 + gap, 100]):
        raise ValueError("missing opening duel or unexpected deployment")
    orders = []
    for i, r in enumerate(rows):
        for k in r["kites"]:
            if k["unit"] != "FV" or k["target"] != foe or i >= len(contacts):
                continue
            j, rem = divmod(k["attack"], STEP)
            if (rem or not 0 <= j < i or k["from"] != positions[i][:2]
                    or k["at"] != contacts[i][0][:2] or k["range"] != round(256 * own_range)
                    or k["remaining"] < STEP or f"FV:kite:{foe}" not in r["combat"]
                    or f"FV:attack:{foe}" not in rows[j]["combat"]):
                raise ValueError("inconsistent attack or movement evidence")
            after = positions[i+1][:2] if i+1 < len(positions) else None
            orders.append(dict(frame=i*STEP, attack=k["attack"], remaining=k["remaining"],
                moved=None if after is None else after != k["from"],
                reached=None if after is None else after == k["to"],
                pulled=None if after is None else math.dist(after,k["at"]) > contacts[i][1]))
    limit = WINDOW // STEP + 1
    paired = contacts[:limit]
    moves = [i * STEP for i in range(1, min(len(positions), limit))
             if positions[i][:2] != positions[i-1][:2]]
    # Re-evaluate separation against the *previous* target position. This
    # isolates displacement by the IFV from enemy movement within the interval.
    pulls = [i*STEP for i in range(1, len(paired))
             if math.dist(positions[i][:2], paired[i-1][0][:2]) > paired[i-1][1]]
    pressure = [i*STEP for i in range(1, len(paired))
                if math.dist(positions[i-1][:2], paired[i][0][:2]) < paired[i-1][1]]
    return dict(kites=orders, moved=moves, withdrew=pulls, approached=pressure, observed=len(paired),
                opponent_hp_drop=next((i*STEP for i,(e,_) in enumerate(contacts) if e[2]<100),None),
                fv_at_window=positions[limit-1][2] if len(positions) >= limit else None,
                opponent_at_window=paired[-1][0][2] if len(paired) >= limit else None,
                self_last=positions[-1][2], self_lost=lost, opponent_lost=missing,
                favourable=sum(their_range < d <= own_range for _, d in paired),
                contested=sum(d <= their_range for _, d in paired),
                out_of_range=sum(d > own_range for _, d in paired),
                distances=[round(d, 3) for _, d in paired],
                # Two unknown sub-cell offsets allow a combined error sqrt(2).
                robust=sum(d-math.sqrt(2) > their_range and d+math.sqrt(2) <= own_range
                           for _, d in paired))


def compare(active, control, rules):
    a, left = active
    b, right = control
    if (a["fixture"] not in KITES or a["ablate"] or b["ablate"] != ["kiting"]
            or fingerprint(a) != fingerprint(b) or not left or len(left) != len(right)):
        raise ValueError("runs must differ only by --ablate kiting")
    if fingerprint(a)["sha256"].get(rules.name.lower()) != sha(rules):
        raise ValueError("mismatched reference rules")
    fixture = a["fixture"]
    reach = ranges(rules, KITES[fixture][0])
    result = []
    for on, off in zip(left, right):
        if len(on) != len(off) or any(r["kites"] for r in off):
            raise ValueError("mismatched horizon or contaminated control")
        x, y = (observed(rows, fixture, reach) for rows in (on, off))
        def delta(key):
            return x[key] - y[key] if None not in (x[key], y[key]) else None
        result.append(dict(active=x, disabled=y, fv_hp_delta=delta("fv_at_window"),
                           opponent_hp_delta=delta("opponent_at_window")))
    return dict(fixture=fixture, window=WINDOW, centre_ranges=reach, pairs=result)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--run", required=True, type=Path)
    p.add_argument("--control", required=True, type=Path)
    p.add_argument("--rules", type=Path, default=ROOT / "ini/rulesmd.ini")
    args = p.parse_args()
    for path in (args.run, args.control):
        if not path.resolve().is_relative_to((ROOT / "runs").resolve()):
            p.error("expected completed local run under runs")
    print(json.dumps(compare(audited(args.run), audited(args.control), args.rules)))


if __name__ == "__main__":
    main()
