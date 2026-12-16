"""Audit a completed return fixture, optionally against one frozen ablation.

Only the offline verifier reads the other seat. A tag or point order is not
survival. Results count observed bodies and conservative continuous tracks.
See RETURN.md for commands and interpretation.
"""
import argparse
from collections import Counter
import json
from pathlib import Path

from impact import read, STEP
from interventions import load, fingerprint
from return_fixture import RETURNS, deployment

ARMOR = {"HTNK", "MTNK"}
SWITCHES = {"safe-return", "strike-exit", "cover-exit", "disengage", "motion-track",
            "campaign-search", "wounded-rear", "exit-corridor", "sentry-route", "peel", "outnumbered"}
HOME = (56, 81)


def squared(p, q):
    return sum((x - y)**2 for x, y in zip(p, q, strict=True))


def roster(ledger, codes):
    known = [u for u in ledger["roster"] if u[1] in codes]
    ids = {u[0]: tuple(u[1:]) for u in known}
    expected = Counter({k: v for k, v in ledger["units"].items() if k in codes})
    if len(ids) != len(known) or Counter(r[0] for r in ids.values()) != expected:
        raise ValueError("roster missing or duplicated")
    return ids


def check_opening(name, own, other, established):
    troops, sites = deployment(name)
    for seat, ledger in enumerate((own, other)):
        expected = Counter((c, x, y) for s, c, x, y, _ in troops if s == seat)
        received = roster(ledger, {c for c, *_ in expected})
        if Counter(r[:3] for r in received.values()) != expected:
            raise ValueError("wrong opening force")
        for s, c, x, y in sites:
            if s == seat and (c, x, y) not in ledger["sites"]:
                raise ValueError("missing obstacle or industry")
    if not any(c == "GACNST" and squared((x, y), HOME) <= 4
               for c, x, y in established["sites"]):
        raise ValueError("wrong home for route")


def crossing(origin, here):
    # Lateral offset from the actual straight chord, away from both endpoints.
    dx, dy = HOME[0] - origin[0], HOME[1] - origin[1]
    x, y = here[0] - origin[0], here[1] - origin[1]
    total = dx*dx + dy*dy
    progress = 10 * (dx*x + dy*y)
    return total <= progress <= 9*total and (x*dy - y*dx)**2 > 16*total


def paths(own, enemy, start):
    initial = roster(own[1], ARMOR)
    last, bent, safely_bent = dict(initial), set(), set()
    entries, seen, changed, inside, times = set(), set(), 0, 0, {}
    nearby, safe, tracked = set(), set(), set(initial)
    max_at_home = 0
    for i in range(1, len(own)):
        rows = roster(own[i], ARMOR)
        towers = [(x, y) for k, x, y in enemy[i]["sites"] if k == "NALASR"]
        changed += len(rows.keys() - last.keys())
        tracked.intersection_update(rows)
        at_home = set()
        for k, (unit, x, y, hp) in rows.items():
            if k in tracked and (last[k][0] != unit or squared((x, y), last[k][1:3]) > 25):
                tracked.remove(k)
            if i < start:
                continue
            if squared((x, y), HOME) <= 100:
                at_home.add(k)
            if k not in tracked or k in entries:
                continue
            # Geometric exposure proxy only. Do not infer a shot from range.
            if any(squared((x, y), anchor) <= 36 for anchor in towers):
                nearby.add(k)
                inside += 1
            if crossing(initial[k][1:3], (x, y)):
                bent.add(k)
            if k in at_home:
                entries.add(k)
                times[k] = i*STEP
                if k not in nearby:
                    safe.add(k)
                    if k in bent:
                        safely_bent.add(k)
            seen.add(k)
        last = rows
        max_at_home = max(len(at_home), max_at_home)
    return dict(initial=len(initial), new_track_labels=changed, continuous_end=len(tracked),
                peak_near_home=max_at_home, verified_tracks=len(seen), arrived=len(entries),
                first_arrival=min(times.values(), default=None), wide_turns=len(bent),
                away_from_posts=len(safe), wide_arrivals=len(safely_bent),
                wide_still_visible=len(safely_bent & tracked), post_samples=inside,
                survivors=len(last), hp_sum=sum(o[3] for o in last.values()))


def measure(name, own, enemy, logs):
    if len(own) < 5 or len(own) != len(enemy) or len(own) != len(logs):
        raise ValueError("incomplete paired decision history")
    check_opening(name, own[1], enemy[1], own[2])
    initial_count = len(roster(enemy[1], {"SREF"}))
    strikes, exits = [], []
    for i, x in enumerate(logs):
        for event in (x.get("planning") or {}).get("disengage", []):
            if (event["mode"] == "strike" and event["target"][0] == "SREF"
                    and event["accepted"] > 0):
                focus = [r for r in own[i]["attacks"] if r[3] == "SREF"]
                if not focus or not event["targetVisible"]:
                    raise ValueError("strike did not issue a current legal target order")
                strikes.append((i, event, len(focus)))
            if event["mode"] == "disengage" and event["accepted"] > 0:
                exits.append((i, event))
    killed, release, issued = None, None, None
    if strikes:
        issued, shot, _ = strikes[0]
        if initial_count != 1 or roster(enemy[issued], {"SREF"}) == {}:
            raise ValueError("ambiguous prism")
        # No online kill label. Look for a sustained disappearance from the
        # defending player's OWN roster, without extra SREFs or new transfers.
        gone = next((i for i in range(issued+1, len(enemy))
                     if not roster(enemy[i], {"SREF"})), None)
        if (gone is not None and gone < len(enemy)-1
                and all(not roster(row, {"SREF"}) for row in enemy[gone:])):
            killed = gone
        release = next((i for i, event in exits if i > issued
                        and event.get("originFrame") == shot["originFrame"]), None)
    start = release if release is not None else (exits[0][0] if exits else 1)
    result = paths(own, enemy, start)
    # The treatment can alter when the withdrawal starts and which actors
    # survive tracking. Count every observed vehicle over the identical time
    # span as well. Keep exposure and hit attribution separate.
    samples = near = lost = 0
    previous = {}
    for i in range(1, len(own)):
        positions = [(x,y) for k,x,y in enemy[i]["sites"] if k == "NALASR"]
        observed = roster(own[i], ARMOR)
        samples += len(observed)
        for k,(code,x,y,hp) in observed.items():
            if any(squared((x,y),p) <= 36 for p in positions):
                near += 1
                before = previous.get(k)
                if (before and before[0]==code and squared((x,y),before[1:3]) <= 25
                        and hp is not None and before[3] is not None):
                    lost += max(0,before[3]-hp)
        previous = observed
    result.update(full_post_samples=near, armor_samples=samples, hp_drop_near_posts=lost)
    # These figures are intentionally independent: a good return is possible
    # without destroying a target; delayed losses need separate reporting.
    result.update(strike_frame=issued*STEP if issued is not None else None,
                  first_volley_orders=strikes[0][2] if strikes else 0,
                  defender_absent_frame=killed*STEP if killed is not None else None,
                  release_frame=release*STEP if release is not None else None,
                  kill_then_exit=killed is not None and release is not None and killed <= release,
                  detour_ticks=sum("column_home_detour" in s["skills"] for s in logs),
                  exit_ticks=sum("withdraw_waypoint" in s["skills"] for s in logs),
                  rear_ticks=sum("column_wounded_rear" in s["skills"] for s in logs),
                  end_frame=(len(logs)-1)*STEP,
                  sentry_present=any(k=="NALASR" for k, x, y in enemy[1]["sites"]),
                  final_enemy_armor=len(roster(enemy[-1], ARMOR)),
                  prism_present_at_end=bool(roster(enemy[-1], {"SREF"})))
    return result


def audited(folder):
    inputs, trials = load(folder)
    if (inputs["fixture"] not in RETURNS or len(trials) != 1
            or inputs["tasks"][0][3] != "script" or inputs["tasks"][0][5]
            or len(trials[0])*STEP != inputs["max_frames"]):
        raise ValueError("need a full two-seat return fixture")
    run = folder / "0000"
    with (run / "ares.jsonl").open(encoding="utf8") as f:
        rows = [json.loads(s) for s in f]
    return inputs, measure(inputs["fixture"], trials[0], read(run / "script.jsonl"), rows)


def compare(a, b):
    left, on = a
    right, off = b
    if (left["ablate"] or len(right["ablate"]) != 1 or right["ablate"][0] not in SWITCHES
            or fingerprint(left) != fingerprint(right)):
        raise ValueError("unpaired fixture, snapshot, seed or ablation")
    if right["ablate"] == ["strike-exit"] and off["strike_frame"] is not None:
        raise ValueError("strike survived ablation")
    if right["ablate"] == ["safe-return"] and off["exit_ticks"]:
        raise ValueError("withdraw path survived ablation")
    return {k: on[k] - off[k] for k in ("survivors","hp_sum","new_track_labels",
                                       "arrived","wide_arrivals","post_samples","final_enemy_armor")}


def series_identity(metadata):
    shared = fingerprint(metadata)
    for key in ("fixture", "shroud"):
        shared.pop(key)
    shared["sha256"].pop("fixture.map")
    return shared


def aggregate(rows):
    """Require a complete predeclared sweep at both visibility settings."""
    summary = {}
    shared = None
    knob = None
    needed = {(name, shroud) for name in RETURNS for shroud in (False, True)}
    for active, control in rows:
        info, on = active
        _, off = control
        delta = compare(active, control)
        identity = series_identity(info)
        ablation = control[0]["ablate"][0]
        key = (info["fixture"], info["shroud"])
        if key not in needed or (shared is not None and (identity != shared or knob != ablation)):
            raise ValueError("duplicate or mixed experiment")
        needed.remove(key)
        shared, knob = identity, ablation
        group = summary.setdefault("shroud" if key[1] else "open",
                                   dict(pairs={}, deltas=Counter(), active=Counter(), control=Counter()))
        for name in ("full_post_samples","armor_samples","hp_drop_near_posts","wide_still_visible"):
            delta[name] = on[name]-off[name]
        group["pairs"][key[0]] = delta
        group["deltas"].update(delta)
        for label, metrics in (("active",on),("control",off)):
            group[label].update({k:metrics[k] for k in delta})
            group[label].update(strikes=int(metrics["strike_frame"] is not None),
                                confirmed_before_exit=int(metrics["kill_then_exit"]))
    if needed:
        raise ValueError("missing pairs: " + repr(sorted(needed)))
    return dict(settings=shared, switch=knob, results=summary)


def sweep(prefix, switch):
    for name in RETURNS:
        for suffix in ("", "-dark"):
            path = prefix.with_name(prefix.name + "-" + name.removeprefix("return-") + suffix)
            yield audited(path), audited(path.with_name(path.name + "-" + switch))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("run", type=Path)
    controls = p.add_mutually_exclusive_group()
    controls.add_argument("--control", type=Path)
    controls.add_argument("--series", choices=sorted(SWITCHES))
    args = p.parse_args()
    if args.series:
        print(json.dumps(aggregate(sweep(args.run, args.series)), sort_keys=True))
        return
    pair = audited(args.run)
    result = dict(fixture=pair[0]["fixture"], active=pair[1])
    if args.control:
        control = audited(args.control)
        result.update(control=control[1], delta=compare(pair,control))
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
