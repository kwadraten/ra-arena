"""Compare two stock or two campaign fixture runs with --record-economy.

python -B research/verification/check_campaign.py --run ../../../runs/ares-campaign-a --control ../../../runs/ares-campaign-a-off
Only the selected campaign switch may differ. Stock runs use the tested player's seat.
Synthetic script runs also report defender-side effects after the match.
Observed counts are seat snapshots. Unit disappearance, assignments, movement
orders and map control estimates are deliberately reported as different measures.
"""
from argparse import ArgumentParser
from collections import Counter
import json
from pathlib import Path

from campaign_effects import measured
from campaign_fixture import CAMPAIGNS, delay, deployment
from impact import STEP, LIMIT, VALID
from interventions import fingerprint, metadata
from league import sha, verdict, write

ARMOR = {"HTNK", "MTNK", "LTNK", "TTNK", "TNKD", "MGTK", "APOC"}
TASK = ("map", "side", "enemy_side", "opponent", "seed", "swap", "planner", "free", "style")


SWITCHES = ("campaign-search", "campaign-pressure", "steady-posts", "campaign-follow", "campaign-gains")


def compare_inputs(a, b, switch=SWITCHES[0]):
    if (a["fixture"] not in (None, *CAMPAIGNS) or a["interval"] != STEP or not a["record_economy"]
            or not a["judge_revision"] or not a["tasks"]
            or switch not in SWITCHES or switch in a["ablate"] or "campaign-search" in a["ablate"]
            or switch == "campaign-follow" and "campaign-pressure" in a["ablate"]
            or b["ablate"] != a["ablate"] + [switch]
            or fingerprint(a) != fingerprint(b)):
        raise ValueError(f"expected matching league runs differing only by --ablate {switch}")


def load(folder):
    inputs = metadata(folder / "inputs.json")
    summary = metadata(folder / "summary.json")
    results = summary["rows"]
    expected = fingerprint(inputs)["sha256"]
    if expected.get("ares-bot.exe") != sha(folder / "ares-bot.exe"):
        raise ValueError("altered executable")
    if inputs["fixture"]:
        if (inputs["fixture"] not in CAMPAIGNS
                or summary["summary"] != {"intervention": inputs["fixture"], "valid": len(results)}
                or expected.get("fixture.map") != sha(folder / "fixture.map")
                or any(r["intervention"] != inputs["fixture"] for r in results)):
            raise ValueError("unverified campaign intervention")
    if len(results) != len(inputs["tasks"]):
        raise ValueError("unpaired task count")
    for i, row in enumerate(results):
        result = metadata(folder / f"{i:04d}" / "match" / "results.jsonl")
        if (row["index"] != i or [row[key] for key in TASK] != inputs["tasks"][i]
                or row["outcome"] not in VALID or row["hash"] != result["stateHash"]
                or not result["frames"] or result["frames"][0] != row["frames"]
                or verdict(result, row["opponent"]) != row["outcome"]):
            raise ValueError(f"invalid result {i}")
    return inputs, results


def stream(path):
    if path.stat().st_size > 256 * 1024 * 1024:
        raise ValueError("seat log limit")
    with path.open(encoding="utf8") as f:
        for index, line in enumerate(f):
            if index >= LIMIT or len(line) > 1024 * 1024:
                raise ValueError("snapshot limit")
            yield json.loads(line)


def near(p, q, radius):
    return (p[0]-q[0])**2 + (p[1]-q[1])**2 <= radius**2


def verify_opening(seat, fixture, frame):
    troops, buildings = deployment(fixture)
    actors = sorted([code, x, y, 100] for owner, code, x, y in troops
                    if not owner and code in ARMOR and not delay(fixture, (owner, code, x, y)))
    if frame == STEP:
        mine = sorted(row[1:5] for row in seat["roster"] if row[1] in ARMOR)
        if actors != mine:
            raise ValueError("missing or changed campaign force")
    if frame == 2*STEP and fixture.startswith("campaign-spare"):
        sites = {tuple(r[:3]) for r in seat["assets"]}
        expected = {(name, x, y) for owner, name, x, y in buildings if not owner}
        if (not expected | {("GACNST", 55, 80)} <= sites or seat["units"].get("CMIN") != 3):
            raise ValueError("missing second yard or initial economy")


def verify_resistance(resistance):
    move = resistance.get("movement")
    if move is None:
        return
    if (any(type(value) is not int or value < 0 for value in move.values())
            or min(300000, move["local"] + move["returning"]) != resistance["mobile"]
            or move["fromMemory"] > move["local"] + move["returning"]):
        raise ValueError("inconsistent mobile defense")
    duration = min(720, resistance["travel"]) + min(960, resistance["siege"]) // 2
    credited = max(0, duration - move["delivery"]) * resistance["output900"] * 3 // 4500
    if credited != resistance["reinforcements"]:
        raise ValueError("inconsistent delivery exposure")


def summarize(rows, horizon, fixture=None, through=None):
    # A victory can end one side of the comparison earlier. Keep the
    # last observed decision common to both runs as well as the true end.
    if through is None:
        through = horizon
    if not 0 < through <= horizon:
        raise ValueError("invalid comparison window")
    shared_frame = (through - 1) // STEP * STEP
    shared = None
    start, prior, previous = None, None, None
    at, issued, contacts, engaged, positions = [], [], [], [], set()
    active, direct = [], []
    stage, posts, advancing = None, {}, {}
    marks, skills, events, sectors = Counter(), Counter(), Counter(), Counter()
    required, times = [], []
    peak_opposition = None
    count = 0
    for i, row in enumerate(rows):
        now = row["frame"]
        seat = row["ledger"]
        if now != i * STEP or seat["schema"] != 1:
            raise ValueError("missing or reordered decisions")
        if fixture and now in (STEP, 2*STEP):
            verify_opening(seat, fixture, now)
        front = row.get("fronts", {})
        if start is None:
            start = {"assets": seat["assets"], "units": seat["units"], "cash": seat["balance"],
                     "objective": front.get("objective"),
                     "roster": sorted(r[1:] for r in seat["roster"])}
        aim = start["objective"]
        own = [unit for unit in seat["roster"] if unit[1] in ARMOR]
        observed = sum(seat["units"].get(k, 0) for k in ARMOR)
        if len(own) != observed:
            raise ValueError("incomplete armor roster")
        inside = [u for u in own if aim and near(u[2:4], aim, 24)]
        marks["ticks_near_initial_objective"] += bool(inside)
        marks["ticks_five_tanks_near"] += len(inside) >= 5
        marks["peak_count"] = max(marks["peak_count"], observed)
        if previous is not None:
            marks["net_negative_count_steps"] += max(previous-observed, 0)
        previous = observed
        bases = [u[1:3] for u in seat["assets"] if u[0] in ("GACNST", "NACNST", "YACNST")]
        if now == shared_frame:
            shared = dict(frame=now, balance=seat["balance"], yards=len(bases),
                          armor=len(own), health=sum(u[4] for u in own if type(u[4]) is int))
        marks["two_yard_ticks"] += len(bases) >= 2
        marks["peak_yards"] = max(marks["peak_yards"], len(bases))
        marks["ticks_armor_near_yard"] += any(near(r[2:4], p, 10) for r in own for p in bases)
        withdraw = [r for r in front.get("units", []) if r[1] in ARMOR and r[5] == "Withdraw"]
        marks["armor_route_orders"] += sum(bool(r[10]) for r in front.get("units", []) if r[1] in ARMOR)
        marks["withdrawal_ticks"] += bool(withdraw)
        marks["withdrawal_order_ticks"] += any(r[10] for r in withdraw)
        kept = front.get("kept", (0, 0))
        marks["held_slots"] += kept[0]
        marks["progressing_slots"] += kept[1]
        current = {(r[0], r[1]): r for r in front.get("units", [])
                   if r[1] in ARMOR and r[5] in ("Rally", "Cover", "Patrol", "Blockade")}
        for name, r in current.items():
            if name not in posts:
                continue
            old = posts[name]
            marks["tracked_posts"] += 1
            marks["post_orders"] += bool(r[10])
            marks["post_changes"] += r[5:7] != old[5:7]
            marks["post_changes_over_16"] += not near(r[7:9], old[7:9], 16)
            if (old[9] and r[9] and r[5:7] == old[5:7]
                    and near(old[7:9], r[7:9], 2)):
                occupied = near(r[2:4], old[9], 1)
                shifted = not near(r[9], old[9], 2)
                marks["held_post_changes"] += occupied and shifted
        posts = current
        times.append(row["micros"])
        skills.update(name for name in row["skills"] if name.startswith(("campaign_", "column_breakoff", "column_regroup", "column_home_")))
        o = row.get("operation")
        team = {(r[0], r[1]): r for r in front.get("units", []) if r[1] in ARMOR and r[5] == "Advance"}
        if o and o["active"] and "campaign_sustain" in row["skills"]:
            marks["sustained_turns"] += 1
            marks["advancing_armor"] += len(team)
            for name, u in current.items():
                if (name in advancing and u[5] == "Rally"
                        and near(advancing[name][7:9], o["objective"], 18)
                        and not near(u[2:4], u[7:9], 16)
                        and sum(near(u[2:4], v[2:4], 12) for v in team.values()) >= 2):
                    marks["near_main_reassigned"] += 1
        advancing = team
        sent_main = [r for r in team.values() if r[10]]
        moves = (":attack_march:", ":march:", ":attack_march_path:", ":march_path:")
        submitted = bool(sent_main and any(m in q for q in row["requests"] for m in moves))
        if any(r[5] == "Advance" and r[1:4] == attack[:3] and near(r[7:9], attack[4:6], 22)
               for attack in seat.get("attacks", []) for r in front.get("units", [])):
            direct.append(now)
        if submitted and not prior:
            issued.append(now)
        prior = submitted
        if o:
            if not isinstance(o.get("allocation"), list) or len(o["allocation"]) != 4:
                raise ValueError("incomplete campaign allocation")
            prospective = o.get("escortOption", False)
            delayed = o.get("escortDelayed", False)
            if (type(prospective) is not bool or type(delayed) is not bool
                    or prospective and (not o["active"] or not o["escort"] or o["committed"]
                                        or o.get("screened") or o["nearby"] or o["pause"])
                    or delayed and (not prospective or not o["assault"] or o["allocation"][1]
                                    or not isinstance(o.get("later"), list)
                                    or len(o["later"]) != 4 or o["later"][1] != 1)):
                raise ValueError("future escort confused with a staffed detachment")
            marks["escort_options"] += prospective
            marks["escort_delayed_ticks"] += delayed
            if (not 0 <= o["nodes"] <= (324 if prospective else 306) or not 1 <= o["required"] <= 128
                    or sum(o["allocation"]) != min(o["available"], 512)
                    or any(v < 0 for v in o["allocation"])
                    or o["assault"] and (o["blocked"] or o["pause"])):
                raise ValueError(f"invalid campaign at {now}")
            if o.get("event"):
                events[o["event"]] += 1
            resistance = o.get("resistance", {})
            verify_resistance(resistance)
            if "impact" in resistance:
                window = resistance["impact"]
                if (set(window) != {"deployed", "observed", "lost"}
                        or any(type(x) is not int or x < 0 for x in window.values())
                        or window["observed"] > window["deployed"]):
                    raise ValueError("invalid local attrition")
                capacity = resistance.get("capacityChange", {"sites": 0, "major": 0, "replacement": 0})
                if (set(capacity) != {"sites", "major", "replacement"}
                        or any(type(x) is not int or x < 0 for x in capacity.values())
                        or not capacity["major"] <= capacity["sites"] <= 24):
                    raise ValueError("unverified observed production loss")
                marks["capacity_observed_ticks"] += capacity["major"] > 0
                marks["capacity_peak_replacement"] = max(marks["capacity_peak_replacement"],
                                                         capacity["replacement"])
                if o.get("event") in ("repulsed", "consolidate"):
                    if not window["deployed"] or 3 * window["lost"] < window["deployed"]:
                        raise ValueError("claimed failed assault without local losses")
                    if o["event"] == "consolidate":
                        if (not capacity["major"] or capacity["replacement"] < window["lost"]
                                or not o["pause"] or not o.get("retreat")):
                            raise ValueError("consolidation needs a verified capacity loss and a break")
                        marks["confirmed_consolidations"] += 1
                    else:
                        marks["confirmed_shortfalls"] += 1
                marks["loss_comparison_ticks"] += window["observed"] > 0
                marks["peak_local_loss"] = max(marks["peak_local_loss"], window["lost"])
            if "movement" in resistance:
                move = resistance["movement"]
                marks["distant_factory_ticks"] += 0 < move["delivery"] < 1000000
                marks["other_front_ticks"] += move["onOtherFront"] > 0
                marks["disconnected_ticks"] += move["disconnected"] > 0
                if peak_opposition is None or o["required"] > peak_opposition["required"]:
                    peak_opposition = dict(frame=now, goal=o["objective"], required=o["required"],
                                           available=o["available"], resistance=resistance)
            pressure = o.get("pressure")
            if pressure:
                marks["pressure_options"] += 1
                team = [r for r in front.get("units", []) if r[1] in ARMOR and r[5] == "Blockade"
                        and r[7:9] == pressure["step"]]
                here = [r for r in team if near(r[2:4], pressure["step"], 8)]
                at_goal = [r for r in team if near(r[2:4], pressure["goal"], 9)]
                shots = [hit for hit in seat.get("attacks", []) if near(hit[4:6], pressure["goal"], 5)
                         and any(r[1:4] == hit[:3] for r in team)]
                marks["pressure_assigned"] += bool(team)
                marks["pressure_order_ticks"] += any(r[10] for r in team)
                marks["pressure_reached_ticks"] += len(here) >= 3
                marks["pressure_destination_ticks"] += len(at_goal) >= 3
                marks["pressure_fire_ticks"] += bool(shots)
                marks["pressure_held_ticks"] += len(here) >= 3 and pressure["held"] >= 64
            required.append(o["required"])
            marks["assault_allowed_ticks"] += o["assault"]
            marks["attempt_active_ticks"] += o["active"]
            if o["active"]:
                active.append(now)
            post = o.get("staging")
            if stage and post:
                marks["camp_shifts"] += post != stage
                marks["camp_shifts_over_24"] += not near(post, stage, 24)
            stage = post
            marks["escort_requested_ticks"] += bool(o["escort"])
            marks["escort_assigned_ticks"] += o["committed"] > 0
            marks["escort_close_ticks"] += bool(o["escort"] and o["nearby"] > 0)
            present = [r for r in front.get("units", []) if r[1] in ARMOR
                       and r[5:7] == ["Patrol", 3] and o["escort"] and near(r[2:4], o["escort"], 10)]
            marks["assigned_armor_on_site_ticks"] += bool(present)
            marks["escort_and_assault_ticks"] += bool(present and front.get("advance"))
            marks["paused_without_retreat_ticks"] += o["pause"] and not o.get("retreat")
            if o["active"] and o.get("resistance", {}).get("engaged"):
                engaged.append(now)
            site = o.get("sector")
            if site:
                point = tuple(site)
                positions.add(point)
                witnessed = any(near(r[2:4], site, 8) for r in own if (r[4] or 0) >= 30)
                if witnessed and o["clear"]:
                    sectors[point] += 1
            if o["active"] and o["objective"] and any(near(u[2:4], o["objective"], 20) for u in own):
                contacts.append(now)
            if o["assault"] and "campaign_launch" in row["skills"]:
                at.append(now)
            last = [o["available"], o["required"]]
        count += 1
    if fixture and count < 3:
        raise ValueError("missing intervention opening")
    if count == 0 or not (count-1)*STEP < horizon <= count*STEP:
        raise ValueError("truncated seat history")
    times.sort()
    stats = dict(steps=count, operational_steps=len(required), frames=horizon, at_common=shared,
                 campaign_events=dict(events), skills=dict(skills), metrics=dict(marks),
                 district_goals=len(positions), peak_opposition=peak_opposition,
                 observed_sectors=[[*k, v] for k, v in sorted(sectors.items())],
                 first_release=min(at, default=None), first_advance_order=min(issued, default=None),
                 first_close_while_active=min(contacts, default=None),
                 first_wave_contact=min(engaged, default=None),
                 first_direct_attack=min(direct, default=None), first_committed=min(active, default=None),
                 final_armor_near_yard=sum(any(near(u[2:4], p, 10) for p in bases) for u in own),
                 final_yards=bases,
                 final_count=previous, final_health=sum(r[4] for r in own if type(r[4]) is int),
                 final_balance=seat["balance"],
                 final_effective_and_required=last if required else None,
                 decision_us_p95=times[count*95//100])
    return start, stats


def first_divergence(left, right, through):
    """First comparable tactical and economic changes, not timing noise."""
    delta = dict.fromkeys(("fronts", "requests", "ledger"))
    observed = 0
    for i, (a, b) in enumerate(zip(left, right)):
        now = i * STEP
        if now >= through:
            break
        if a["frame"] != now or b["frame"] != now:
            raise ValueError("divergent observation cadence")
        for name, first in delta.items():
            if first is None and a[name] != b[name]:
                delta[name] = now
        observed += 1
        if None not in delta.values():
            return delta
    if observed * STEP < through:
        raise ValueError("short comparison history")
    return delta


def compare(left, right, switch=SWITCHES[0]):
    active, treatment = load(left)
    off, control = load(right)
    compare_inputs(active, off, switch)
    output = []
    for i, (a, b) in enumerate(zip(treatment, control)):
        run = f"{i:04d}"
        shared = min(a["frames"], b["frames"])
        s1, x = summarize(stream(left / run / "ares.jsonl"), a["frames"], active["fixture"], shared)
        s2, y = summarize(stream(right / run / "ares.jsonl"), b["frames"], off["fixture"], shared)
        invalid_switch = (y["operational_steps"] if switch == "campaign-search" else
                          not y["operational_steps"] or
                          switch == "campaign-pressure" and y["metrics"].get("pressure_options") or
                          switch == "campaign-follow" and
                          (y["skills"].get("campaign_follow_through") or y["metrics"].get("escort_options")) or
                          switch == "campaign-gains" and y["metrics"].get("capacity_peak_replacement") or
                          switch == "steady-posts" and
                          (y["metrics"]["held_slots"] or y["metrics"]["progressing_slots"]
                           or y["skills"].get("campaign_bridge_guard")))
        if s1 != s2 or invalid_switch or not x["operational_steps"]:
            raise ValueError(f"changed starting conditions or absent campaign control {i}")
        if active["fixture"] and a["opponent"] == "script":
            for directory, match, stats in ((left, a, x), (right, b, y)):
                stats["defender"] = measured(stream(directory / run / "ares.jsonl"),
                                             stream(directory / run / "script.jsonl"),
                                             active["fixture"], match["frames"])
        output.append(dict(task=active["tasks"][i], active=dict(x, outcome=a["outcome"]),
                           disabled=dict(y, outcome=b["outcome"]),
                           same_horizon=a["frames"] == b["frames"]))
        if active["fixture"]:
            output[-1]["first_divergence"] = first_divergence(
                stream(left / run / "ares.jsonl"), stream(right / run / "ares.jsonl"), shared)
    return dict(pairs=output, protocol=active["interval"], shroud=active["shroud"], fixture=active["fixture"],
                switch=switch, bot=fingerprint(active)["sha256"]["ares-bot.exe"])


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, required=True)
    parser.add_argument("--control", type=Path, required=True)
    parser.add_argument("--switch", choices=SWITCHES, default=SWITCHES[0])
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    summary = compare(args.run, args.control, args.switch)
    if args.out is not None:
        if args.out.exists():
            parser.error("select a new output file")
        write(args.out, summary)
    print(json.dumps(summary, ensure_ascii=False))


if __name__ == "__main__":
    main()
