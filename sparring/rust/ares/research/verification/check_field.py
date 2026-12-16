"""Observe the single IFV repair chain after both judge runs have completed.

python -B research/verification/check_field.py --run ../../../runs/field-on --control ../../../runs/field-off
"""
import argparse
import json
from pathlib import Path

from field import OILS
from impact import STEP
from interventions import fingerprint, load
from league import ROOT


def vehicle(row, code):
    matches = [r for r in row["runners"] if r[0] == code]
    if (row["units"].get(code) != 1 or len(matches) != 1
            or type(matches[0][3]) is not int or not 0 <= matches[0][3] <= 100):
        return None
    return matches[0]


def evaluate(logs):
    first = logs[0]
    originals = [vehicle(first, code) for code in ("FV", "MTNK", "ENGINEER")]
    if (None in originals or not 0 < originals[1][3] <= 60
            or originals[0][4] == "repair" or originals[0][5]):
        raise ValueError("missing unoccupied IFV, engineer or damaged vehicle")
    if not any(all(("CAOILD", x, y) in r["sites"] for x, y in OILS) for r in logs[:9]):
        raise ValueError("four oil transfers not confirmed in the opening")
    sent = {"board": [], "repair_vehicle": [], "unload": []}
    seated = improved = full = returned = stop = None
    hp_before = None
    last_hp = originals[1][3]
    for i, r in enumerate(logs):
        now = STEP * i
        car, tank = (vehicle(r, code) for code in ("FV", "MTNK"))
        if not car or not tank:
            stop = now
            break
        last_hp = tank[3]
        if (seated is None and sent["board"] and now - sent["board"][-1] <= 224
                and car[4] == "repair" and not r["units"].get("ENGINEER")):
            seated = now
        if hp_before is not None and car[4] == "repair" and last_hp > hp_before:
            if improved is None:
                improved = now
            if full is None and last_hp == 100:
                full = now
        person = vehicle(r, "ENGINEER")
        if (returned is None and seated is not None and sent["unload"]
                and now - sent["unload"][-1] <= 96 and car[4] != "repair" and not car[5]
                and person and not logs[i-1]["units"].get("ENGINEER")
                and (person[1]-car[1])**2 + (person[2]-car[2])**2 <= 16):
            returned = now
        for op, code, x, y, actor, hp in r["intents"]:
            if op not in sent:
                continue
            expected = tank if op == "repair_vehicle" else car
            if ([code, x, y, hp] != expected[:4]
                    or actor != ("ENGINEER" if op == "board" else "FV")):
                continue
            sent[op].append(now)
            if (op == "repair_vehicle" and seated is not None and car[4] == "repair"
                    and hp_before is None and hp < 100):
                hp_before = hp
    complete = (returned is not None and full is not None and improved is not None
                and any(full <= f < returned for f in sent["unload"]))
    return dict(start=originals, sent=sent, seated=seated, improved=improved, full=full,
                returned=returned, complete=complete, ambiguous_or_lost=stop,
                end_hp=last_hp if stop is None else None, through=(len(logs)-1)*STEP)


def compare(live, off):
    a, left = live
    b, right = off
    if (a["fixture"] != "field-ifv" or a["ablate"] or b["ablate"] != ["field-repair"]
            or fingerprint(a) != fingerprint(b) or not left or len(left) != len(right)):
        raise ValueError("expected identical interventions except --ablate field-repair")
    result = []
    for active, control in zip(left, right):
        x, y = evaluate(active), evaluate(control)
        if (x["start"] != y["start"] or x["through"] != y["through"]
                or any(y["sent"].values())):
            raise ValueError("mismatched setup, horizon or contaminated control")
        delta = None if None in (x["end_hp"], y["end_hp"]) else x["end_hp"] - y["end_hp"]
        result.append(dict(active=x, disabled=y, end_hp_delta=delta))
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--run", required=True, type=Path)
    p.add_argument("--control", required=True, type=Path)
    args = p.parse_args()
    for path in (args.run, args.control):
        if not path.resolve().is_relative_to((ROOT / "runs").resolve()):
            p.error("expected completed local run under runs")
    print(json.dumps(compare(load(args.run), load(args.control))))


if __name__ == "__main__":
    main()
