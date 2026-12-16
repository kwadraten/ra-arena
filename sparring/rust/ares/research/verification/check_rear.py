"""Audit public rear-fixture diagnostics, never hidden cargo or confirmed kills.

Example from this directory: python -B check_rear.py RUN/0000 --pair OFF_RUN/0000
Generate RUN with league.py --fixture rear-flight --side 6 --enemy-side 0
--mode yr:battle --no-shroud --record-economy --nodes 96 --frames 1280 --seed 42
--bot <snapshot> --out <RUN>. Repeat with --ablate security in a new directory.
Other fixtures are listed in rear_fixture.py. The sensor trial needs an actual
spy contact to show detection. Power loss alone does not identify an attacker.

Optional offline, after the game and only on local fixtures, from each seat's
match directory: ra-arena-vera.exe verify --replay replays/round-1.json
--config engine/round-1.json --ra2-dir <retail> --review-snapshots rear.jsonl
Check the final state hash against summary.json before passing --postmatch.
That option summarizes both seats. No review data is provided to the bot.
"""
import argparse
from collections import Counter, deque
import json
from pathlib import Path

from check_infiltration import OUTCOMES, TICK, lines, parse, small
from rear_fixture import POST, REAR_FIXTURES


def gap(p, q):
    return (p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2


def audit(fixture, metrics, diags, samples):
    if fixture not in REAR_FIXTURES:
        raise ValueError("unknown intervention")
    post = "NAHAND" if fixture == "rear-barracks" else "NAWEAP"
    if fixture == "rear-walk-tech":
        post = "NATECH"
    if "-power" in fixture:
        post = "NAPOWR"
    first, commands, seen, claims = {}, Counter(), Counter(), Counter()
    history = deque(maxlen=6)
    known = set()
    prior = None
    hp = None
    n = 0
    for f, cash, _, orders, visible, _, row in parse(metrics, diags):
        l = row["ledger"]
        if l["schema"] != 1 or cash != l["balance"] or cash < 0:
            raise ValueError("ledger mismatch")
        n += 1
        claims.update(e for e in row["skills"] if e.startswith(("rear_", "spy_intercept",
                                                                "relay_escort", "demolition_intercept")))
        contacts = l["watch_contacts"]
        if len(contacts) >= 48 or len(contacts) > visible or len(l["guards_own"]) >= 48:
            raise ValueError("incomplete observations")
        buildings = [r for r in l["assets"] if r[0] == post and tuple(r[1:3]) == POST]
        if len(buildings) > 1 or (f == TICK and not buildings):
            raise ValueError("expected one transferred post")
        hp = buildings[0][3] if buildings else None
        if f and not buildings:
            first.setdefault("post_missing", f)
        if fixture == "rear-flight-static" and f == TICK and not any(
                x[:3] == ["NALASR", 66, 81] for x in l["assets"]):
            raise ValueError("missing support building")
        if f == 0 and fixture.startswith("rear-flight"):
            expected = 3 if fixture == "rear-flight-third" else 2
            if sum(x[0] == "FLAKT" for x in l["guards_own"]) != expected:
                raise ValueError("missing flak defenders")
        if "sell-" in orders:
            first.setdefault("sell_command_any", f)
        if prior and l["output"] == 0 and buildings:
            first.setdefault("output_fell_to_zero", f)
        prior = l["output"]
        if l["output"] > l["drain"] and {"NAPSIS", "NANRCT"} <= {r[0] for r in l["assets"]}:
            first.setdefault("sensor_with_surplus", f)
        dogs = [r[1:3] for r in l["guards_own"] if r[0] in ("DOG", "ADOG")]
        if dogs and min(gap(p, POST) for p in dogs) <= 25:
            first.setdefault("dog_at_post", f)
        flights = []
        for code, x, y, _, owner in contacts:
            if code not in ("SPY", "TANY", "SHAD"):
                continue
            if not owner or not (0 <= x < 512 and 0 <= y < 512):
                raise ValueError("invalid contact")
            fresh = (owner, code) not in known
            known.add((owner, code))
            seen[code] += 1
            if gap((x, y), POST) > 100:
                continue
            first.setdefault(code, f)
            if code == "SHAD":
                flights.append((owner, x, y))
                if gap((x, y), POST) <= 25 and any(gap(p, POST) <= 25 for p in dogs):
                    first.setdefault("dog_near_flight_at_post", f)
            elif fresh and any(o == owner and gap((x, y), (a, b)) <= 49
                                          for batch in history for o, a, b in batch):
                first.setdefault("possible_drop_" + code, f)
        history.append(flights)
        attacks = 0
        for kind, target, x, y, actor, *_ in l["intents"]:
            if kind != "attack" or target not in ("TANY", "SHAD", "SPY"):
                continue
            if not any(r[:3] == [target, x, y] for r in contacts):
                raise ValueError("unobserved target")
            attacks += 1
            commands[actor + "->" + target] += 1
            first.setdefault("attack_" + target, f)
        if attacks > orders.count("attack-"):
            raise ValueError("missing submitted attack")
    if n != samples or n < 2:
        raise ValueError("missing samples")
    return dict(first=first, seen=seen, commands=commands, claims=claims,
                last_frame=f, post=post, post_final_hp=hp,
                post_continuous="post_missing" not in first)


def review(rows, final_frame):
    # Official offline projections only. An AI kill count is not a unit ID.
    start = end = None
    route = []
    for raw in rows:
        r = json.loads(raw)
        if "players" not in r:
            continue
        if start is None:
            if r["frame"] != 0:
                raise ValueError("no opening snapshot")
            start = r
        if end and r["frame"] <= end["frame"]:
            raise ValueError("out of order projection")
        end = r
        if len(route) >= 512:
            raise ValueError("oversized scenario")
        seats = r["players"]
        route.append(dict(frame=r["frame"], output=seats["p1"]["power"][0],
                          local=[x[:4] for x in seats["p1"]["objects"]
                                 if x[0] in ("DOG", "ADOG") and gap(x[1:3], POST) <= 144],
                          hostile=[x[:4] for x in seats["p2"]["objects"]
                                   if x[0] in ("SPY", "TANY", "SHAD")],
                          kills=seats["p1"]["stats"]["unitsKilled"],
                          losses=seats["p2"]["stats"]["unitsLost"]))
    if not end or end["frame"] != final_frame:
        raise ValueError("incomplete projection")
    enemy = end["players"]["p2"]
    return dict(route=route, produced=enemy["stats"]["producedByType"],
                survivors=Counter(x[0] for x in enemy["objects"] if x[5] != "building"),
                ranked=Counter(x[0] for x in enemy["objects"] if x[5] != "building" and x[4] > 0))


def check(folder, postmatch=False):
    m = small(folder / "summary.json")
    cfg = small(folder.parent / "inputs.json")
    fixture = m["intervention"]
    if (fixture not in REAR_FIXTURES or cfg["fixture"] != fixture or cfg["interval"] != TICK
            or m["swap"] or m["waypoints"] != [0, 1] or m["map"] != "PCOFDUNE.MAP"
            or (m["side"], m["enemy_side"], m["opponent"]) != (6, 0, "native-brutal")
            or not cfg["record_economy"] or cfg["mode"] != "yr:battle"
            or m["outcome"] not in OUTCOMES or cfg["ablate"] not in ([], ["security"])):
        raise ValueError("unexpected intervention")
    meta = dict(fixture=fixture, seed=m["seed"], ablated=bool(cfg["ablate"]), outcome=m["outcome"])
    if m["outcome"] == "invalid":
        return None, meta
    hashes = sorted((Path(k.replace(chr(92), "/")).name, v) for k, v in cfg["sha256"].items())
    if not {"fixture.map", "ares-bot.exe", "rulesmd.ini", "ra-arena-vera.exe"} <= {k for k, _ in hashes}:
        raise ValueError("missing provenance")
    key = [hashes, [m[k] for k in ("seed", "planner", "style", "free")],
           {k: v for k, v in cfg.items() if k not in ("sha256", "ablate", "tasks")}]
    if postmatch:
        meta["offline"] = review(lines(folder / "match/rear.jsonl"), m["frames"])
    return key, dict(meta, **audit(fixture, lines(folder / "ares.tsv"),
                                  lines(folder / "ares.jsonl"), m["samples"]))


def compare(key, a, other_key, b):
    if key is None or key != other_key or a["ablated"] == b["ablated"]:
        raise ValueError("expected matching pair, changing only security")
    return [b, a] if a["ablated"] else [a, b]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path)
    parser.add_argument("--pair", type=Path)
    parser.add_argument("--postmatch", action="store_true", help="include verified offline projections")
    args = parser.parse_args()
    key, report = check(args.case, args.postmatch)
    if args.pair:
        report = compare(key, report, *check(args.pair, args.postmatch))
    print(json.dumps(report, indent=2))
