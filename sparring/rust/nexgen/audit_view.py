#!/usr/bin/env python3
"""Audit *own-seat* public JSON observations, one line per step, or BOOT followed by steps.
Does not infer hidden enemies. Pairs are observations, not certified causal links.
"""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import collections
import gzip
import json
from pathlib import Path

YARDS = {"AMCV": "GACNST", "SMCV": "NACNST", "PCV": "YACNST", "SMIN": "YAREFN"}
FORMS = YARDS | {v: k for k, v in YARDS.items()}


def point(x):
    return [x.get(k) for k in ["id", "type", "x", "y"]]


def distance(a, b):
    return max(abs(a["x"] - b["x"]), abs(a["y"] - b["y"]))


def rows(p):
    with (gzip.open if p.suffix == ".gz" else open)(p, "rb") as f:
        for line in f:
            if line.startswith(b"{"):
                yield json.loads(line)


def analyze(stream):
    counts = collections.Counter()
    samples = collections.defaultdict(list)
    last = {}
    neutral = {}
    seen = {}
    transit = {}
    contacts = set()
    previous = {}
    build = {}
    frame = None
    name = None
    statuses = collections.Counter()
    events = collections.Counter()
    same_birth = collections.Counter()
    returns = collections.Counter()

    def add(label, item):
        counts[label] += 1
        if len(samples[label]) < 4:
            samples[label].append(item)

    for row in stream:
        if "units" not in row or "frame" not in row:
            continue
        counts["steps"] += 1
        f = row["frame"]
        if frame is not None and f <= frame:
            raise ValueError("one seat, one match per input")
        if not name:
            name = row.get("matchInfo", {}).get("map", {}).get("name")
        own = {u["id"]: u for k in ("units", "buildings") for u in row.get(k, [])}
        sites = {u["id"]: u for u in row.get("neutralBuildings", [])}
        visible = {u["id"]: u for u in row.get("enemies", [])}
        onboard = {i: k for k, u in own.items() for i in u.get("passengers", [])}
        for i, k in onboard.items():
            if i in own:
                add("listed_on_map_and_in_transport", [f, i, k])
            if i in last:
                transit[i] = [frame, point(last[i]), f, point(own[k])]
                add("board_with_same_alias", transit[i])
        for k, u in own.items():
            if k in last:
                counts["consecutive_own_pairs"] += 1
                if last[k]["type"] != u["type"]:
                    add("alias_changed_form", [frame, point(last[k]), f, point(u)])
            if k in transit:
                add("back_after_board_with_same_alias", transit.pop(k) + [f, point(u)])
            if k not in last:
                if k in seen:
                    returns[u["type"]] += 1
                    add("reappearance", [*seen[k], f, point(u)])
                for h, old in neutral.items():
                    if h not in sites and point(old)[1:] == point(u)[1:]:
                        add("neutral_to_own_same_site", [frame, point(old), f, point(u)])
            if u.get("occupants", 0) > 0 and u.get("category") == "building":
                counts["occupied_building_observations"] += 1
                if "passengers" not in u:
                    add("occupied_without_roster", [f, point(u), u["occupants"]])
            seen[k] = [f, point(u)]
        for k in sorted(last.keys() - own.keys()):
            old = last[k]
            if old.get("category") == "building":
                for h in sorted(visible.keys() - previous.keys()):
                    if point(visible[h])[1:] == point(old)[1:]:
                        add("own_to_enemy_same_site", [frame, point(old), f, point(visible[h])])
            if old["type"] not in FORMS:
                continue
            near = [
                point(own[n])
                for n in sorted(own.keys() - last.keys())
                if own[n]["type"] == FORMS[old["type"]] and distance(old, own[n]) <= 3
            ]
            if near:
                add("nearby_form_change", [frame, point(old), f, near])
        for k in sorted(visible.keys() - previous.keys()):
            if k in contacts:
                add("contact_alias_after_gap", [f, point(visible[k])])
        contacts.update(visible)
        jobs = {j.get("category"): j for j in row.get("production", [])}
        for cat, b in build.items():
            ty = b.get("type")
            if not ty:
                continue
            produced = [
                point(own[k]) for k in sorted(own.keys() - last.keys()) if own[k]["type"] == ty
            ]
            if produced:
                same_birth[str(cat)] += 1
                add("queue_and_new_object", [frame, b, f, produced])
                if len(produced) > 1:
                    add("multiple_same_type_arrivals", [frame, b, f, produced])
        for e in row.get("orderResults", []):
            statuses[e.get("status", "missing")] += 1
            events[e.get("event", "missing")] += 1
            if e.get("event") == "OrderRefused":
                add("receiver_refusal", [f, e])
        last, neutral, previous, build, frame = own, sites, visible, jobs, f
    counts["distinct_own_aliases"] = len(seen)
    counts["distinct_contact_aliases"] = len(contacts)
    return {
        "map": name,
        "last_frame": frame,
        "counts": dict(sorted(counts.items())),
        "status": statuses,
        "events": events,
        "births": same_birth,
        "reappearing_types": returns,
        "samples": samples,
    }


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("stream", type=Path)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    result = analyze(rows(args.stream))
    args.out.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    print(result["map"], result["counts"])
