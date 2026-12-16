"""Validate isolated rescue pairs and follow public, same-seat crate evidence.

No stock score is produced. Missing setups, non-identical controls and gaps
are errors. A queue entry, an observed unit and a reward are distinct events.
"""
import argparse
import json
from pathlib import Path, PureWindowsPath

from fixtures import NAMES, REPAIRS, VEHICLES
from impact import STEP, VALID, read
from league import ROOT, sha, verdict, write

LINES = {
    "AMCV": ("GACNST", "GAPILE", "GAWEAP", ("MTNK", "FV", "SREF", "MGTK", "BFRT", "TNKD")),
    "SMCV": ("NACNST", "NAHAND", "NAWEAP", ("HTNK", "DRON", "HTK", "V3", "APOC", "TTNK")),
    "PCV": ("YACNST", "YABRCK", "YAWEAP", ("LTNK", "YTNK", "TELE", "MIND", "DISK")),
}
ENGINEERS = ("ENGINEER", "SENGINEER", "YENGINEER")


def metadata(path):
    if path.stat().st_size > 32 * 1024 * 1024:
        raise ValueError("oversize metadata")
    return json.loads(path.read_text(encoding="utf-8-sig"))


def fingerprint(inputs):
    data = dict(inputs)
    data.pop("ablate")
    hashes = [(PureWindowsPath(k).name.lower(), v) for k, v in data.pop("sha256").items()]
    if len(dict(hashes)) != len(hashes):
        raise ValueError("ambiguous binary or asset name")
    data["sha256"] = dict(hashes)
    return data


def load(path):
    inputs = metadata(path / "inputs.json")
    summary = metadata(path / "summary.json")
    name = inputs["fixture"]
    rows = summary["rows"]
    if (name not in NAMES or summary["summary"] != {"intervention": name, "valid": len(rows)}
            or not inputs["judge_revision"] or not inputs["record_economy"]
            or inputs["interval"] != STEP or len(inputs["tasks"]) != len(rows) or not rows):
        raise ValueError("requires complete fixture run at 16 frames with --record-economy")
    hashes = fingerprint(inputs)["sha256"]
    for item in ("fixture.map", "ares-bot.exe"):
        expected = hashes.get(item)
        if item == "ares-bot.exe" and expected is None:
            # Older runs recorded the source bot filename rather than its
            # stable copy. Only accept one unambiguous executable hash.
            names = [name for name in hashes if name.endswith(".exe")
                     and name not in ("raarena.exe", "ra-arena-vera.exe", "baseline.exe")]
            if len(names) == 1:
                expected = hashes[names[0]]
        if not expected or sha(path / item) != expected:
            raise ValueError(f"{item} snapshot changed")
    histories = []
    for i, r in enumerate(rows):
        child = path / f"{i:04d}"
        result = metadata(child / "match/results.jsonl")
        task = [r[k] for k in ("map", "side", "enemy_side", "opponent", "seed", "swap",
                                "planner", "free", "style")]
        if (task != inputs["tasks"][i] or r["intervention"] != name or r["index"] != i
                or r["outcome"] not in VALID or r["outcome"] != verdict(result, r["opponent"])
                or result["frames"][0] != r["frames"] or r["hash"] != result["stateHash"]):
            raise ValueError(f"invalid result for {i}")
        logs = read(child / "ares.jsonl")
        if not (len(logs) - 1) * STEP < r["frames"] <= len(logs) * STEP:
            raise ValueError(f"truncated history for {i}")
        histories.append(logs)
    return inputs, histories


def repair(logs, name):
    key = (REPAIRS[name], 62, 81)
    hp = [r["sites"].get(key, [None] * 4)[3] for r in logs]
    first = next((i for i, p in enumerate(hp) if p is not None), None)
    if first is None or first > 8 or not 0 <= hp[first] < 100:
        raise ValueError("no damaged fixture at its authoring site")
    def times(action):
        return [i for i, r in enumerate(logs)
                if any(x[0] == action and tuple(x[1:4]) == key for x in r["intents"])]
    issued = times("engineer_repair")
    last = next((i for i in range(first, len(logs)) if hp[i] is None), len(logs))
    engineers = [sum(r["units"].get(code, 0) for code in ENGINEERS) for r in logs]
    if not engineers[0]:
        raise ValueError("missing engineer")
    # A structure with reported 0% can be alive in a coarse health bucket.
    # Require continuous presence, an abrupt recovery and one fewer engineer.
    observed = next((i * STEP for i in range(first + 1, last)
                     if hp[i] == 100 and hp[i-1] <= 80 and engineers[i] < engineers[i-1]
                     and any(0 < i-j <= 24 for j in issued)), None)
    return dict(start=[first * STEP, hp[first]], issued=[i*STEP for i in issued],
                wrench=[i*STEP for i in times("repair")], recovery=observed,
                disappeared=last*STEP if last < len(logs) else None,
                end=hp[-1] if last == len(logs) else None, through=(len(logs)-1)*STEP)


def compare(treatment, control):
    left, a = treatment
    right, b = control
    if (left["ablate"] or right["ablate"] != ["emergency"]
            or fingerprint(left) != fingerprint(right) or len(a) != len(b)):
        raise ValueError("runs must differ only in --ablate emergency")
    outputs = []
    for live, off in zip(a, b):
        x, y = [repair(s, left["fixture"]) for s in (live, off)]
        if x["start"] != y["start"] or y["issued"] or x["through"] != y["through"]:
            raise ValueError("mismatched setup, control or observation horizon")
        outputs.append(dict(active=x, disabled=y,
                            saved_at_end=x["end"] is not None and y["end"] is None,
                            hp_delta=x["end"] - y["end"] if None not in (x["end"], y["end"]) else None))
    return outputs

def follow(logs, car):
    yard, barracks, works, products = LINES[car]
    if any("vehicles" not in r or "build" not in r for r in logs):
        raise ValueError("missing MCV/placement telemetry")
    if logs[0]["units"].get(car):
        raise ValueError("fixture reward must differ from the starting MCV")
    def owned(r, code):
        return any(k[0] == code for k in r["sites"])
    birth = next((i for i, r in enumerate(logs) if r["units"].get(car)), None)
    deployments = []
    for j, r in enumerate(logs):
        for vehicle, _, _, target, x, y, sent in r["vehicles"]:
            if vehicle != car or not sent or target != yard:
                continue
            key = (target, x, y)
            if key in r["sites"]:
                continue
            for k in range(j+1, min(j+7, len(logs))):
                if key in logs[k]["sites"]:
                    deployments.append((j*STEP, k*STEP, x, y))
                    break
    # Keep only the latest request leading to the first observation of a site.
    unique = sorted({entry[1:]: entry for entry in deployments}.values(), key=lambda entry: entry[1:])
    first = next((i for i, r in enumerate(logs) if owned(r, yard)), None)
    attributable = first is not None and any(d[1] == first*STEP for d in unique)
    if first is not None and any(owned(r, works) or owned(r, barracks) for r in logs[:first]):
        attributable = False
    out = dict(vehicle=car, observed=None if birth is None else birth*STEP,
               first_yard=None if first is None else first*STEP, exact_deployments=unique,
               initial_yard_linked=attributable, construction=[], delivered=None)
    if not attributable:
        return out
    cursor = first
    for code in (barracks, works):
        order = None
        for i in range(cursor, len(logs)):
            for action, kind, x, y in logs[i]["build"]:
                if kind != code:
                    continue
                if action == "produce":
                    order = i
                if action != "place" or order is None or (code, x, y) in logs[i]["sites"]:
                    continue
                k = next((k for k in range(i+1, min(i+5, len(logs)))
                          if (code, x, y) in logs[k]["sites"]), None)
                if k is not None:
                    out["construction"].append([code, order*STEP, i*STEP, k*STEP])
                    cursor = k
                    break
            if cursor > i:
                break
        else:
            return out
    # A unit increment without both a submitted order and a vehicle queue is insufficient.
    requests = {}
    head = set()
    for i in range(cursor, len(logs)):
        row = logs[i]
        for action, kind, _, _ in row["build"]:
            if action == "produce" and kind in products:
                requests[kind] = i
                head.discard(kind)
        for q in row["queues"]:
            if q[0] == "vehicle" and q[1] in requests and i > requests[q[1]] and q[3] in ("building", "ready"):
                head.add(q[1])
        for kind in sorted(head):
            if (row["units"].get(kind, 0) > logs[i-1]["units"].get(kind, 0)
                    and row["delivered"] > logs[i-1]["delivered"]):
                out["delivered"] = [kind, requests[kind]*STEP, i*STEP]
                return out
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, required=True)
    parser.add_argument("--control", type=Path)
    parser.add_argument("--out", type=Path, help="new report file inside --run (stdout by default)")
    args = parser.parse_args()
    for directory in (args.run, args.control):
        if directory and not directory.resolve().is_relative_to((ROOT / "runs").resolve()):
            parser.error("expected local run directory")
    if args.out and not args.out.resolve().is_relative_to(args.run.resolve()):
        parser.error("report must stay inside the experiment directory")
    inputs, histories = load(args.run)
    name = inputs["fixture"]
    if name in REPAIRS:
        if not args.control:
            parser.error("a matched --control with --ablate emergency is required")
        rows = compare((inputs, histories), load(args.control))
    elif name in VEHICLES and not args.control:
        rows = [follow(h, VEHICLES[name]) for h in histories]
    else:
        parser.error("use a forced MCV fixture without --control, or a rescue pair")
    report = dict(fixture=name, shroud=inputs["shroud"], rows=rows)
    if args.out:
        write(args.out, report)
    print(json.dumps(report))


if __name__ == "__main__":
    main()
