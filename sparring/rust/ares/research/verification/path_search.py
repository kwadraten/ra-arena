"""Schedule offline paired Ares ablations. No engine, bot or policy writes.

python -B path_search.py runs/pairs.jsonl --arms runs/arms.json --budget 8

Arms map names to disabled modules, e.g. {"base":["adaptive-opponent"],"new":[]}.
Each line has split (train/holdout), round, state (pre-action situation label),
base and candidate. Each game supplies id, arm, map, seed, opponent, seat,
context (frozen build/rules/mode/sides/limits signature), self_play (boolean),
frame, prefix, orders, outcome, frames, verified and forfeit. Use first_difference
on independent live taps for the last common decision frame, prefix SHA-256 and
two order lists. Identical trajectories use null, null and two empty lists.

The input producer must verify the two real replays, names, flags and outcomes.
Equal Ares observations and preceding replies do not prove equal hidden worlds.
An edge estimates changing an entire ablation arm from its first divergence.
Timeouts are censored. A changed, unfinished short training pair gets an
extension request on the same seed up to the standard 60000-frame budget.
No suffix replay, single-order causal claim or promotion from this report.
Queue entries retest a scenario with fresh validation of the observed state.
A null seed asks for a new training seed. Never feed opponent names to Ares.
"""
import argparse
from collections import Counter, defaultdict
from contextlib import ExitStack
import gzip
from hashlib import sha256
import json
import math
from pathlib import Path
import re

OUTCOME = {"win": 1, "draw": 0, "timeout": 0, "loss": -1}
CASE = ("map", "seed", "opponent", "seat", "context")
LIMIT = 8192


def check(ok, message):
    if not ok:
        raise ValueError(message)


def label(value):
    return isinstance(value, str) and 0 < len(value) <= 512 and value.strip() == value


def number(value):
    return type(value) is int and 0 <= value < 2**64


def orders(ids):
    check(isinstance(ids, list) and len(ids) <= 128 and all(map(label, ids))
          and len(set(ids)) == len(ids), "bad actionIds")
    return ids


def line(stream):
    raw = stream.readline((1 << 20) + 3)
    if not raw:
        return None
    row = raw.removesuffix(b"\n").removesuffix(b"\r")
    check(raw.endswith(b"\n") and len(row) <= 1 << 20, "truncated or oversized tap")
    return row


def obj(raw):
    value = json.loads(raw)
    check(isinstance(value, dict), "expected JSON object")
    return value


def first_difference(base_prefix, candidate_prefix):
    """Stream two own-seat recordings up to the first distinct command list."""
    with ExitStack() as stack:
        def opened(prefix, ext):
            p = Path(f"{prefix}.{ext}")
            return stack.enter_context(p.open("rb") if p.is_file() else gzip.open(str(p)+".gz", "rb"))

        a, b = (opened(p, "in") for p in (base_prefix, candidate_prefix))
        x, y = (opened(p, "out") for p in (base_prefix, candidate_prefix))
        check(line(a) == line(b) == b"BOOT", "BOOT mismatch")
        ready = line(x)
        check(ready and ready == line(y) and obj(ready).get("type") == "ready",
              "ready mismatch")
        digest = sha256()
        last_frame = last_tick = -1
        while True:
            left, right, pre, post = line(a), line(b), line(x), line(y)
            if left is None and right is None and pre is None and post is None:
                check(last_frame >= 0, "no observations")
                return None, None, [], []
            check(None not in (left, right, pre, post), "unaligned recordings")
            check(left == right, f"observations differ after frame {last_frame}")
            view = obj(left)
            frame, tick = view.get("frame"), view.get("tick")
            check(number(frame) and frame > last_frame and number(tick) and tick > last_tick,
                  "non-increasing or missing decision clock")
            last_frame, last_tick = frame, tick
            acts = []
            for data in (pre, post):
                reply = obj(data)
                check(reply.get("type") == "act" and number(reply.get("tick"))
                      and reply["tick"] == tick, "wrong action tick")
                acts.append(orders(reply.get("actionIds")))
            digest.update(left + b"\n")
            if acts[0] != acts[1]:
                return frame, digest.hexdigest(), acts[0], acts[1]
            digest.update(pre + b"\n")


def validate(rows, arms):
    check(isinstance(arms, dict) and "base" in arms and 2 <= len(arms) <= 64, "bad arms")
    for name, off in arms.items():
        check(label(name) and isinstance(off, list) and len(off) <= 512
              and all(label(m) and re.fullmatch("[a-z][a-z0-9-]*", m) for m in off)
              and len(off) == len(set(off)), "bad ablations")
    check(len(set(map(frozenset, arms.values()))) == len(arms), "duplicate arm settings")
    seen, games, seeds, labels = set(), {}, {}, {}
    for i, pair in enumerate(rows, 1):
        check(i <= LIMIT and isinstance(pair, dict), "bad pair or too many pairs")
        split = pair.get("split")
        check(split in ("train", "holdout") and label(pair.get("state"))
              and number(pair.get("round")), "missing split, state or round")
        a, b = pair.get("base"), pair.get("candidate")
        for g in (a, b):
            check(isinstance(g, dict) and all(label(g.get(k)) for k in
                  ("id", "arm", "map", "seat", "context", "opponent")), "bad identity")
            check(number(g.get("seed")) and type(g.get("self_play")) is bool, "bad scenario")
            check(g.get("verified") is True and g.get("forfeit") is False
                  and not any(g.get(k) for k in ("cpu_forfeit", "opponent_forfeit", "faults"))
                  and g.get("outcome") in tuple(OUTCOME), "unverified, invalid or forfeit")
            check(number(g.get("frames")) and g["frames"] > 0, "bad final frame")
            check("frame" in g and "prefix" in g, "missing decision")
            orders(g.get("orders"))
            if g["frame"] is None:
                check(g["prefix"] is None and not g["orders"], "bad no-change row")
            else:
                check(number(g["frame"]) and g["frame"] < g["frames"] and label(g["prefix"])
                      and re.fullmatch("[a-f0-9]{64}", g["prefix"]), "bad frame or prefix")
        check(a["arm"] == "base" and b["arm"] in arms and b["arm"] != "base", "wrong arm")
        check(all(a[k] == b[k] for k in (*CASE, "self_play", "frame", "prefix")), "unpaired")
        case = tuple(a[k] for k in CASE)
        key = case, b["arm"]
        check(key not in seen, "duplicate scenario/arm")
        seen.add(key)
        check(seeds.setdefault(a["seed"], split) == split, "holdout seed reused")
        check(labels.setdefault(case, a["self_play"]) == a["self_play"], "self-play mismatch")
        for g in (a, b):
            signature = case, g["arm"], g["outcome"], g["frames"]
            check(games.setdefault(g["id"], signature) == signature, "reused game id")
        if a["frame"] is None:
            check((a["outcome"], a["frames"]) == (b["outcome"], b["frames"]),
                  "identical actions but different result")
        else:
            check(a["orders"] != b["orders"], "identical actions at claimed divergence")
        yield pair


def incomplete(pair):
    return any(pair[k]["outcome"] == "timeout" for k in ("base", "candidate"))


def summary(rows, now, decay):
    censored = sum(map(incomplete, rows))
    rows = [row for row in rows if not incomplete(row)]
    weights = [decay ** min(now - p["round"], 10000) for p in rows]
    gains = [OUTCOME[p["candidate"]["outcome"]] - OUTCOME[p["base"]["outcome"]] for p in rows]
    totals = defaultdict(float)
    masses = defaultdict(float)
    for p, w, gain in zip(rows, weights, gains):
        opp = p["base"]["opponent"]
        totals[opp] += w * gain
        masses[opp] += w
    # Tempo is comparable only when both win. Keep it out of the outcome
    # priority: a very quick win must never hide a regression elsewhere.
    saved = [p["base"]["frames"] - p["candidate"]["frames"] for p in rows
             if p["base"]["outcome"] == p["candidate"]["outcome"] == "win"]
    mass = sum(weights)
    means = {o: totals[o] / masses[o] for o in totals if masses[o]}
    worst = min(means, key=lambda o: (means[o], o)) if means else None
    return dict(pairs=len(rows), censored=censored, mass=mass, mean=sum(totals.values()) / mass if mass else None,
                paired_wins=len(saved), mean_frames_saved=sum(saved) / len(saved) if saved else None,
                worst_opponent=worst, worst=means.get(worst), by_opponent=means,
                regressions=sum(v < 0 for v in gains), improvements=sum(v > 0 for v in gains),
                wins_delta=sum((p["candidate"]["outcome"] == "win")
                               - (p["base"]["outcome"] == "win") for p in rows))


def search(rows, arms, budget=8, decay=0.85):
    check(number(budget) and budget <= LIMIT and 0 < decay <= 1, "invalid budget or decay")
    rows = sorted(validate(rows, arms), key=lambda p: (p["round"], p["candidate"]["id"]))
    train, holdout = defaultdict(list), defaultdict(list)
    tried, coverage = defaultdict(set), {}
    clock = 0
    for split in ("train", "holdout"):
        part = [p for p in rows if p["split"] == split]
        coverage[split] = dict(pairs=len(part), games=len({p[k]["id"] for p in part
                                                             for k in ("base", "candidate")}),
            unchanged=sum(p["base"]["frame"] is None for p in part),
            censored=sum(map(incomplete, part)),
            self_play_pairs=sum(p["base"]["self_play"] for p in part),
            by_arm=Counter(p["candidate"]["arm"] for p in part),
            self_play_opponents=Counter(p["base"]["opponent"] for p in part if p["base"]["self_play"]))
    for p in rows:
        a, b = p["base"], p["candidate"]
        if p["split"] == "holdout":
            holdout[b["arm"]].append(p)
            continue
        clock = max(clock, p["round"])
        case = tuple(a[k] for k in CASE)
        tried[case].add(b["arm"])
        if a["frame"] is not None:
            train[p["state"], b["arm"]].append(p)

    # Edge statistics are shared across cases. The opponent is a robustness
    # stratum and a scheduling target only, never part of a runtime policy.
    edges = {key: summary(group, clock, decay) for key, group in train.items()}
    visits = Counter()
    for (state, arm), edge in edges.items():
        visits[state] += edge["mass"]

    def priority(state, arm):
        edge = edges.get((state, arm), {})
        bonus = math.sqrt(2 * math.log(2 + visits[state]) / (1 + edge.get("mass", 0)))
        return ((edge.get("mean") or 0) + (edge.get("worst") or 0)) / 2 + bonus

    proposals = {}
    for (state, arm), group in train.items():
        for p in group:
            a, b = p["base"], p["candidate"]
            case = tuple(a[k] for k in CASE)
            pending = incomplete(p)
            failed = not pending and OUTCOME[b["outcome"]] < OUTCOME[a["outcome"]]
            available = sorted(set(arms) - tried[case] - {"base"})
            # Once all arms ran, request independent replication on a fresh
            # seed. Never multiply an unchanged recording into new samples.
            extend = pending and max(a["frames"], b["frames"]) < 60_000
            fresh = not available and not extend
            chosen = arm if extend or fresh else max(available, key=lambda t: priority(state, t))
            reason = ("counterexample" if failed else "extend" if extend else
                      "replicate" if fresh else "explore")
            score = priority(state, chosen)
            request = dict(zip(CASE, case))
            if fresh:
                request["seed"] = None
            key = tuple(request.values()), chosen
            worst = edges[state, arm]["worst_opponent"] == a["opponent"]
            rank = (failed, failed and worst, pending and b["outcome"] == "loss",
                    pending and a["outcome"] == "win", score, p["round"], b["id"])
            if key not in proposals or rank > proposals[key][0]:
                proposals[key] = rank, dict(**request, arm=chosen, state=state, reason=reason,
                    priority=score, source=b["id"], source_frame=a["frame"],
                    source_prefix=a["prefix"], self_play=a["self_play"])
    # A heavily sampled opponent must not
    # consume a whole batch before another distinct failure is rechecked.
    queue = []
    visits_by_foe = Counter()
    for rank, job in sorted(proposals.values(), key=lambda item: item[0], reverse=True):
        bucket = (rank[0], job["opponent"])
        queue.append(((rank[0], -visits_by_foe[bucket], rank), job))
        visits_by_foe[bucket] += 1
    queue.sort(key=lambda item: item[0], reverse=True)
    return dict(arms=arms, round=clock, decay=decay, coverage=coverage,
                edges=[dict(state=s, arm=t, priority=priority(s, t), **e)
                       for (s, t), e in sorted(edges.items())],
                queue=[item for _, item in queue[:budget]],
                holdout={arm: summary(group, 0, 1.) for arm, group in holdout.items()})


def read_pairs(path):
    size = 0
    with path.open("rb") as stream:
        while raw := stream.readline((1 << 20) + 1):
            size += len(raw)
            check(len(raw) <= 1 << 20 and size <= 64 << 20, "oversized pairs")
            yield json.loads(raw)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pairs", type=Path)
    parser.add_argument("--arms", type=Path, required=True)
    parser.add_argument("--budget", type=int, default=8)
    parser.add_argument("--decay", type=float, default=.85)
    args = parser.parse_args()
    try:
        check(args.arms.stat().st_size <= 1 << 20, "oversized arms")
        result = search(read_pairs(args.pairs), json.loads(args.arms.read_bytes()), args.budget, args.decay)
        print(json.dumps(result, sort_keys=True, allow_nan=False))
    except (ValueError, OSError) as error:
        parser.error(str(error))
