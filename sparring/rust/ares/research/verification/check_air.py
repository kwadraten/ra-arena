"""Public air support audit. python -B check_air.py RUN/0000 --pair CONTROL/0000

See air_fixture.py. --ablate air-cover disables the full air cover feature,
including the generic order exclusion. --ablate air-priority disables only the
extra local weight. Never infer that a missed contact was destroyed or that
a wing command launched a sortie. Optional offline review requires running
ra-arena-vera.exe verify --replay replays/round-1.json --config engine/round-1.json
--ra2-dir <retail> --review-snapshots air.jsonl in each match directory first.
Compare final hashes to summary.json before adding --postmatch. Those snapshots
remain separate from bot decisions and cannot establish the exact outage tick.
"""
import argparse
from collections import Counter
import json
from pathlib import Path

from air_fixture import AIR_FIXTURES, MIXES, PAD, GUN, PLANT, FACTORY
from check_infiltration import OUTCOMES, TICK, lines, parse, small


def targets(fixture):
    if fixture not in AIR_FIXTURES:
        raise ValueError("unknown air intervention")
    sites = {("GAWEAP", *FACTORY)}
    if fixture != "air-dark":
        sites.add(("GAPOWR", *PLANT))
    if fixture != "air-clear":
        sites.add(("NASAM", *GUN))
    if fixture == "air-redundant":
        sites.add(("GAPOWR", 71, 81))
    return sites


def audit(fixture, metrics, diags, samples):
    expected = targets(fixture)
    roster = Counter(MIXES.get(fixture, ("HTNK",) * 3))
    hp, first, totals, claims = {}, {}, Counter(), Counter()
    n, lowest = 0, 2
    for f, cash, _, orders, _, _, row in parse(metrics, diags):
        l = row["ledger"]
        n += 1
        wings = [r for r in l["wings"] if r[0] == "BEAG"]
        if (l["schema"] != 1 or cash != l["balance"] or cash < 0
                or len(wings) != l["units"].get("BEAG", 0)
                or len(l["wings"]) >= 48 or len(l["threats"]) >= 128):
            raise ValueError("inconsistent air ledger")
        if not f and (len(wings) != 2 or any(l["units"].get(k) != v for k, v in roster.items())):
            raise ValueError("missing strike group")
        sites = {tuple(r[:3]): r[3] for r in l["sites"]}
        active = {tuple(r[:3]) for r in l["threats"]}
        sam = ("NASAM", *GUN) in active
        if f == TICK:
            if (not expected <= sites.keys() or not expected - {("GAWEAP", *FACTORY)} <= active
                    or sam != (fixture != "air-clear")
                    or (("GAPOWR", *PLANT) in active) != (fixture != "air-dark")
                    or any(r[0] == "HTK" for r in l["threats"]) != (fixture == "air-mobile")
                    or ("GAAIRC", *PAD) not in {tuple(r[:3]) for r in l["assets"]}):
                raise ValueError("unexpected transferred sites")
        if f:
            for site in sorted(expected):
                key = "%s@%s,%s" % site
                if site not in sites:
                    first.setdefault(key + "_missing", f)
                else:
                    if sites[site] < 100:
                        first.setdefault(key + "_hurt", f)
                    hp[key] = sites[site]
        if len(wings) < 2:
            first.setdefault("wing_count_down", f)
        if any((x - PAD[0]) ** 2 + (y - PAD[1]) ** 2 > 25 for _, x, y, _ in wings):
            first.setdefault("away_from_pad", f)
        if any(r[3] < 100 for r in wings):
            first.setdefault("wing_hurt", f)
        lowest = min(lowest, len(wings))
        claims.update(e for e in row["skills"] if e.startswith(("wing_", "sortie_")))
        attacks = 0
        for action, code, x, y, actor, *_ in l["intents"]:
            if action != "attack" or actor not in ("BEAG", *roster):
                continue
            attacks += 1
            key = actor + "->" + code
            totals[key] += 1
            first.setdefault(key, f)
            if actor == "BEAG" and sam:
                totals["air_with_sam_visible"] += 1
            if actor in roster and (code, x, y) in active:
                totals["ground_vs_public_threat"] += 1
        if attacks > orders.count("attack-"):
            raise ValueError("unpaired air or ground orders")
    if n != samples or n < 2:
        raise ValueError("incomplete samples")
    return dict(last_frame=f, first=first, commands=totals, claims=claims,
                final_ground={k: l["units"].get(k, 0) for k in roster},
                min_wings=lowest, last_wings=len(wings), last_observed_hp=hp)


def review(rows, end):
    snapshots = []
    for raw in rows:
        d = json.loads(raw)
        if "players" not in d:
            continue
        frame = d["frame"]
        if ((not snapshots and frame != 0) or len(snapshots) >= 512
                or snapshots and snapshots[-1]["frame"] >= frame):
            raise ValueError("unexpected projection")
        own, foe = d["players"]["p1"], d["players"]["p2"]
        output, drain = foe["power"]
        snapshots.append(dict(frame=frame, power=[output, drain], deficit=output < drain,
                              aa=[r[:4] for r in foe["objects"] if r[0] in ("NASAM", "HTK")],
                              armor=[r[:4] for r in foe["objects"] if r[0] == "HTNK"],
                              ground=[r[:4] for r in own["objects"] if r[0] in ("HTNK","MGTK","SREF")],
                              wings=[r[:4] for r in own["objects"] if r[0] == "BEAG"],
                              losses=own["stats"]["unitsLost"]))
    if not snapshots or snapshots[-1]["frame"] != end:
        raise ValueError("missing projection end")
    return snapshots


def check(folder, postmatch=False):
    m = small(folder / "summary.json")
    cfg = small(folder.parent / "inputs.json")
    fixture = m["intervention"]
    if (fixture not in AIR_FIXTURES or cfg["fixture"] != fixture or cfg["interval"] != TICK
            or m["swap"] or m["waypoints"] != [0, 1] or m["map"] != "PCOFDUNE.MAP"
            or (m["side"], m["enemy_side"], m["opponent"]) != (1, 0, "native-brutal")
            or not cfg["record_economy"] or cfg["mode"] != "yr:battle" or cfg["shroud"]
            or m["outcome"] not in OUTCOMES
            or cfg["ablate"] not in ([], ["air-cover"], ["air-priority"])):
        raise ValueError("unexpected intervention")
    meta = dict(fixture=fixture, seed=m["seed"], disabled=cfg["ablate"], outcome=m["outcome"])
    if m["outcome"] == "invalid":
        return None, meta
    hashes = sorted((Path(k.replace(chr(92), "/")).name, v) for k, v in cfg["sha256"].items())
    if not {"fixture.map", "ares-bot.exe", "rulesmd.ini", "ra-arena-vera.exe"} <= {k for k, _ in hashes}:
        raise ValueError("missing provenance")
    key = [hashes, [m[k] for k in ("seed", "planner", "style", "free")],
           {k: v for k, v in cfg.items() if k not in ("sha256", "ablate", "tasks")}]
    if postmatch:
        meta["offline"] = review(lines(folder / "match/air.jsonl"), m["frames"])
    return key, dict(meta, **audit(fixture, lines(folder / "ares.tsv"),
                                  lines(folder / "ares.jsonl"), m["samples"]))


def compare(key, a, other_key, b):
    if key is None or key != other_key or bool(a["disabled"]) == bool(b["disabled"]):
        raise ValueError("expected full treatment and a single matching ablation")
    return [b, a] if a["disabled"] else [a, b]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path)
    parser.add_argument("--pair", type=Path)
    parser.add_argument("--postmatch", action="store_true")
    args = parser.parse_args()
    key, report = check(args.case, args.postmatch)
    if args.pair:
        report = compare(key, report, *check(args.pair, args.postmatch))
    print(json.dumps(report, indent=2))
