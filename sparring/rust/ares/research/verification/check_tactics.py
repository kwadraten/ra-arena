"""Paired, post-match audit for local stock-mechanic interventions.
Run after both seats finish. Example from the Ares directory, in Python 3.11+:
python -B research/verification/check_tactics.py --run ../../../runs/on --control ../../../runs/off
The input must be a matched pair with --record-economy on both seats, and the
only additional ablation must be rotation, shift, cadence, pursuit, motion-track, support-window (four tanks),
disengage, outnumbered, cover-exit, strike-exit, peel, fragments, mind, mind-follow, maintain-fire or spawn-control, depending on fixture.
The output separates forecast, submitted orders, observations, and end state.
Use --series with repeated --run/--control pairs of distinct standoff
fixtures for aggregate results from the same binary and intervention.
"""
import argparse
import json
import sys
from functools import lru_cache
from pathlib import Path
from impact import STEP, read
from interventions import fingerprint, load
from league import ROOT, sha
from mind_fixture import MIND_CASES
from rotation_fixture import FACTORY, LINES, POSTS, ROTATIONS, SCREENS
from v3_fixture import TARGET, V3_CASES


def deltas(values):
    return [[i*STEP, v] for i, v in enumerate(values) if i == 0 or v != values[i-1]]


def measure_launch(name, own, opp, log):
    code, x, count, defense = V3_CASES[name]
    key = (code, *TARGET)
    pads = {(x, y) for y in (76, 74, 78)[:count]}
    if (pads != {tuple(r[1:3]) for r in own[0]["launchers"] if r[0] == "V3"}
            or opp[1]["sites"].get(key, [0]*4)[3] != 100
            or (("NAFLAK", 39, 75) in opp[1]["sites"]) != (type(defense) is bool)):
        raise ValueError("missing V3 fixture or mismatched interception screen")
    orders = [[i*STEP, a[3], a[4], a[5]] for i, row in enumerate(own)
              for a in row["attacks"] if a[0] == "V3"]
    missiles = [row["units"].get("V3ROCKET", 0) for row in own]
    # Stock launch frequency is far lower than the observation interval.
    # A child first seen is evidence of a launch, never of a hit.
    appearances = sum(max(0, b-a) for a, b in zip([0]+missiles, missiles))
    health = [r["sites"][key][3] if key in r["sites"] else None for r in opp]
    return dict(commands=orders, observed_child_min=appearances,
                target_health=deltas(health), survivors=own[-1]["units"].get("V3", 0),
                powered_screen=deltas([("NAFLAK", 39, 75) in r["sites"]
                                       and r["output"] >= r["drain"] for r in opp]),
                presence_lost_after_damage=health[-1] is None
                and any(v is not None and v < 100 for v in health))


def controller_motion(own, code, targets, transfer):
    # Fixtures place the opponents on one side. Project motion onto the
    # line from their starting centroid to the initial caster position.
    # A retreat order, loss of an alias and actual displacement are distinct.
    x = sum(44-p for _, p, _ in targets)
    y = sum(76-q for _, _, q in targets)
    axis = x*x+y*y
    if not axis:
        raise ValueError("ambiguous controller deployment")
    previous = (44, 76)
    projections = {}
    for i, row in enumerate(own[1:], 1):
        holders = [c[1:3] for c in row["controllers"] if c[0] == code]
        if len(holders) != 1 or sq(previous, holders[0]) > 10:
            break
        previous = holders[0]
        projections[i] = (previous[0]-44)*x+(previous[1]-76)*y
    forward = next((i*STEP for i,d in projections.items() if d < 0 and d*d >= axis), None)
    retreat = None
    if transfer in projections and code != "YAPSYT":
        origin = projections[transfer]
        retreat = next((i*STEP for i,d in projections.items() if i > transfer
                        and d > origin and (d-origin)**2 >= axis), None)
    return dict(last_observed=max(projections, default=0)*STEP, first_forward=forward,
                first_transfer=transfer*STEP if transfer is not None else None,
                first_post_transfer_retreat=retreat)


def measure_control(name, own, opp, log):
    code, targets, _ = MIND_CASES[name]
    first = own[1]["controllers"]
    if len(first) != 1 or first[0][:4] != [code, 44, 76, 100]:
        raise ValueError("missing or damaged controller")
    subject = targets[0][0]
    if subject == "NACNST":
        site = tuple(targets[0])
        counts = lambda rows: [int(site in r["sites"]) for r in rows]
    else:
        counts = lambda rows: [r["units"].get(subject, 0) for r in rows]
    ours, theirs = counts(own), counts(opp)
    if ours[1] or theirs[1] != sum(c == subject for c, _, _ in targets):
        raise ValueError("missing or premature ownership change")
    # For these controlled setups no seat can produce the target type in
    # the measurement interval. Reject a contrary experiment.
    if any(q[1] == subject for r in own+opp for q in r["queues"]):
        raise ValueError("ambiguous production of a fixture subject")
    moves = {i: min(ours[i]-ours[i-1], theirs[i-1]-theirs[i]) for i in range(2, len(own))}
    verified = sum(v for v in moves.values() if v > 0)
    transfer = next((i for i,v in moves.items() if v > 0), None)
    estimates = [r.get("mind", {}).get("estimatedValue", 0) for r in log]
    held = [sum(c[5] for c in r["controllers"]) for r in own]
    orders = [[i*STEP, o[3]] for i, r in enumerate(own) for o in r["attacks"] if o[0] == code]
    manual = {at for at, unit in orders if unit == subject}
    choices = [i*STEP for i, r in enumerate(log) if "mind_follow" in r.get("skills", [])]
    receipt = [at for at in choices if at in manual]
    # An ownership gain in the interval after a manual order still
    # admits passive acquisition. At most one exposed unit can be
    # explained by the single controller's order in that interval.
    changes = dict(preceded_by_order=[], without_order=[], returned=[], lost_without_return=[])
    for i, gain in moves.items():
        at = i*STEP
        if gain > 0 and at-STEP in manual:
            changes["preceded_by_order"].append([at, 1])
            gain -= 1
        if gain > 0:
            changes["without_order"].append([at, gain])
        lost = max(0, ours[i-1]-ours[i])
        restored = min(lost, max(0, theirs[i]-theirs[i-1]))
        if restored:
            changes["returned"].append([at, restored])
        if lost > restored:
            changes["lost_without_return"].append([at, lost-restored])

    def snapshot(i):
        if not 0 <= i < len(own):
            return None
        def health(r, kind):
            return [u[4] for u in r.get("roster", []) if u[1] == kind]
        caster = [c[3] for c in own[i]["controllers"] if c[0] == code]
        guards = health(own[i], "MTNK")
        return dict(frame=i*STEP, controller_hp=caster, escorts=len(guards), escort_hp=sum(guards),
                    subject=ours[i], subject_hp=None if subject == "NACNST" else sum(health(own[i], subject)),
                    opposing=theirs[i], opposing_hp=None if subject == "NACNST" else sum(health(opp[i], subject)))
    return dict(subject=subject, orders=orders, opposing_count=deltas(theirs),
                ownership=changes, follow_candidates=choices, follow_receipts=receipt,
                at_512=snapshot(512//STEP), ending=snapshot(len(own)-1),
                own_count=deltas(ours), matched_transitions=verified,
                safe_capacity=first[0][4], observed_peak=max(ours), held_peak=max(held),
                motion=controller_motion(own, code, targets, transfer),
                reversible_peak=max(estimates), retained=ours[-1],
                final_controller=[c[:6] for c in own[-1]["controllers"] if c[0] == code],
                controller_hp=deltas([next((c[3] for c in r["controllers"] if c[0] == code), None)
                                      for r in own]))


def roster(x):
    rows = x.get("ledger", {}).get("roster", x.get("squads", {}).get("units", []))
    if (any(len(row) < 5 or not 0 <= row[4] <= 100 for row in rows)
            or len({row[0] for row in rows}) != len(rows)):
        raise ValueError("ambiguous roster")
    return {row[0]: row for row in rows}


def continuous(previous, now, actor):
    return (actor in now and now[actor][1] == previous[actor][1]
            and sum((now[actor][j]-previous[actor][j])**2 for j in (2, 3)) <= 9)


def follow_pair(log, i, pair):
    start = roster(log[i])
    squads = {m[0]:m[5] for m in log[i].get("squads", {}).get("units", [])}
    if (len(set(pair)) != 2 or not all(k in start and squads.get(k) for k in pair)
            or squads[pair[0]] != squads[pair[1]]):
        raise ValueError("handoff needs two members in one squad")
    before = [start[id][4] for id in pair]
    shifted = []
    same = {k for k in start if k not in pair and squads.get(k) == squads[pair[0]]}
    other_hit = set()
    previous = start
    for x in log[i+1:i+9]:
        now = roster(x)
        if any(not continuous(previous, now, k) for k in pair):
            break
        same = {k for k in same if continuous(previous, now, k)}
        other_hit.update(k for k in same if now[k][4] < previous[k][4])
        shifted.append([now[k][2:5] for k in pair])
        previous = now
    # An observed loss does not identify a specific attacker. A changed alias
    # or an ambiguous track ends the comparison rather than implying death.
    return dict(frame=i*STEP, tracks=pair, before=before, frames=len(shifted)*STEP,
                complete=len(shifted) == 8, other_members_hit=sorted(other_hit),
                hp_loss=[max([0]+[before[j]-v[j][2] for v in shifted]) for j in (0, 1)],
                both_moved=all(any(v[j][:2] != start[k][2:4] for v in shifted)
                               for j, k in enumerate(pair)),
                relief_only_hp_loss=len(shifted) == 8 and any(v[1][2] < before[1] for v in shifted)
                and all(v[0][2] >= before[0] for v in shifted))


def support_trace(log, own, opp, kind):
    # Only for the initial fourth MTNK in the four-on-two fixtures. The other
    # seat's positions are consulted offline. A request is neither fire nor a hit.
    previous = roster(log[1])
    ids = [k for k, r in previous.items() if r[1:4] == ["MTNK", 44, 78]]
    if len(ids) != 1:
        raise ValueError("missing or ambiguous reserve")
    actor, orders, distances = ids[0], [], []
    for i in range(1, min(len(log), 10)):
        now = roster(log[i])
        if not continuous(previous, now, actor):
            break
        row = now[actor]
        if (sum(r[1:4] == row[1:4] for r in now.values()) == 1
                and any(a[:3] == row[1:4] and a[3] == kind for a in own[i]["attacks"])):
            orders.append(i*STEP)
        distances.append(min(((row[2]-r[1])**2+(row[3]-r[2])**2
                              for r in opp[i]["runners"] if r[0] == kind), default=None))
        previous = now
    return dict(actor=actor, orders=orders, distance_squared=distances,
                requested=[i*STEP for i, row in enumerate(log) if "support_requested" in row.get("skills", [])],
                maintained=[i*STEP for i, row in enumerate(log) if "support_maintained" in row.get("skills", [])])


def micro_counts(plans, scenes):
    cadence = dict(order=0, aim=0, loss=0)
    for s in scenes:
        seen = set()
        for row in s.get("cadence", []):
            if (not isinstance(row, list) or not row or row[0] not in cadence
                    or len(row) != {"order": 3, "aim": 5, "loss": 4}[row[0]]
                    or any(type(n) is not int for n in row[1:])
                    or row[1] in seen or not 0 <= row[1] < 48
                    or row[0] != "order" and (not 0 <= row[2] < 48 or row[1] == row[2])):
                raise ValueError("invalid cadence record")
            ready = row[2] if row[0] == "order" else row[3]
            if not 1 <= ready <= 128 or row[0] == "aim" and not 1 <= row[-1] <= ready:
                raise ValueError("invalid cadence horizon")
            cadence[row[0]] += 1
            seen.add(row[1])
    pursuit = dict.fromkeys(("checked", "direct", "assists", "blocked", "reserve", "steps", "recalls"), 0)
    for p in plans:
        if "pursuit" not in p:
            continue
        v = p["pursuit"]
        stops = v.get("stops", [])
        if (any(type(v.get(k)) is not int or v[k] < 0 for k in pursuit)
                or v["checked"] < v["direct"] + v["assists"] + v["blocked"] + v["reserve"]
                or len(set(stops)) != len(stops) or v["recalls"] > len(stops)):
            raise ValueError("invalid pursuit counters")
        for k in pursuit:
            pursuit[k] += v[k]
    return cadence, pursuit


def matching_stats(log):
    rows = [r.get("matching") for r in log]
    if all(r is None for r in rows):
        return None
    if any(not isinstance(r, list) or len(r) != 5 or any(type(x) is not int or x < 0 for x in r)
           or r[2] > r[1] for r in rows):
        raise ValueError("malformed local correspondence counters")
    return [sum(q) for q in zip(*rows)]


def measure_rotation(name, own, opp, log):
    kind, dist, hp, target, n = ROTATIONS[name]
    def line(row, code):
        return [r for r in row["runners"] if r[0] == code]
    start = line(own[1], "MTNK")
    threats = line(opp[1], kind)
    if (len(start) != abs(n) or len(threats) != 1 + (n == 4)
            or not any(r[1:3] == [42, 76] and r[3] % 5 == 0 and abs(r[3]-hp*100/256) < 5 for r in start)
            or not any(r[1:3] == [42-dist, 76] and r[3] % 5 == 0 and abs(r[3]-target*100/256) < 5 for r in threats)):
        raise ValueError("missing starting positions or health")
    plans = [x.get("planning", {}) for x in log]
    scenes = [s for p in plans for s in p.get("scenes", [])]
    for s in scenes:
        # An implicit pair can reappear as a warm start, and a single path
        # can contain multiple pairs. Candidate and pair counts do not bound
        # each other.
        if (not 0 <= s["screened"] <= s["rotated"] or s["rotations"] < 0
                or not 0 <= s.get("keptContinuations", 0) <= s.get("continued", 0) <= s.get("reused", 0)):
            raise ValueError("bad search counters")
    selected, submitted, followed, retained = 0, 0, [], []
    for i, p in enumerate(plans):
        pairs, sent = p.get("pairs", []), p.get("pairedOrders", 0)
        preserved = p.get("pairedRetained", [])
        if (sent < 0 or sent + len(preserved) > len(pairs) or sum(s["rotated"] for s in p.get("scenes", [])) != len(pairs)
                or any(pair not in pairs for pair in preserved)
                or len({tuple(q) for q in preserved}) != len(preserved)
                or any(len(pair) != 2 for pair in pairs)
                or len({k for pair in pairs for k in pair}) != len(pairs)*2):
            raise ValueError("bad rotation accounting")
        selected += len(pairs)
        submitted += sent
        if sent + len(preserved) == len(pairs):
            followed.extend(follow_pair(log, i, pair) for pair in pairs if pair not in preserved)
        for pair in preserved:
            if i == 0:
                raise ValueError("retained pair has no prior decision")
            helper = pair[1]
            before, after = ([u for u in log[k]["ledger"]["roster"] if u[0] == helper]
                             for k in (i-1, i))
            if (len(before) != 1 or len(after) != 1 or before[0][1] != after[0][1]
                    or sq(before[0][2:4], after[0][2:4]) > 10
                    or not any(cmd[:3] == before[0][1:4] for cmd in own[i-1]["attacks"])
                    or any(cmd[:3] == after[0][1:4] for cmd in own[i]["attacks"])):
                raise ValueError("missing or reissued helper order")
            retained.append(follow_pair(log, i, pair))
    def result(rows, code):
        bodies = [line(r, code) for r in rows]
        if any(len(x) != r["units"].get(code, 0) for x, r in zip(bodies, rows)):
            raise ValueError("incomplete roster")
        hp = [sum(u[3] for u in row) for row in bodies]
        return dict(survivors=len(bodies[-1]), hp_percent_sum=hp[-1],
                    available_unit_frames=sum(map(len, bodies))*STEP,
                    hp_percent_frames=sum(hp)*STEP,
                    first_observed_loss=next((i*STEP for i in range(2, len(hp)) if hp[i] < hp[i-1]), None))
    cadence, pursuit = micro_counts(plans, scenes)
    return dict(candidates=sum(s["rotations"] for s in scenes), selected=selected,
                cadence=cadence, pursuit=pursuit,
                proposed_winners=sum(s.get("winner") == "rotation" for s in scenes),
                continued=sum(s.get("continued", 0) for s in scenes),
                kept_continuations=sum(s.get("keptContinuations", 0) for s in scenes),
                support=support_trace(log, own, opp, kind) if n == 4 else None,
                predicted=sum(s["screened"] for s in scenes), submitted=submitted, followed=followed,
                retained_pairs=retained, matching=matching_stats(log),
                own=result(own, "MTNK"), enemy=result(opp, kind))


@lru_cache(maxsize=1)
def verified_costs(expected):
    # Never follow an arbitrary path from a run. A different or missing
    # local rules file leaves only this optional metric unknown.
    path = ROOT / "ini" / "rulesmd.ini"
    if not expected or not path.is_file() or sha(path) != expected:
        return None
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
    try:
        from rules_model import parse
        slots = parse(path.read_bytes())[0]
    finally:
        sys.path.pop(0)
    out = {}
    for sides in SCREENS.values():
        for team in sides:
            for code, *_ in team:
                attrs = slots.get(code, {})
                fields = [attrs.get(k, "") for k in ("cost", "strength")]
                if all(n.isdecimal() and 0 < int(n) <= 100000 for n in fields):
                    out[code] = tuple(map(int, fields))
    return out


def remaining_value(line, prices):
    # Public health is rounded down to five points. A live 0% unit
    # still has at least one HP. Preserve the implied interval.
    if prices is None or any(row[0] not in prices for row in line):
        return None
    low = high = 0
    for code, _, _, pct in line:
        cost, full = prices[code]
        if type(pct) is not int or not 0 <= pct <= 100 or pct % 5:
            raise ValueError("invalid health bucket")
        lo = max(1, (full*pct+99)//100)
        hi = min(full, (full*(pct+5)+99)//100-1)
        if lo > hi:
            raise ValueError("empty health bucket")
        low += cost*lo//full
        high += (cost*hi+full-1)//full
    return [low, high]


def sq(a, b):
    return (a[0]-b[0])**2+(a[1]-b[1])**2


def tail_at_exit(event, own):
    # The last vehicle through the withdrawal lane is approximated by
    # the closest member to the threat at release. A new tracking number
    # is never a reason to count this member as dead or as a survivor.
    i = event["frame"] // STEP
    target = event["target"][1:3]
    team = [u for u in own[i]["roster"] if u[0] in event["members"]]
    if not team:
        return None
    u = min(team, key=lambda q: (sq(target, q[2:4]), q[4], q[0]))
    initial = u
    observed, receded = 0, None
    overshoot = []
    for k, side in enumerate(own[i+1:], 1):
        peers = [q for q in side["roster"] if q[0] == u[0] and q[1] == u[1]]
        if (len(peers) != 1 or sq(peers[0][2:4], u[2:4]) > 10 or peers[0][4] > u[4]+5):
            break
        observed = k*STEP
        u = peers[0]
        if sq(u[2:4], target) < sq(initial[2:4], target) and observed <= 64:
            overshoot.append(observed)
        if receded is None and sq(u[2:4], target) > sq(initial[2:4], target):
            receded = observed
    return dict(actor=initial[0], code=initial[1], hp_start=initial[4],
                hp_last=u[4], observed_frames=observed, first_recession=receded,
                initially_closer=overshoot, alive_128=observed >= 128 or None,
                alive_at_end=True if i+observed//STEP == len(own)-1 else None)


def follow_exit(event, own, log):
    # Reacquisition, urgent defense, and a premature return to a fight
    # are different hypotheses. Keep role, timing and location visible.
    i = event["frame"]//STEP
    threat = event["target"][1:3]
    actors = []
    for actor in dict.fromkeys([*event["members"], *event.get("deferred", [])]):
        known, engagements, retreats, gaps = [], [], [], []
        resumed = False
        nearby_alert = defending = False
        for j in range(i, min(i+9, len(own))):
            matches = [u for u in own[j]["roster"] if u[0] == actor]
            if len(matches) != 1:
                break
            u = matches[0]
            if known and (known[-1][1] != u[1] or sq(known[-1][2:4], u[2:4]) > 10
                          or u[4] > known[-1][4]+5):
                break
            known.append(u)
            if j == i:
                continue
            dt = (j-i)*STEP
            nearby_alert |= "column_protect_site" in log[j].get("skills", [])
            defending |= any(actor in q.get("defending", [])
                             for q in log[j].get("planning", {}).get("disengage", []))
            role = next((p[5] for p in log[j].get("fronts", {}).get("units", [])
                         if p[0] == actor), None)
            if role == "Withdraw":
                retreats.append(dt)
                resumed |= bool(gaps and max(gaps) < dt)
            if role is None:
                gaps.append(dt)
            for order in own[j]["attacks"]:
                if order[:3] != u[1:4]:
                    continue
                engagements.append(dict(after=dt, role=role, target=order[3],
                                        nearby_alert=nearby_alert, defending=defending,
                                        same_contact=order[3] == event["target"][0]
                                        and sq(order[4:6], threat) <= 4,
                                        distance_squared=sq(u[2:4], order[4:6])))
        if not known:
            continue
        momentum = [sq(q[2:4], threat) for q in known]
        reversal = next((k*STEP for k in range(2, len(momentum))
                         if momentum[k] < momentum[0] and max(momentum[:k]) > momentum[0]), None)
        actors.append(dict(actor=actor, tracked=(len(known)-1)*STEP,
                           reengaged=engagements, assigned=retreats, gaps=gaps,
                           resumed=resumed, moved_back_past_start=reversal))
    return dict(frame=event["frame"], actors=actors)


def target_orders(own, opp, log):
    # Match the acting side's submissions to a unique current origin.
    # Repeating an order is an observation. It is not proof of a delayed
    # shot, hit or kill. Attack data are counted only on an exact match.
    count, unresolved, repeated, during_withdraw = 0, 0, [], []
    last = {}
    for i, (side, rival, entry) in enumerate(zip(own, opp, log, strict=True)):
        unique = [o for o in rival["roster"] if o[1] == "SREF"]
        leaving = {u[0] for u in entry.get("fronts", {}).get("units", []) if u[5] == "Withdraw"}
        for cmd in side["attacks"]:
            if cmd[3] != "SREF":
                continue
            count += 1
            actors = [u for u in side["roster"] if u[1:4] == cmd[:3]]
            if len(actors) != 1 or len(unique) != 1 or unique[0][2:4] != cmd[4:6]:
                unresolved += 1
                continue
            actor = actors[0][0]
            if actor in leaving:
                during_withdraw.append([i*STEP, actor])
            if actor in last:
                j, x, y = last[actor]
                if j+1 == i and sq(cmd[4:6], (x, y)) <= 4:
                    repeated.append([i*STEP, actor])
            last[actor] = (i, *cmd[4:6])
    return dict(orders=count, unresolved=unresolved, repeated=repeated,
                during_withdraw=during_withdraw)


def emergence(own, opp, releases, posts):
    # Geometric test, not inferred enemy intent. Require movement of the
    # opposing vehicle after a submitted withdrawal, in that direction.
    # A moving infantry screen may keep up and still cover it.
    for e in releases:
        i = e["frame"]//STEP
        first = [u for u in opp[i]["roster"] if u[1] == "SREF"]
        if len(first) != 1 or first[0][2:4] != e["target"][1:3]:
            continue
        team = [u for u in own[i]["roster"] if u[0] in e["members"]]
        if not team:
            continue
        initial = first[0][2:4]
        bait = min(team, key=lambda u: sq(initial, u[2:4]))
        move, separate, farthest, last = None, None, 0, initial
        for k, rival in enumerate(opp[i:], i):
            contacts = [u for u in rival["roster"] if u[1] == "SREF"]
            if len(contacts) != 1 or sq(last, contacts[0][2:4]) > 10:
                break
            last = contacts[0][2:4]
            escort = [u[2:4] for u in rival["roster"] if u[1] in ("MTNK", "HTNK", "GGI", "E1")]
            escort.extend(q[1:3] for q in rival.get("assets", []) if tuple(q[:3]) in posts)
            gap = min((sq(last, u) for u in escort), default=None)
            if k == i and (gap is None or gap > 16):
                break
            if move is None and sq(initial, last) >= 9 and sq(last, bait[2:4]) < sq(initial, bait[2:4]):
                prior = [u for u in own[k]["roster"] if u[0] == bait[0] and u[1] == bait[1]]
                if len(prior) == 1 and sq(prior[0][2:4], initial) > sq(bait[2:4], initial):
                    move = k*STEP
            if move is not None and gap is not None:
                farthest = max(farthest, gap)
                if separate is None and gap >= 36:
                    separate = k*STEP
        if move is not None:
            return dict(release=e["frame"], move=move, six_cell_gap=separate, max_gap_squared=farthest)
    return None


def follow_strike(start, decisions, own, opp):
    # A visible alias disappearing is only a reason to stop pursuing.
    # Audit the other seat independently. Even a unique loss coincident
    # with this salvo cannot identify which actor got the final hit.
    frame = start["frame"]
    i = frame // STEP
    code, x, y = start["target"]
    members = set(start["members"])
    events = [e for e in decisions if e.get("originFrame") == frame and e["frame"] > frame
              and members.intersection(e.get("originMembers", e["members"]))]
    first_exit = next((r for r in events if r["mode"] == "disengage"), None)
    tracked = [e for e in events if e["mode"] in ("watch", "peel")]
    early = [e for e in tracked if e["mode"] == "peel"]
    if len(early) > 1 or any(e["frame"] < frame+2*STEP or e["peeling"] not in members for e in early):
        raise ValueError("invalid early retreat")
    full = (start["ordered"] == start["accepted"] and start["held"] + start["accepted"] > 0
            and start.get("retained", True))
    if first_exit and (not full or any(not e.get("retained", True) for e in tracked)
                       or first_exit["frame"] != frame+(len(tracked)+1)*STEP):
        raise ValueError("exit without a contiguous submitted strike")
    first_lost = None
    target = [[u[1:] for u in row["roster"] if u[1] == code] for row in opp[i:]]
    if (all(len(units) == seat["units"].get(code, 0) <= 1
            for seat, units in zip(opp[i:], target, strict=True))
            and target[0] and target[0][0][:3] == [code, x, y]):
        loss = next((k for k, roster in enumerate(target) if not roster), None)
        if loss is not None and not any(target[loss:]):
            first_lost = frame+loss*STEP
    exited = first_exit["frame"] if first_exit else None
    moved = []
    crossed, unresolved = [], []
    if first_exit and first_exit["accepted"]:
        j = exited // STEP
        # A longitudinal overshoot is a tracked actor crossing the plane
        # through the original target, normal to its initial approach.
        # A changed actor number leaves its trajectory unresolved.
        for actor in start["members"]:
            positions = [[u for u in side["roster"] if u[0] == actor] for side in own[i:j+1]]
            if any(len(q) != 1 for q in positions):
                unresolved.append(actor)
                continue
            path = [q[0] for q in positions]
            if any(a[1] != b[1] or sq(a[2:4], b[2:4]) > 10 or b[4] > a[4]+5
                   for a, b in zip(path, path[1:])):
                unresolved.append(actor)
                continue
            dx, dy = x-path[0][2], y-path[0][3]
            if any((u[2]-x)*dx+(u[3]-y)*dy > 0 for u in path[1:]):
                crossed.append(actor)
        _, x, y = first_exit["target"]
        for actor in first_exit["members"]:
            track = [[u for u in seat["roster"] if u[0] == actor] for seat in own[j:j+4]]
            if len(track) < 4 or any(len(v) != 1 for v in track):
                continue
            steps = [v[0] for v in track]
            if any(q[1] != p[1] or (q[2]-p[2])**2+(q[3]-p[3])**2 > 10
                   for p, q in zip(steps, steps[1:])):
                continue
            distance = [(u[2]-x)**2+(u[3]-y)**2 for u in steps]
            if distance[-1] > distance[0]:
                moved.append(actor)
    repeats = [(e["frame"], a[:3]) for e in tracked for a in own[e["frame"]//STEP]["attacks"]
               if a[3:6] == e["target"] and any(u[0] in members and u[1:4] == a[:3]
                                              for u in own[e["frame"]//STEP]["roster"])]
    return dict(frame=frame, complete_submission=full and start["accepted"] > 0,
                retained_only=full and start["accepted"] == 0, watches=len(tracked)-len(early),
                peels=[[e["frame"], e["peeling"], e["accepted"]] for e in early], repeated_orders=repeats,
                cover_sent=start.get("coverAccepted", 0), beyond_target=crossed, uncertain=unresolved,
                exit_frame=exited, exit_reason=first_exit["cause"] if first_exit else None,
                exit_orders=first_exit["accepted"] if first_exit else 0,
                opponent_loss_frame=first_lost, moved_away=moved,
                loss_before_exit=bool(first_lost and exited and first_lost <= exited))


def measure_exit_cover(own, log):
    rows = []
    for i, event in enumerate(log):
        for e in event.get("planning", {}).get("exitCover", []):
            ids = e["shooters"]
            group = e["members"]
            if (len(set(ids)) != len(ids) or len(set(group)) != len(group)
                    or not set(ids) < set(group) or not 1 <= len(ids) == e["ordered"] <= 3
                    or e["accepted"] not in (0, len(ids))
                    or e["limit"] != STEP or not 0 <= e["impact"] <= STEP+4
                    or min(e["withdrawLoss"], e["coverLoss"]) < 0):
                raise ValueError("invalid or partial covering fire")
            roles = {r[0]: r[5] for r in event.get("fronts", {}).get("units", [])}
            positions = roster(dict(ledger=own[i]))
            matched, resumed, unresolved = [], [], []
            for actor in ids:
                if roles.get(actor) != "Withdraw" or actor not in positions:
                    raise ValueError("cover used a non-withdrawing actor")
                unit = positions[actor]
                if (sum(u[1:4] == unit[1:4] for u in positions.values()) != 1
                        or i+1 == len(own)):
                    unresolved.append(actor)
                    continue
                sent = any(o[:3] == unit[1:4] and o[3:6] == e["target"] for o in own[i]["attacks"])
                if sent != bool(e["accepted"]):
                    raise ValueError("cover receipt did not match actual attack")
                if not sent:
                    continue
                matched.append(actor)
                nxt = roster(dict(ledger=own[i+1])).get(actor)
                if not nxt or nxt[1] != unit[1] or sq(nxt[2:4], unit[2:4]) > 16:
                    unresolved.append(actor)
                elif any(q[:4] == nxt[:4] and q[4] == "march" for q in own[i+1].get("travel", [])):
                    resumed.append(actor)
            rows.append(dict(frame=i*STEP, matched=matched, resumed=resumed,
                             unresolved=unresolved, **e))
    return rows


def measure_fire(own, log):
    """Distinguish a receipt from re-issuing an order at the same cell.

    Type + position is only a repeated *address*. It never proves target
    identity or shot attribution. An ambiguous infantry stack is unresolved.
    """
    held, aiming, eligible, selected, interrupted = [], [], 0, 0, 0
    attacks = repeats = repeat64 = unresolved = 0
    latest = {}
    for i, (seat, row) in enumerate(zip(own, log, strict=True)):
        plan = row.get("planning", {})
        now, origins = roster(dict(ledger=seat)), {}
        for actor, body in now.items():
            origins.setdefault(tuple(body[1:4]), []).append(actor)
        latest = {k: v for k, v in latest.items()
                  if k in now and now[k][1] == v[1] and i*STEP-v[0] < 512}
        active = {u[0] for u in seat.get("travel", [])}
        for actor in active:
            latest.pop(actor, None)
        for a in seat.get("attacks", []):
            attacks += 1
            ids = origins.get(tuple(a[:3]), [])
            if len(ids) != 1:
                unresolved += 1
                for k in ids:
                    latest.pop(k, None)
                continue
            actor = ids[0]
            active.add(actor)
            previous = latest.get(actor)
            if previous is not None and previous[2] == list(a[3:6]):
                dt = i*STEP - previous[0]
                repeats += int(0 < dt <= 128)
                repeat64 += int(dt == 64)
            latest[actor] = (i*STEP, a[0], list(a[3:6]))
        chosen = 0
        for scene in plan.get("scenes", []):
            k, n = scene.get("sustainedChosen", 0), scene.get("sustainedEligible", 0)
            if not 0 <= k <= n:
                raise ValueError("invalid continuing attack count")
            chosen += k
            eligible += n
        selected += chosen
        events = plan.get("fireHeld", [])
        stops = plan.get("fireInterrupted", 0)
        if not 0 <= len(events)+stops <= chosen or stops < 0:
            raise ValueError("invalid retained or interrupted attack")
        interrupted += stops
        actors = set()
        for e in plan.get("aimingHeld", []):
            k, age, aim = e["actor"], e["age"], e["target"]
            prev = latest.get(k)
            if (age != STEP or not i or k in actors or k in active or len(aim) != 3
                    or prev is not None and (prev[0] != i*STEP-age or prev[2] != aim)):
                raise ValueError("invalid retained first aim")
            actors.add(k)
            aiming.append(dict(frame=i*STEP, known_origin=prev is not None, **e))
        for e in events:
            k, age, aim = e["actor"], e["age"], e["target"]
            if (not STEP <= age <= min(i*STEP, 512-STEP) or age % STEP != 0
                    or not isinstance(aim, list) or len(aim) != 3
                    or e["reason"] not in ("closing", "damage", "entered", "reload")
                    or k in actors or k in active):
                raise ValueError("invalid held attack or simultaneous command")
            actors.add(k)
            prev = latest.get(k)
            if prev is not None and (prev[0] != i*STEP-age or prev[2][0] != aim[0]):
                raise ValueError("held attack has conflicting origin")
            held.append(dict(frame=i*STEP, known_origin=prev is not None, **e))
    return dict(attacks=attacks, repeated_address=repeats, repeated_64=repeat64,
                ambiguous_attackers=unresolved, candidates=eligible, selected=selected,
                interrupted=interrupted, retained=held, aiming=aiming)


def measure_screen(name, own, opp, log, prices=None):
    # Read both rosters only after the match. All in-game decisions had
    # access to public observations from the acting side alone.
    def rows(side, initial):
        selected = set(q[0] for q in initial)
        line = [[u[1:] for u in v["roster"] if u[1] in selected] for v in side]
        for roster_row, seat in zip(line, side, strict=True):
            for code in selected:
                if len([u for u in roster_row if u[0] == code]) != seat["units"].get(code, 0):
                    raise ValueError("incomplete screen roster")
        if (len(initial) != len(line[1]) or
                any(sum(p[:3] == [code, x, y] and p[3] % 5 == 0
                        and abs(p[3]-hp*100/256) < 5 for p in line[1]) != 1
                    for code, x, y, hp in initial)):
            raise ValueError("unexpected screen deployment")
        return line

    friends, enemies = SCREENS[name]
    if name in LINES and not any(tuple(row[:3]) == FACTORY[:3] for row in opp[1]["assets"]):
        raise ValueError("missing factory")
    posts = {p[:3] for p in POSTS.get(name, ())}
    if posts and not posts.issubset({tuple(u[:3]) for u in opp[1]["assets"]}):
        raise ValueError("missing fixed screen")
    a, b = rows(own, friends), rows(opp, enemies)
    plans = [x.get("planning", {}) for x in log]
    scenes = [s for p in plans for s in p.get("scenes", [])]
    cadence, pursuit = micro_counts(plans, scenes)
    decisions = []
    for i, p in enumerate(plans):
        for event in p.get("disengage", []):
            follow = event.get("originFrame") is not None and event["mode"] != "strike"
            risk = event.get("outnumbered")
            if risk is not None and (follow or event["mode"] not in ("hold","disengage")
                    or risk["threats"] < max(3, len(event["members"]))
                    or risk["enemyValue"]*2 < event["atRisk"] or risk["projected"]*5 < event["atRisk"]
                    or event["mode"] == "disengage" and (risk["hold"] or event.get("defending")
                                                          or risk.get("controller") or risk.get("contested")
                                                          or event["withdrawLoss"] >= event["loss"])):
                raise ValueError("invalid conventional threat or withdrawal")
            if (event["mode"] not in ("disengage", "focus", "hold", "strike", "watch", "peel")
                    or not 0 <= event["accepted"] <= event["ordered"] <= len(event["members"])
                    or len(set(event["members"])) != len(event["members"])
                    or event["ordered"] + event["held"] > len(event["members"])
                    or not 0 <= event.get("coverAccepted", 0) <= event.get("coverOrdered", 0)
                    or event.get("coverOrdered", 0) + event["held"] + event["ordered"] > len(event["members"])
                    or event.get("coverOrdered", 0) and event["mode"] != "strike"
                    or event.get("retained") and event["accepted"] != event["ordered"]
                    or event["mode"] in ("hold", "watch") and event["ordered"] != 0
                    or event["mode"] in ("watch", "peel") and not follow
                    or event["mode"] == "peel" and (event["ordered"] != 1 or event["held"] < 1
                        or event.get("peeling") not in event["members"] or event["cause"] != "exposed")):
                raise ValueError("bad standoff forecast or submission")
            if follow:
                if "originMembers" in event:
                    original = set(event["originMembers"])
                    group = set(event["members"])
                    held = set(event.get("deferred", []))
                    if (not original or len(original) != len(event["originMembers"])
                            or not held.issubset(original & group)
                            or event["ordered"] > len(group-held)
                            or not 0 <= event["recovered"] <= event["joined"] == len(group-original)
                            or (held or event["joined"]) and event["mode"] != "disengage"
                            or not any(e["frame"] == event["originFrame"] and e["mode"] == "strike"
                                       and original == set(e["members"]) for e in decisions)):
                        raise ValueError("invalid withdrawal roster")
                if (event["mode"] not in ("watch", "disengage", "peel")
                        or not event["originFrame"] < i*STEP <= event["deadline"]
                        or "kill" in event or event["mode"] in ("watch", "peel") and not event["targetVisible"]
                        or event["cause"] in ("lost", "ambiguous") and event["targetVisible"]
                        or not any(e["frame"] == event["originFrame"] and e["mode"] == "strike"
                                   and e["deadline"] == event["deadline"] and
                                   set(e["members"]).intersection(event.get("originMembers", event["members"]))
                                   for e in decisions)):
                    raise ValueError("unmatched strike continuation")
            elif (not 0 <= event["fragmentLoss"] <= event["loss"]
                  or not 0 <= event["beforeFirst"] <= event["loss"]
                  or event["kill"] is not None and
                  (event["first"] is None or not 0 <= event["first"] <= event["kill"] <= 128)):
                raise ValueError("bad standoff projection")
            if event["mode"] == "strike" and (
                    event["originFrame"] != i*STEP or not i*STEP < event["deadline"] <= i*STEP+128
                    or event["kill"] is None or event["scores"][1] is None
                    or event["scores"][1] <= max(event["scores"][0], event["scores"][2])):
                raise ValueError("invalid strike branch")
            decisions.append(dict(frame=i*STEP, **event))

    def result(series):
        hp = [sum(u[3] for u in q) for q in series]
        return dict(survivors=len(series[-1]), hp_percent_sum=hp[-1],
                    remaining_value=remaining_value(series[-1], prices),
                    starting_value=remaining_value(series[1], prices),
                    available_unit_frames=sum(map(len, series))*STEP,
                    hp_percent_frames=sum(hp)*STEP,
                    first_loss=next((i*STEP for i in range(2, len(hp)) if hp[i] < hp[i-1]), None))

    def range_squared(i):
        return min(((u[1]-v[1])**2+(u[2]-v[2])**2 for u in a[i]
                    for v in b[i] if v[0] == "SREF"), default=None)

    exits = [e for e in decisions if e["mode"] == "disengage" and e["accepted"]]
    factory = None
    if name in LINES:
        # A same-cell repeat is only a proxy. Compare the actual production
        # building on its owner's public asset ledger, counting repairs too.
        life = [next((a[3] for a in r.get("assets", []) if tuple(a[:3]) == FACTORY[:3]), None)
                for r in opp]
        factory = dict(health=deltas(life),
                       absent=next((k*STEP for k, hp in enumerate(life) if k > 1 and hp is None), None),
                       attacks=sum(tuple(a[3:6]) == FACTORY[:3] for r in own for a in r["attacks"]))
    return dict(decisions=decisions, exit_cover=measure_exit_cover(own,log),
                factory=factory,
                fire=measure_fire(own, log),
                matching=matching_stats(log), exit_tracks=[follow_exit(e, own, log) for e in exits],
                tail=[tail_at_exit(e, own) for e in exits],
                emerged=emergence(own, opp, exits, posts),
                target_orders=target_orders(own, opp, log),
                strikes=[follow_strike(e, decisions, own, opp)
                         for e in decisions if e["mode"] == "strike"],
                projected_fragments=sum(s.get("fragmentHits", 0) for s in scenes),
                withdrawal_frames=[e["frame"] for e in decisions
                                   if e["mode"] == "disengage" and e["accepted"]],
                focus_frames=[e["frame"] for e in decisions if e["mode"] == "focus" and e["accepted"]],
                continuation_frames=[i*STEP for i, x in enumerate(log)
                                     if "column_breakoff_held" in x.get("skills", [])],
                prism_orders=[i*STEP for i, x in enumerate(own) if any(u[3] == "SREF" for u in x["attacks"])],
                distance_squared=[range_squared(i) for i in range(1, min(14, len(a)))],
                pursuit=pursuit, cadence=cadence, own=result(a), enemy=result(b),
                prism=result([[u for u in q if u[0] == "SREF"] for q in b]))


def family(name):
    if name in MIND_CASES:
        return "mind", [], measure_control
    if name in SCREENS:
        return "disengage", [], measure_screen
    if name in ROTATIONS:
        return "rotation", [], measure_rotation
    if name in V3_CASES:
        return "spawn-control", ["fronts", "economy"], measure_launch
    raise ValueError("unsupported tactical setup")


def audited(path):
    inputs, trials = load(path)
    name = inputs["fixture"]
    _, _, measure = family(name)
    output = []
    for index, own in enumerate(trials):
        base = path / f"{index:04d}"
        if (len(own) < 4 or inputs["tasks"][index][3] != "script"
                or inputs["shroud"] and measure is not measure_screen
                or len(own)*STEP != inputs["max_frames"]):
            raise ValueError("expected complete two-seat scripted intervention, shroud allowed only on screen fixtures")
        opp = read(base / "script.jsonl")
        if len(own) != len(opp):
            raise ValueError("seat mismatch")
        with (base / "ares.jsonl").open(encoding="utf8") as f:
            log = list(map(json.loads, f))
        if measure is measure_screen:
            costs = verified_costs(fingerprint(inputs)["sha256"].get("rulesmd.ini"))
            output.append(measure(name, own, opp, log, costs))
        else:
            output.append(measure(name, own, opp, log))
    return inputs, output


def factory_comparison(x, y):
    """Paired owner observations. A sale or handover is not a confirmed kill."""
    a, b = (v["health"][-1][1] for v in (x, y))
    return dict(fewer_attacks=y["attacks"]-x["attacks"], same_health=x["health"] == y["health"],
                active_absent=x["absent"], control_absent=y["absent"],
                hp_difference=a-b if a is not None and b is not None else None)


def compare(a, b):
    left, on = a
    right, off = b
    switch, baseline, _ = family(left["fixture"])
    if switch == "mind" and right["ablate"] in (["mind-follow"], ["outnumbered", "mind-follow"]):
        baseline, switch = right["ablate"][:-1], "mind-follow"
    if switch == "disengage" and right["ablate"] in (["fragments"], ["pursuit"], ["strike-exit"], ["motion-track"], ["peel"], ["outnumbered"], ["cover-exit"], ["maintain-fire"]):
        switch = right["ablate"][0]
    if switch == "rotation":
        if right["ablate"] in (["shift"], ["cadence"], ["pursuit"], ["motion-track"]):
            switch = right["ablate"][0]
        elif right["ablate"] == ["support-window"] and ROTATIONS[left["fixture"]][-1] == 4:
            switch = "support-window"
    if (fingerprint(left) != fingerprint(right) or left["ablate"] != baseline
            or right["ablate"] != [*baseline, switch] or len(on) != len(off)):
        raise ValueError("unmatched intervention inputs")
    if switch == "rotation" and any(s["candidates"] or s["submitted"] or s["selected"]
                                    or s["proposed_winners"] for s in off):
        raise ValueError("rotation survived ablation")
    if switch == "mind-follow" and any(s["follow_candidates"] or s["follow_receipts"] for s in off):
        raise ValueError("follow-up capture survived ablation")
    if switch == "shift" and any(s["continued"] or s["kept_continuations"] for s in off):
        raise ValueError("shift survived ablation")
    if switch in ("pursuit", "cadence") and any(any(s[switch].values()) for s in off):
        raise ValueError(f"{switch} survived ablation")
    if switch == "motion-track" and (
            any(s["matching"] is None for s in on+off) or any(any(s["matching"]) for s in off)):
        raise ValueError("missing motion diagnostics or motion survived ablation")
    if switch == "disengage" and any(s["decisions"] or s["continuation_frames"] for s in off):
        raise ValueError("disengage survived ablation")
    if switch in ("disengage", "cover-exit") and any(s["exit_cover"] for s in off):
        raise ValueError("covering fire survived ablation")
    if switch == "maintain-fire" and any(any(s["fire"][k] for k in
            ("candidates", "selected", "retained", "interrupted", "aiming")) for s in off):
        raise ValueError("sustained attack survived ablation")
    if switch == "strike-exit" and any(s["strikes"] or any(
            e.get("originFrame") is not None for e in s["decisions"]) for s in off):
        raise ValueError("strike-exit survived ablation")
    if switch == "peel" and any(e["mode"] == "peel" for s in off for e in s["decisions"]):
        raise ValueError("peel survived ablation")
    if switch == "outnumbered" and any(e.get("outnumbered") for s in off for e in s["decisions"]):
        raise ValueError("conventional exit survived ablation")
    if switch == "fragments" and any(s["projected_fragments"] or
                                     any(e.get("fragmentLoss") for e in s["decisions"]) for s in off):
        raise ValueError("fragments survived ablation")
    if switch == "support-window" and any(s["support"]["maintained"] for s in off):
        raise ValueError("support continuity survived ablation")
    def matched(x, y):
        trial = dict(active=x, control=y)
        if switch == "mind-follow":
            trial["no_submission"] = not x["follow_receipts"]
        if switch == "maintain-fire":
            trial["no_retention"] = not x["fire"]["retained"] and not x["fire"]["aiming"]
            trial["fewer_attacks"] = y["fire"]["attacks"] - x["fire"]["attacks"]
            trial["fewer_repeats"] = y["fire"]["repeated_address"] - x["fire"]["repeated_address"]
            if x["factory"] is not None and y["factory"] is not None:
                trial["factory_comparison"] = factory_comparison(x["factory"], y["factory"])
        if switch == "cover-exit":
            trial["no_submission"] = not any(e["accepted"] for e in x["exit_cover"])
        if switch == "pursuit":
            trial["no_restriction"] = not any(x["pursuit"][k] for k in ("blocked", "reserve", "steps", "recalls"))
        if switch == "cadence":
            trial["no_hypotheses"] = not any(x["cadence"].values())
        if switch == "peel":
            trial["no_submission"] = not any(e["mode"] == "peel" and e["accepted"] for e in x["decisions"])
        if switch == "outnumbered":
            trial["no_submission"] = not any(e.get("outnumbered") and e["mode"] == "disengage"
                                              and e["accepted"] for e in x["decisions"])
        if switch in ("disengage", "strike-exit"):
            trial["no_submission"] = not any(e["complete_submission"] for e in x["strikes"])
            trial["retained_only"] = any(e["retained_only"] for e in x["strikes"])
            if switch == "disengage":
                trial["no_submission"] &= not x["withdrawal_frames"] and not x["focus_frames"]
        if left["fixture"] in SCREENS:
            ally, enemy = (x[k]["remaining_value"] for k in ("own", "enemy"))
            base, rival = (y[k]["remaining_value"] for k in ("own", "enemy"))
            if None not in (ally, enemy, base, rival):
                trial["change_in_remaining_field_value"] = [
                    ally[0] - enemy[1] - base[1] + rival[0],
                    ally[1] - enemy[0] - base[0] + rival[1]]
        if switch == "rotation":
            # A rotation proposal can displace a different search path or
            # consume part of the budget without a single paired order.
            changed = x["own"] != y["own"] or x["enemy"] != y["enemy"]
            trial["changed_without_handoff"] = changed and not x["submitted"] and not x["retained_pairs"]
        return trial
    return dict(fixture=left["fixture"], ablation=switch, trials=[
        matched(x, y) for x, y in zip(on, off, strict=True)])


def field_changes(rows):
    def change(side, k):
        return sum(r["active"][side][k] - r["control"][side][k] for r in rows)
    bounds = [r.get("change_in_remaining_field_value") for r in rows]
    known = [v for v in bounds if v is not None]
    positive = sum(v[0] > 0 for v in known)
    negative = sum(v[1] < 0 for v in known)
    return dict(trials=len(rows), own=change("own", "survivors"), hp=change("own", "hp_percent_sum"),
                rivals=change("enemy", "survivors"), prisms=change("prism", "survivors"),
                positive=positive, negative=negative, uncertain=len(known)-positive-negative,
                unknown=len(rows)-len(known),
                value=[sum(v[i] for v in known) for i in range(2)] if rows and len(rows) == len(known) else None)


def screen_series(pairs):
    """Aggregate matched scenarios. Keep inactive fixtures in the denominator."""
    setup, names, rows, factories = None, [], [], []
    for on, off in pairs:
        result = compare(on, off)
        config = fingerprint(on[0])
        name = config.pop("fixture")
        config["sha256"].pop("fixture.map", None)
        config["ablation"] = result["ablation"]
        if name not in SCREENS or name in names or not result["trials"] or setup is not None and config != setup:
            raise ValueError("inconsistent or duplicated screen series")
        setup = config
        names.append(name)
        rows.extend(result["trials"])
        factories.extend(dict(fixture=name, trial=i, **r["factory_comparison"])
                         for i, r in enumerate(result["trials"]) if "factory_comparison" in r)
    if not setup:
        raise ValueError("empty screen series")
    launches = [r for r in rows if any(s["complete_submission"] or s["retained_only"]
                                       for s in r["active"]["strikes"])]
    early = [r for r in rows if any(s["mode"] == "peel" and s["accepted"]
                                    for s in r["active"]["decisions"])]
    covered = [r for r in rows if any(s["accepted"] for s in r["active"].get("exit_cover", []))]
    retaining = [r for r in rows if r["active"].get("fire", {}).get("retained", [])]
    conventional = [r for r in rows if any(s.get("outnumbered") and s["mode"] == "disengage"
                                             and s["accepted"] for s in r["active"]["decisions"])]

    def counts(side):
        samples = [r[side] for r in rows]
        follow = [s for x in samples for s in x["strikes"]]
        screens = [s for x in samples for s in x.get("exit_cover", [])]
        fire = [x["fire"] for x in samples if "fire" in x]
        retained = [e for item in fire for e in item["retained"]]
        release = [a for x in samples for e in x["exit_tracks"] for a in e["actors"]]
        first = [a["reengaged"][0] for a in release if a["reengaged"]]
        return dict(opened=len(follow), retained_only=sum(s["retained_only"] for s in follow),
                    fire={k: sum(sample[k] for sample in fire) for k in
                          ("attacks", "repeated_address", "repeated_64", "candidates", "selected",
                           "interrupted", "ambiguous_attackers")},
                    held_orders=len(retained), held_traced=sum(e["known_origin"] for e in retained),
                    aiming_held=sum(len(item["aiming"]) for item in fire),
                    covering_orders=sum(s["accepted"] for s in screens),
                    next_marches=sum(len(s["resumed"]) for s in screens),
                    uncertain_marches=sum(len(s["unresolved"]) for s in screens),
                    submitted=sum(s["complete_submission"] for s in follow),
                    confirmed_loss_by_exit=sum(s["loss_before_exit"] for s in follow),
                    untracked=sum(len(s["uncertain"]) for s in follow),
                    crossed=sum(len(s["beyond_target"]) for s in follow),
                    repeated=sum(len(x["target_orders"]["repeated"]) for x in samples),
                    unresolved=sum(x["target_orders"]["unresolved"] for x in samples),
                    prism_orders=sum(x["target_orders"]["orders"] for x in samples),
                    withdrawal_conflicts=sum(f["role"] == "Withdraw" for a in release for f in a["reengaged"]),
                    exit_tracks=len(release), followed_128=sum(a["tracked"] == 128 for a in release),
                    resumed=sum(a["resumed"] for a in release),
                    reengaged={n: dict(total=sum(q["after"] <= n for q in first),
                                       defending=sum(q["after"] <= n and q["defending"] for q in first),
                                       nearby_alert=sum(q["after"] <= n and q["nearby_alert"] for q in first),
                                       observed=sum(a["tracked"] >= n for a in release),
                                       unresolved=sum(a["tracked"] < n and not a["reengaged"] for a in release))
                               for n in (16, 32, 64, 128)})

    return dict(ablation=setup["ablation"], fixtures=names, sha256=setup["sha256"],
                factories=factories,
                active=counts("active"), control=counts("control"), all_trials=field_changes(rows),
                sustained_trials=field_changes(retaining),
                strike_trials=field_changes(launches), peel_trials=field_changes(early),
                cover_trials=field_changes(covered), conventional_trials=field_changes(conventional))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, required=True, action="append")
    parser.add_argument("--control", type=Path, required=True, action="append")
    parser.add_argument("--series", action="store_true")
    args = parser.parse_args()
    if len(args.run) != len(args.control) or len(args.run) != 1 and not args.series:
        parser.error("one control per run required, use --series for multiple pairs")
    if args.series:
        print(json.dumps(screen_series((audited(a), audited(b))
                                       for a, b in zip(args.run, args.control, strict=True))))
    else:
        print(json.dumps(compare(audited(args.run[0]), audited(args.control[0]))))
