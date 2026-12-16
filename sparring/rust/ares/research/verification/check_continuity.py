"""Audit submitted orders, retained routes and observed movement in stock league pairs.

python -B research/verification/check_continuity.py ON_DIR OFF_DIR --switch native-paths
Use the same bot, judge, maps, starting positions and other options. Both runs
need --record-economy. Comparison uses only common decision opportunities.
"""
import argparse
from collections import Counter
import json
from pathlib import Path

from interventions import fingerprint, metadata
from league import sha, verdict
from impact import STEP, VALID

PATHS = {"march_path", "attack_march_path"}
MOVES = PATHS | {"march", "attack_march", "move"}


def require(ok, why):
    if not ok:
        raise ValueError(why)


def distance(p, q):
    return (p[0]-q[0])**2 + (p[1]-q[1])**2


def audit(rows):
    stats = Counter()
    previous, journeys = {}, {}
    for i, row in enumerate(rows):
        frame = row["frame"]
        data = row["continuity"]
        require(frame == i * STEP, "broken decision clock")
        orders = data["orderCount"]
        sent = set(data["actors"])
        require(len(sent) == len(data["actors"]) <= orders <= 128, "inconsistent actor dispatch")
        stats["steps"] += 1
        stats["orders"] += orders
        stats["quiet"] += int(orders == 0)
        stats["attacks"] += len(row["ledger"]["attacks"])
        stats["fire_held"] += len(row.get("planning", {}).get("fireHeld", []))
        positions = {r[0]:r[2:4] for r in row["ledger"]["roster"]}
        positions.update({r[0]:r[2:4] for r in row.get("fronts", {}).get("units", [])})
        for actor in list(journeys):
            f, points, origin, moved, turned = journeys[actor]
            p = positions.get(actor)
            if p is None:
                stats["untracked"] += 1
                del journeys[actor]
                continue
            if not moved and distance(p, points[0]) < distance(origin, points[0]):
                moved = True
                stats["approached_first"] += 1
            if not turned and moved and any(distance(p, q) <= 1 and distance(origin, q) > 1
                                           for q in points[1:]):
                turned = True
                stats["near_later_node"] += 1
            if moved and distance(p, points[-1]) <= 1 and distance(origin, points[-1]) > 1:
                stats["near_final"] += 1
                del journeys[actor]
            elif actor in sent:
                stats["superseded"] += 1
                if frame - f <= 32:
                    stats["superseded_32"] += 1
                del journeys[actor]
            else:
                journeys[actor] = f, points, origin, moved, turned
        held = set()
        for h in data["kept"]:
            actor = h["actor"]
            require(actor not in sent and actor not in held and actor in previous,
                    "retained track has no continuing order")
            f, _, points = previous[actor]
            require(h["age"] == frame-f > 0 and f == h["sent"] and h["legs"] == len(points)
                    and 0 <= h["leg"] < len(points) and h["next"] == points[h["leg"]]
                    and 0 <= h["idle"] < 80, "stale or mismatched leg")
            held.add(actor)
            stats["kept"] += 1
            if len(points)>1:
                stats["path_kept"] += 1
        paths = dict(data["paths"])
        require(len(paths) == len(data["paths"]), "duplicate advertised path")
        travel = {}
        for actor, _, x, y, kind, a, b in row["ledger"]["travel"]:
            require(kind in MOVES and actor in sent and actor not in travel, "unsubmitted travel")
            points = paths.pop(actor, [[a,b]])
            require((kind in PATHS) == (2 <= len(points) <= 6) and points[0] == [a,b]
                    and all(len(p) == 2 and all(type(v) is int and 0 <= v < 512 for v in p)
                            for p in points) and len({tuple(p) for p in points}) == len(points),
                    "inconsistent route evidence")
            stats["travel"] += 1
            if actor in previous:
                last, old, prior = previous[actor]
                if frame - last <= 96 and old == kind and prior == points:
                    stats["identical_96"] += 1
            if kind in PATHS:
                stats["paths"] += 1
                stats["nodes"] += len(points)
                journeys[actor] = frame, points, [x,y], False, False
            travel[actor] = frame, kind, points
        require(not paths, "route missing from submitted travel")
        for actor in sent:
            previous.pop(actor, None)
        previous.update(travel)
    require(stats["steps"] > 0, "empty history")
    stats["censored"] = len(journeys)
    return stats


def stream(folder, count, result):
    source = folder/"ares.jsonl"
    require(source.stat().st_size <= 256*1024*1024, "oversize log")
    total = steps = 0
    with source.open(encoding="utf-8") as log, (folder/"ares.tsv").open(encoding="utf-8") as metrics:
        for observation, tsv in zip(log, metrics, strict=True):
            require(len(observation) <= 1024*1024, "oversize observation")
            row = json.loads(observation)
            fields = tsv.split("\t")
            require(int(fields[0]) == row["frame"] == steps*STEP
                    and int(fields[5]) == row["continuity"]["orderCount"], "metrics mismatch")
            total += int(fields[5])
            steps += 1
            if steps <= count:
                yield row
    require(total == result["ordersSent"][0] and steps == result["decisions"]
            and (steps-1)*STEP < result["frames"][0] <= steps*STEP, "incomplete decision history")


def compare(paths, switch):
    inputs = [metadata(d/"inputs.json") for d in paths]
    a,b = inputs
    require(a["ablate"] == [] and b["ablate"] == [switch] and fingerprint(a) == fingerprint(b),
            "a pair may change one switch only")
    require(a["interval"] == STEP and a["record_economy"] and not a["fixture"] and a["judge_revision"],
            "use stock matches with economic recording and a known judge")
    totals = [Counter(), Counter()]
    pairs = []
    for d in paths:
        require(sha(d/"ares-bot.exe") == fingerprint(a)["sha256"]["ares-bot.exe"], "bot changed")
    for i, task in enumerate(a["tasks"]):
        folders = [d/f"{i:04}" for d in paths]
        results = [metadata(d/"match/results.jsonl") for d in folders]
        outcomes = [verdict(r,task[3]) for r in results]
        require(all(v in VALID for v in outcomes) and results[0]["waypoints"] == results[1]["waypoints"],
                "unpaired game")
        frames = min(r["decisions"] for r in results)
        summaries = []
        for total,folder,result in zip(totals,folders,results,strict=True):
            stats = audit(stream(folder,frames,result))
            require(stats["steps"] == frames, "truncated pair")
            total.update(stats)
            summaries.append(dict(stats))
        pairs.append(dict(task=task, outcomes=outcomes, enabled=summaries[0], disabled=summaries[1]))
    require(pairs,"no games")
    return dict(switch=switch, enabled=dict(totals[0]), disabled=dict(totals[1]), pairs=pairs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths",nargs=2,type=Path)
    parser.add_argument("--switch",choices=["maintain-move","maintain-fire","native-paths","steady-posts","relay-pace"],
                        default="native-paths")
    args=parser.parse_args()
    print(json.dumps(compare(args.paths,args.switch),ensure_ascii=False,indent=2))
