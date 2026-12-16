"""Audit a frozen VERA screen after play. Two arms, swapped starts, no policy writes.

python -B paired_outcomes.py <session> [--progress] > <outside-session>.json

The default requires every verified score and the session summary. Progress
reports use only completed four-game blocks. Never use them for selection.
"""
import argparse
from collections import Counter, defaultdict
from dataclasses import asdict
import json
from pathlib import Path
import re
from statistics import fmean, median

from evolution import Case, digest, vera_cases
from experiment import Arm, check, read
from offline import cached, validate

WINDOWS = (13500, 27000, 54000)
OUTCOMES = ("win", "loss", "timeout", "draw")


def snapshot(player):
    stats = player["stats"]
    made = stats["producedByType"]
    return dict(gross=player["credits"]+stats["spent"], balance=player["credits"],
                spent=stats["spent"], units=stats["unitValue"], buildings=stats["buildingValue"],
                kills=stats["unitsKilled"], losses=stats["unitsLost"],
                destroyed=stats["buildingsKilled"], lost_sites=stats["buildingsLost"],
                spies=made.get("SPY", 0), engineers=sum(made.get(k, 0) for k in
                ("ENGINEER", "SENGINEER", "YENGINEER")),
                oil=sum(o[0]=="CAOILD" and o[3]>0 for o in player["objects"]))


def sample(path):
    seen = {}
    with path.open(encoding="utf8") as stream:
        for line in stream:
            q = json.loads(line)
            if q["frame"] in WINDOWS:
                check(q["frame"] not in seen and q["hz"] == 45, "invalid milestone")
                seen[q["frame"]] = {k: snapshot(q["players"][k]) for k in ("p1", "p2")}
    return seen


def outcome(root, i, spec, identity, index, trial, swap, arm):
    path = root/f"{i:04d}"
    doc = root/"scores"/f"{i:04d}.json"
    key = digest([identity, trial, spec, swap])
    result = cached(doc, path, key)
    case = Case(**trial)
    report = read(path/"summary.json")
    raw = validate(path, case, swap, Arm(**spec), report, index)
    proof = raw["nativeAiProof"]
    check(proof == result["native"] and proof["difficulty"] ==
          {"native-brutal":"hard", "native-vera":"vera"}[case.opponent]
          and proof["human"] is False and proof["commandDriven"] is False
          and proof["nonPassiveHouses"] == 2, "unexpected native opponent")
    check((result["index"], result["arm"], result["seed"], result["swap"]) ==
          (i, arm, case.seed, swap), "index drift")
    log = (path/"verify.log").read_text(encoding="utf8")
    match = re.search(r"verified hashes=(\d+) final_tick=(\d+) hash=([a-fA-F0-9]+)",log)
    check(match and int(match[1]) >= result["frames"] == int(match[2])
          and int(match[3],16) == int(result["hash"],16), "unverified replay")
    return dict(index=i, outcome=result["outcome"], frames=result["frames"],
                score=result["score"], milestones=sample(path/"positions.jsonl"))


def groups(path, partial):
    meta = read(path/"run.json")
    frozen = read(path/"frozen.json")
    identity = digest(meta)
    check(meta["size"] == "vera" and meta["interval"] == 16 and identity == frozen["identity"],
          "session mismatch")
    root = path/"test"
    plan = read(root/"plan.json")
    check(plan["arms"] == [frozen["baseline"], frozen["arm"]]
          and plan["cases"] == read(path/"holdout.json")
          and plan["games"] == meta["plan"]["blind"] == 4*len(plan["cases"]),
          "holdout mismatch")
    expected = vera_cases(meta["seed"], 0, len(plan["cases"])//20,
                          meta["plan"]["blind_frames"], blind=True)
    check(digest(list(map(asdict, expected))) == digest(plan["cases"]), "scenario drift")
    if not partial:
        final = read(path/"summary.json")
        check(final["verified"] == final["games"] == meta["plan"]["games"]
              and final["challenger"] == frozen, "incomplete session")
    for j, trial in enumerate(plan["cases"]):
        paths = [root/"scores"/f"{i:04d}.json" for i in range(4*j, 4*j+4)]
        if partial and not all(x.is_file() for x in paths):
            continue
        pairs = []
        for swap in (False, True):
            pairs.append([outcome(root, 4*j+2*int(swap)+k, spec, identity, meta["index"],
                                  trial, swap, spec["name"]) for k,spec in enumerate(plan["arms"])])
        yield trial, pairs


def summary(blocks, times=True):
    check(blocks and all(len(pairs)==2 and all(len(p)==2 for p in pairs)
                         for _,pairs in blocks), "incomplete scenario")
    rows = [p for _,pairs in blocks for p in pairs]
    check(all(x["outcome"] in OUTCOMES for p in rows for x in p), "unverified outcome")
    effects = [fmean(int(y["outcome"]=="win")-int(x["outcome"]=="win") for x,y in pairs)
               for _,pairs in blocks]
    nonwins = [y["frames"]-x["frames"] for x,y in rows
               if "win" not in (x["outcome"], y["outcome"])]
    report = dict(per_arm=len(rows), baseline=Counter(x["outcome"] for x,_ in rows),
                  candidate=Counter(y["outcome"] for _,y in rows),
                  transition=Counter(x["outcome"]+"->"+y["outcome"] for x,y in rows),
                  win_rate_delta=fmean(effects),
                  score_delta=fmean(y["score"]-x["score"] for x,y in rows),
                  nonwin_pairs=len(nonwins), nonwin_frames_delta=median(nonwins) if nonwins else None)
    if not times:
        return report
    report["milestones"] = {}
    for f in WINDOWS:
        shared = [(x["milestones"][f], y["milestones"][f]) for x,y in rows
                  if min(x["frames"],y["frames"])>f and f in x["milestones"] and f in y["milestones"]]
        if not shared:
            continue
        panel = dict(pairs=len(shared))
        for seat in ("p1", "p2"):
            panel[seat] = {}
            for field in sorted(shared[0][0][seat]):
                a = [x[seat][field] for x,y in shared]
                b = [y[seat][field] for x,y in shared]
                panel[seat][field] = dict(median_delta=median(j-i for i,j in zip(a,b)),
                                          baseline=fmean(a), candidate=fmean(b))
        report["milestones"][f] = panel
    return report


def report(blocks, partial):
    if not blocks:
        check(partial, "no paired evidence")
        return dict(progress=True, per_arm=0)
    result = summary(blocks)
    result.update(progress=partial, strata={})
    for name in ("opponent","own","map","shroud"):
        subsets=defaultdict(list)
        for trial, pairs in blocks:
            subsets[str(trial[name])].append((trial, pairs))
        result["strata"][name] = {k:summary(b, times=name=="opponent")
                                  for k,b in subsets.items()}
    result["pairs"] = [dict(**trial, games=[[p["index"],p["outcome"],p["frames"]]
                                            for row in pairs for p in row])
                       for trial,pairs in blocks]
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("session", type=Path)
    p.add_argument("--progress", action="store_true")
    args = p.parse_args()
    print(json.dumps(report(list(groups(args.session,args.progress)), args.progress),
                     indent=2, ensure_ascii=False, allow_nan=False, sort_keys=True))
