"""Seat-zero only. No hidden roles, inferred identities or opponent replay rows.

Generate a local case with league.py --fixture tower-engineer --side 0
--enemy-side 6 --mode yr:battle --frames 160 --seed 42 --record-economy
--no-shroud --nodes 96 --bot <snapshot> --out <RUN>.
In RUN/0000/match run the *same* ra-arena-vera.exe verify --ra2-dir <retail>
--replay replays/round-1.json --config engine/round-1.json --trace-views 0
> seat0.views. Then python -B check_tower.py RUN/0000 [--baseline OLD/0000].
For a paired run pass --tower-control OFF/0000 with only --ablate towers
changed. For a two-map privacy test, compare tower-spy to tower-alone using --cell-control
instead of --baseline. The same check works for tower-dog vs tower-dog-alone.
For passive fire compare tower-alone to tower-alone-dark or tower-engineer to
tower-dark with --power-control. The HP series uses public five-point bins.
Optionally verify --review-frame <frames> on each replay, reading only the
aggregate players.p1.stats.unitsKilled. A contact gap alone proves no kill.
No information about differing cells is emitted.
Projection rows are parsed by tick and aliases discarded immediately.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re

from check_infiltration import OUTCOMES, TICK, lines, parse, small
from tower_fixture import HEAVY, TOWER, TOWERS

PREFIX = ("ATESLA", *TOWER)
PRIORITY = {"ENGINEER", "SPY", "MGTK", "SREF", "DRON"}


def project(raw, state_hash, frames):
    views = []
    verified = False
    for line in raw:
        if line.startswith("VR "):
            _, frame, size = line.split()
            if int(frame) != TICK * len(views) or int(frame) >= frames or not 0 < int(size) <= 1048576:
                raise ValueError("invalid public view frame")
            views.append(dict(own=set(), enemies={}, actions=[], power=None))
        elif line.startswith("verified hashes="):
            match = re.fullmatch(r"verified hashes=(\d+) final_tick=(\d+) hash=([0-9a-f]+)", line)
            if (not match or int(match[1]) != frames or int(match[2]) != frames
                    or match[3] != state_hash):
                raise ValueError("unexpected final hash")
            verified = True
        elif views:
            row = views[-1]
            fields = line.split("\t")
            if fields[0] in ("o", "e"):
                key = (fields[5], int(fields[2]), int(fields[3]))
                if fields[0] == "o" and key == PREFIX:
                    row["own"].add(fields[1])
                if fields[0] == "e":
                    row["enemies"][fields[1]] = (*key, int(fields[6]))
            elif fields[0] == "a" and fields[1] in ("attack", "force_attack", "force_attack_target"):
                row["actions"].append(fields[1:5])
            elif fields[0] == "p":
                row["power"] = tuple(map(int, fields[2:4]))
    if not verified:
        raise ValueError("unverified public projection")
    for row in views:
        objects, cells, forced = set(), set(), set()
        for kind, actor, x, y in row["actions"]:
            if actor not in row["own"]:
                continue
            if kind == "force_attack":
                cells.add((int(x), int(y)))
            elif x in row["enemies"]:
                (objects if kind == "attack" else forced).add(row["enemies"][x])
        yield (bool(row["own"]), set(row["enemies"].values()), objects, forced, cells, row["power"])


def audit(metrics, diags, projection, samples):
    first, choices, offers, orders, observed = {}, Counter(), Counter(), Counter(), Counter()
    traces = iter(projection)
    n = 0
    recent = {}
    pending, responses = {}, {}
    previous_target = None
    transitions, last = [], None
    for frame, cash, _, submitted, _, _, row in parse(metrics, diags):
        n += 1
        sight = next(traces, None)
        if sight is None:
            raise ValueError("projection truncated")
        tower, contacts, normal, forced, cells, power = sight
        available = normal | forced
        l = row["ledger"]
        if (l["schema"] != 1 or l["balance"] != cash or len(l["tower_targets"]) >= 192
                or power != (l["output"], l["drain"])
                or tower != any(tuple(x[:3]) == PREFIX for x in l["assets"])):
            raise ValueError("view and ledger disagree")
        if frame == 0 and any(g[:3] == ["ADOG", 64, 79] for g in l.get("guards_own", [])):
            first["dog_post"] = frame
        if frame == TICK and any(g[:3] == ["NAPSIS", 63, 83] for g in l["assets"]):
            first["sensor_transferred"] = frame
        state = sorted((code, hp) for code, _, _, hp in contacts if code in PRIORITY or code == HEAVY)
        if (power, state) != last:
            transitions.append((frame, power, state))
            last = power, state
        if frame == TICK and not tower:
            raise ValueError("defense not transferred")
        if not tower and frame > TICK:
            first.setdefault("tower_missing", frame)
        if tower and power[0] >= power[1]:
            first.setdefault("supplied", frame)
        catalogue = {tuple(r[3:7]) for r in l["tower_targets"] if tuple(r[:3]) == PREFIX}
        if catalogue != available:
            raise ValueError("projected targets and candidate ledger disagree")
        if cells:
            first.setdefault("cell_offer", frame)
            if any(p in recent and p not in {(e[1], e[2]) for e in contacts}
                   and frame - recent[p] <= 96 for p in cells):
                first.setdefault("recent_cell_offer", frame)
        if forced:
            first.setdefault("forced_target_offer", frame)
        # Stock ATESLA range is eight. Sixteen cells deliberately leaves
        # room for footprints and rounding. Flag the extreme regression,
        # not a purported replacement for the engine range calculation.
        if any((x-TOWER[0])**2 + (y-TOWER[1])**2 > 16**2 for _, x, y, _ in available):
            first.setdefault("distant_offer", frame)
        if (available or cells) and power[0] < power[1]:
            first.setdefault("offer_during_deficit", frame)
        visible = {r[0] for r in contacts}
        codes = {r[0] for r in available}
        # A gap is not a kill. Do not bridge it with a new contact of that
        # type. No never-seen actors or replays from other seats are needed.
        for code, (f0, x, y, hp) in list(pending.items()):
            group = [r for r in contacts if r[0] == code]
            if (len(group) != 1 or frame - f0 > 128
                    or (x-group[0][1])**2 + (y-group[0][2])**2 > 16):
                responses[code] = "lost_or_ambiguous"
            elif group[0][3] < hp:
                responses[code] = "hp_down_after_order"
            else:
                continue
            del pending[code]
        for code, _, _, hp in contacts:
            if code in PRIORITY or code == HEAVY:
                observed[code] += 1
                first.setdefault("seen_" + code, frame)
                if hp < 100:
                    first.setdefault("hurt_" + code, frame)
        if tower and HEAVY in visible and visible & PRIORITY:
            first.setdefault("visible_pair", frame)
        offers.update(codes)
        pair = HEAVY in codes and bool(codes & PRIORITY)
        if pair:
            first.setdefault("offered_pair", frame)
        used = Counter()
        for kind, actor, x, y, target, tx, ty in l["tower_orders"]:
            if (actor, x, y) != PREFIX:
                continue
            if not tower:
                raise ValueError("missing actor")
            used[kind] += 1
            if kind == "force_attack" and not target:
                if (tx, ty) not in cells:
                    raise ValueError("unoffered ground action")
                orders["public_cell"] += 1
                first.setdefault("cell_order", frame)
                if (tx, ty) in recent and frame - recent[tx, ty] <= 96:
                    orders["recent_public_cell"] += 1
                continue
            # Arena's PublicKind normalizes the verifier's force_attack_target
            # into force_attack. The public target field disambiguates cells.
            options = {"attack": normal, "force_attack": forced}.get(kind, set())
            match = [r for r in options if r[:3] == (target, tx, ty)]
            if not match:
                raise ValueError("unoffered object")
            if target not in responses and sum(r[0] == target for r in contacts) == 1:
                pending.setdefault(target, (frame, tx, ty, match[0][3]))
            if pair and target in PRIORITY and "hurt_HTNK" in first and first["hurt_HTNK"] < frame:
                first.setdefault("priority_after_heavy_hit", frame)
                if previous_target == HEAVY:
                    first.setdefault("redirect_after_heavy_hit", frame)
            previous_target = target
            first.setdefault("order_" + target, frame)
            orders[target] += 1
            if pair:
                choices[target] += 1
                first.setdefault("competing_choice", target)
        if any(submitted.count(kind + "-") < count for kind, count in used.items()):
            raise ValueError("unpaired submitted tower order")
        recent.update({(x,y):frame for code,x,y,_ in contacts if code in ("SPY","MGTK")})
    if n != samples or n < 2 or next(traces, None) is not None:
        raise ValueError("sample count mismatch")
    responses.update({k: "unresolved" for k in pending})
    return dict(first=first, transitions=transitions, observed=observed, offered_steps=offers, orders=orders,
                competing_choices=choices, subsequent_observation=responses)


def check(folder):
    m = small(folder / "summary.json")
    cfg = small(folder.parent / "inputs.json")
    fixture = m["intervention"]
    if (fixture not in TOWERS or cfg["fixture"] != fixture or cfg["interval"] != TICK
            or m["swap"] or m["waypoints"] != [0, 1] or m["map"] != "PCOFDUNE.MAP"
            or (m["side"], m["enemy_side"], m["opponent"]) != (0, 6, "native-brutal")
            or not cfg["record_economy"] or cfg["mode"] != "yr:battle"
            or m["outcome"] not in OUTCOMES or cfg["max_frames"] > 4096):
        raise ValueError("unexpected intervention")
    hashes = {Path(k.replace(chr(92), "/")).name: v for k, v in cfg["sha256"].items()}
    bots = [v for k, v in hashes.items() if k.startswith("ares-") and k.endswith(".exe")]
    if len(bots) != 1 or not {"fixture.map", "rulesmd.ini", "RaArena.exe", "ra-arena-vera.exe"} <= hashes.keys():
        raise ValueError("missing provenance")
    key = [m["seed"], fixture, hashes["fixture.map"], hashes["rulesmd.ini"],
           {k: v for k, v in cfg.items() if k not in ("fixture", "sha256", "ablate", "tasks", "judge_revision")}]
    report = dict(fixture=fixture, frames=m["frames"], outcome=m["outcome"], host=hashes["ra-arena-vera.exe"],
                  bot=bots[0], judge=hashes["RaArena.exe"], disabled=cfg["ablate"])
    if m["outcome"] == "invalid":
        return None, report
    views = project(lines(folder / "match/seat0.views"), m["hash"], m["frames"])
    report.update(audit(lines(folder / "ares.tsv"), lines(folder / "ares.jsonl"), views, m["samples"]))
    expected = {"dog_post": fixture in ("tower-dog", "tower-dog-alone", "tower-both"),
                "sensor_transferred": fixture in ("tower-sensor", "tower-both")}
    if any((tag in report["first"]) != present for tag, present in expected.items()):
        raise ValueError("incorrect sensor or dog setup")
    report["own_types"] = sorted({s.split("\t")[5] for s in lines(folder / "match/seat0.views")
                                  if s.startswith("o\t")})
    return key, report


def cell_parity(left, right):
    """Only compare nonempty tower samples at matching public contact states."""
    matched = 0
    left, right = list(left), list(right)
    if len(left) != len(right):
        raise ValueError("unequal sampling windows")
    for a, b in zip(left, right):
        if not a[0] or a[:4] != b[:4] or a[5] != b[5]:
            continue
        if a[4] != b[4]:
            raise ValueError("different force samples at matching contact states")
        matched += bool(a[4])
    if not matched:
        raise ValueError("no comparable force samples")
    return matched


def validate_ablation(key, other, report, control):
    if (key is None or key != other or control["orders"]
            or any(report[k] != control[k] for k in ("bot", "host", "judge", "frames"))
            or "towers" in report["disabled"]
            or sorted(control["disabled"]) != sorted([*report["disabled"], "towers"])):
        raise ValueError("different binary, scenario, duration or tower ablation")


def validate_pair(a, b, report, control, power):
    allowed = (("tower-alone", "tower-alone-dark"), ("tower-engineer", "tower-dark")) if power else (
        ("tower-spy", "tower-alone"), ("tower-dog", "tower-dog-alone"))
    if (a is None or b is None or a[0] != b[0] or a[3:] != b[3:]
            or not any({a[1], b[1]} == set(pair) for pair in allowed)
            or any(report[k] != control[k] for k in ("bot", "host", "judge", "disabled"))):
        raise ValueError("unmatched controls, settings or binaries")
    if not power:
        return
    for case in (report, control):
        first = case["first"]
        if (case["orders"] or case["offered_steps"] or "cell_offer" in first or "tower_missing" in first
                or set(case["own_types"]) - {"AMCV", "GACNST", "GAPOWR", "GAPILE", "ATESLA"}
                or ("supplied" in first) == case["fixture"].endswith("-dark")):
            raise ValueError("not an isolated passive-fire contrast")


def views(folder):
    m = small(folder / "summary.json")
    return project(lines(folder / "match/seat0.views"), m["hash"], m["frames"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--baseline", type=Path, help="same setup, versions or policy may differ")
    group.add_argument("--cell-control", type=Path, help="compare paired public cell samples")
    group.add_argument("--tower-control", type=Path, help="matched run with --ablate towers")
    group.add_argument("--power-control", type=Path, help="isolated tower vs unpowered control")
    args = parser.parse_args()
    key, report = check(args.case)
    if args.baseline:
        old, control = check(args.baseline)
        if key is None or old != key:
            parser.error("expected same scenario, seat settings, seed, rules and frame cap")
        report = dict(current=report, reference=control)
    if args.tower_control:
        other, control = check(args.tower_control)
        validate_ablation(key, other, report, control)
        report = dict(current=report, reference=control)
    if args.cell_control or args.power_control:
        other, control = check(args.cell_control or args.power_control)
        validate_pair(key, other, report, control, bool(args.power_control))
        if args.cell_control:
            report = dict(matching_cell_samples=cell_parity(views(args.case), views(args.cell_control)))
        else:
            report = dict(current=report, reference=control)
    print(json.dumps(report, indent=2))
