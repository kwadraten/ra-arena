"""Reconstruct public engineer evidence. See RELAY.md for limits and examples."""
from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path

from review import OUTCOMES, lines, parse

ENGINEERS = {"ENGINEER", "SENGINEER", "YENGINEER"}
CARS = {"HTK", "FV", "BFRT"}
BARRACKS = {"GAPILE", "NAHAND", "YABRCK"}
DEFENSE = {"GAPILL", "NALASR", "NABNKR", "NATBNK", "YAGGUN",
           "ATESLA", "TESLA", "GTGCAN", "YAPSYT", "NASAM", "NAFLAK"}
LIMIT = 1024


def near(a, b, r):
    return (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2 <= r ** 2


def nearby(units, site, radius, code):
    return [e for e in units if e[0] == code and near(e, site, radius)]


def car_at(cars, ref):
    found = nearby(cars, ref, 5, ref[0])
    return found[0] if len(found) == 1 else None


def check_row(l, cash):
    if l["schema"] != 1 or l["balance"] != cash:
        raise ValueError("ledger schema or balance mismatch")
    for field, size in (("assets", 8), ("runners", 6), ("intents", 6),
                        ("build", 4), ("queues", 5)):
        if not isinstance(l[field], list) or len(l[field]) > LIMIT:
            raise ValueError("bad array")
        for q in l[field]:
            if not isinstance(q, list) or len(q) < size or not isinstance(q[0], str):
                raise ValueError("bad tuple")
            if field in ("runners", "assets", "intents") or field == "build" and q[0] == "place":
                pos = q[1:3] if field in ("runners", "assets") else q[2:4]
                if not all(type(x) is int and 0 <= x < 512 for x in pos):
                    raise ValueError("bad coordinates")
    for r in l["runners"]:
        if type(r[5]) is not bool or not isinstance(r[4], str):
            raise ValueError("bad carrier")
    if len(l["runners"]) >= 48:
        raise ValueError("possibly clipped runner evidence")
    if Counter(e[0] for e in l["runners"] if e[0] in ENGINEERS | CARS) != Counter(
            {k: v for k, v in l["units"].items() if k in ENGINEERS | CARS}):
        raise ValueError("runner mismatch")


def audit(metrics, diagnostics, expected=None):
    log, events, claims = [], Counter(), Counter()
    prev_assets, prev_eng, prev_queue = set(), [], set()
    pending, places, sold, posts, tickets = {}, {}, {}, {}, {}
    recent_unload = -1000
    traversals = []
    ride = drop = None
    last_mode = None
    samples = 0

    def emit(what, site=None, **fields):
        if len(log) >= LIMIT:
            raise ValueError("too many events")
        events[what] += 1
        log.append(dict(frame=f, event=what, site=site, **fields))

    for f, cash, _, offers, _, _, row in parse(metrics, diagnostics):
        samples += 1
        l = row["ledger"]
        check_row(l, cash)
        mode = row["entry"]
        if not isinstance(mode, str) or last_mode not in (None, mode):
            raise ValueError("mixed entry policy")
        last_mode = mode
        skills = row["skills"]
        if not isinstance(skills, list) or any(not isinstance(s, str) for s in skills):
            raise ValueError("bad skills")
        claims.update(s for s in skills if s.startswith("relay_"))
        assets = {tuple(a[:3]) for a in l["assets"]}
        eng = [a for a in l["runners"] if a[0] in ENGINEERS]
        cars = [a for a in l["runners"] if a[0] in CARS]
        late_queue = {q[1] for q in l["queues"] if q[0] == "infantry" and
                      q[1] in ENGINEERS and (q[2] or 0) >= 75}
        if any(o.startswith("unload-") for o in offers):
            recent_unload = f
        guards = l.get("guards", [])
        crossings = l.get("crossings", [])
        if not isinstance(guards, list) or not isinstance(crossings, list) or max(len(guards), len(crossings)) > LIMIT:
            raise ValueError("bad crossing evidence")
        if drop and f - drop[0] > 480:
            drop = None
        if ride:
            car = car_at(cars, ride["car"])
            code = ride["code"]
            if car is None or f - ride["since"] > 2400:
                emit("ride_unresolved")
                ride = None
            else:
                ride["car"] = car
                if not ride.get("aboard"):
                    if (car[5] and sum(e[0] == code for e in eng) < ride["n"]
                            and f - ride["since"] <= 320):
                        ride["aboard"] = f
                        emit("aboard_inferred", car[:3], mode=car[4], code=code)
                    elif f - ride["since"] > 320:
                        emit("board_unconfirmed")
                        ride = None
                elif "unload" in ride and f > ride["unload"]:
                    local = nearby(eng, car, 3, code)
                    if (not car[5] and len(local) == 1 and
                            sum(e[0] == code for e in eng) > sum(e[0] == code for e in prev_eng)
                            and f - ride["unload"] <= 128 and code not in prev_queue):
                        drop = (f, local[0][:3])
                        emit("near_unload", car[:3], engineer=drop[1],
                             nearby_guards=([g[:3] for g in guards if near(g, car, 6)] if "guards" in l else None))
                        ride = None
                    elif f - ride["unload"] > 128:
                        emit("unload_unconfirmed")
                        ride = None

        current = []
        for start, old, target, loaded in traversals:
            car = car_at(cars, old)
            if not car or f - start > 128 or "guards" not in l:
                continue
            dx, dy = car[1] - old[1], car[2] - old[2]
            sx, sy = target[1] - old[1], target[2] - old[2]
            norm = dx * dx + dy * dy
            if (norm and 0 <= sx * dx + sy * dy <= norm and sx * dy == sy * dx
                    and not any(g[:3] == target for g in guards)
                    and near(target, car, 5) and len(guards) < 48):
                emit("crossing_gap", car[:3], target=target, ordered=start,
                     loaded_consistent=bool(loaded and old[5] and car[5]))
            elif any(g[:3] == target for g in guards):
                current.append((start, car, target, loaded))
        traversals = current
        for carrier, x, y, victim, tx, ty in crossings:
            if carrier not in CARS:
                continue
            seen = any(e[:3] == [victim, tx, ty] for e in guards)
            car = next((c for c in cars if c[:3] == [carrier, x, y]), None)
            emit("crossing_order", (carrier, x, y), guard=[victim, tx, ty], seen=seen,
                 unload_available=bool(car and car[5]),
                 ride_inferred=bool(ride and ride.get("aboard") and car and ride["car"][0] == carrier
                                    and car_at(cars, ride["car"]) == car))
            if car and seen:
                traversals.append((f, car, [victim, tx, ty], log[-1]["ride_inferred"]))
        if "board-" in offers:
            emit("board_order")
            ride = None
            pairs = [(c, e) for c in cars if not c[5] for e in eng if near(c, e, 6)]
            if len(pairs) == 1:
                car, e = pairs[0]
                ride = dict(since=f, car=car, code=e[0], n=sum(j[0] == e[0] for j in eng))
            else:
                emit("board_ambiguous")
        if ride and ride.get("aboard") and "unload-" + ride["car"][0] in offers:
            ride["unload"] = f
            emit("unload_order", ride["car"][:3])

        # Ownership changes are observed before processing this tick's orders.
        for target in sorted(prev_assets - assets):
            if target in sold and f - sold.pop(target) <= 320:
                emit("gone_after_sell", target)
            if target in posts:
                emit("post_lost", target)
                del posts[target]

        for t, (issued, _, _, _) in pending.items():
            if f - issued > 1600:
                emit("attempt_expired", t, issued=issued)
        tickets = {k: births for k, v in tickets.items()
                   if (births := [b for b in v if f - b <= 640])}
        pending = {k: v for k, v in pending.items() if f - v[0] <= 1600}
        places = {k: v for k, v in places.items() if f - v <= 320}
        gains = assets - prev_assets
        for target in sorted(gains):
            attempt = pending.pop(target, None)
            if target in places:
                if target[0] in DEFENSE:
                    emit("defense_observed", target, near_post=any(near(target, p, 9) for p in posts))
                continue
            if not attempt:
                continue
            issued, code, route, origin = attempt
            consumed = (sum(e[0] == code for e in eng) < sum(e[0] == code for e in prev_eng)
                        and bool(nearby(prev_eng, target, 5, code)))
            emit("capture_owned", target, ordered=issued, route=route, nearby_drop=consumed)
            candidates = [b for b in tickets.get((origin, code), []) if b <= issued]
            if (candidates and consumed and f - issued <= 480
                    and sum(near(t, target, 10) for t in gains) == 1):
                born = candidates[0]
                emit("chain_strong", target, origin=origin, ordered=issued, born=born,
                     post_retained=origin in posts)
                tickets[(origin, code)].remove(born)
            if target[0] in BARRACKS:
                emit("barracks_owned", target, route=route)
                posts[target] = dict(primary=None, training={})

        # Compare the preceding queue and unambiguous new engineer near the door.
        for code in sorted(prev_queue - late_queue):
            if sum(e[0] == code for e in eng) != sum(e[0] == code for e in prev_eng) + 1:
                continue
            matches = []
            for p, post in posts.items():
                if code not in post["training"] or f - post["training"][code] > 1600:
                    continue
                now = nearby(eng, p, 3, code)
                if len(now) != len(nearby(prev_eng, p, 3, code)) + 1:
                    continue
                if any(b != p and b[0] in BARRACKS and near(p, b, 6) for b in assets):
                    continue
                if f - recent_unload <= 128:
                    continue
                matches.append((p, post))
            if len(matches) == 1:
                p, post = matches[0]
                emit("door_birth", p, code=code, primary_order=post["primary"])
                if post["primary"] is not None:
                    tickets.setdefault((p, code), []).append(f)
                del post["training"][code]

        for key in list(tickets):
            if not nearby(eng, key[0], 21, key[1]):
                tickets.pop(key)
        for kind, name, x, y, code, *_ in l["intents"]:
            target = (name, x, y)
            if kind == "sell":
                sold[target] = f
                emit("sell_order", target, post=target in posts)
            if kind == "primary_factory" and name in BARRACKS:
                emit("post_primary_order" if target in posts else "other_primary_order", target)
                for p, post in posts.items():
                    post["primary"] = f if p == target else None
            if kind != "capture" or code not in ENGINEERS or name.startswith("CA") or target in assets:
                continue
            route, origin = "foot", None
            if drop and drop[1][0] == code and near(drop[1], target, 15):
                route = "ride"
            origins = [p for (p, c), v in tickets.items() if c == code and v
                       and near(p, target, 20) and nearby(eng, p, 20, code)]
            if len(origins) == 1:
                origin, route = origins[0], "relay"
            pending[target] = (f, code, route, origin)
            emit(route + "_attempt", target, code=code)

        for kind, code, x, y, *_ in l["build"]:
            if kind == "place":
                places[(code, x, y)] = f
                if code in DEFENSE:
                    emit("defense_place", (code, x, y))
            if kind == "produce" and code in ENGINEERS:
                for p, post in posts.items():
                    if post["primary"] is not None:
                        post["training"][code] = f
                        emit("train_order", p, code=code)
        prev_assets, prev_eng, prev_queue = assets, eng, late_queue

    if not samples or expected is not None and samples != expected:
        raise ValueError("missing samples")
    ordered = ["chain_strong", "door_birth", "post_primary_order", "barracks_owned",
               "capture_owned", "ride_attempt", "near_unload", "aboard_inferred",
               "board_order", "foot_attempt"]
    stage = next((e for e in ordered if events[e]), "not_triggered")
    invalidations = sum(n for k, n in claims.items() if k.endswith(("_lost", "_unconfirmed", "_interrupted", "_abort")))
    return dict(mode=last_mode, stage=stage, counts=events, claims=claims, timeline=log,
                invalidation_claims=invalidations,
                unconfirmed_targets=len(pending), ride_pending=bool(ride))


def match(folder):
    path = folder / "summary.json"
    if not path.is_file():
        return dict(stage="unfinished")
    try:
        if path.stat().st_size > 8 * 1024 * 1024:
            raise ValueError("large summary")
        s = json.loads(path.read_text(encoding="utf-8-sig"))
        if s["outcome"] not in OUTCOMES:
            raise ValueError("unknown outcome")
        meta = {k: s.get(k) for k in ("side", "enemy_side", "map", "seed", "swap",
                                      "outcome", "intervention", "frames")}
        if s["outcome"] == "invalid":
            return dict(meta, stage="invalid", reason=str(s.get("reason", ""))[:200])
        return dict(meta, **audit(lines(folder / "ares.tsv"), lines(folder / "ares.jsonl"), s["samples"]))
    except (KeyError, OSError, TypeError, ValueError, IndexError, AttributeError) as exc:
        return dict(stage="unusable", reason=str(exc)[:160])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roots", nargs="+", type=Path)
    parser.add_argument("--json", action="store_true", help="include each frame of evidence")
    args = parser.parse_args()
    for root in args.roots:
        dirs = sorted(p for p in root.iterdir() if p.is_dir() and p.name.isdigit())
        if not dirs:
            dirs = [root]
        totals = Counter()
        for p in dirs:
            row = match(p)
            totals[row["stage"]] += 1
            if args.json:
                print(json.dumps(dict(row, folder=str(p)), ensure_ascii=False))
            else:
                brief = " ".join(f"{e['event']}@{e['frame']}" for e in row.get("timeline", [])
                                 if e["event"] in ("near_unload", "barracks_owned", "door_birth",
                                                   "chain_strong", "gone_after_sell", "defense_observed"))
                print(p, row.get("outcome", "-"), row["stage"], brief or row.get("reason", ""))
        if not args.json:
            print(root, dict(totals))


if __name__ == "__main__":
    main()
