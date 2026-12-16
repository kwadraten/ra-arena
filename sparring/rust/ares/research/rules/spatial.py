"""Stock RA Arena spatial features and bounded game geometry checks, offline only."""
import argparse
import hashlib
import heapq
import json
from pathlib import Path

from check_economy import load
from economy import i32
from rules_model import enabled, parse


TYPES = "foot track wheel float hover amphibious floatbeach".split()
SHAPES = frozenset(("1x1 2x1 1x2 2x2 2x3 3x2 3x3 3x5 4x2 3x3refinery 1x3 3x1 "
                    "4x3 1x4 1x5 2x6 2x5 5x3 4x4 3x4 6x4 0x0").split())


def dimensions(name):
    if name.lower() not in SHAPES:
        raise ValueError(f"unsupported foundation: {name}")
    return tuple(map(int, name.lower().removesuffix("refinery").split("x")))


def cursor_origin(center, name):
    return [(n - (max(1, d) - 1) // 2 + 32768) % 65536 - 32768
            for n, d in zip(center, dimensions(name))]


def footprint(name, origin=(0, 0), bib=False):
    w, h = dimensions(name)
    cells = {(origin[0] + x, origin[1] + y) for y in range(h) for x in range(w)
             if not (name.lower() == "3x3refinery" and (x, y) == (2, 1))}
    blocked = {p for p in cells if not bib or (p[0]+1, p[1]) in cells}
    return cells, blocked


def adjacent(origin, name, radius, provider_cells):
    """Provider cells already filtered for live status, owner and ground layer."""
    w, h = dimensions(name)
    ox, oy = origin
    return radius >= 0 and any(
        1 <= max(ox-x, oy-y, x-ox-w+1, y-oy-h+1) <= radius+1
        for x, y in provider_cells
    )


def plain_site(origin, name, allowed_cells, occupied):
    cells, _ = footprint(name, origin)
    return (origin != (0, 0) and bool(cells) and cells <= allowed_cells
            and cells.isdisjoint(occupied))


def route_cost(start, goal, terrain, factors, blocked):
    """Approximation: four directions, positive cell factor, no turn or stacking."""
    def rate(p):
        return factors.get(terrain.get(p), 0) if p not in blocked else 0
    if rate(start) <= 0 or rate(goal) <= 0:
        return None
    todo, best = [(0., start)], {start: 0.}
    while todo:
        cost, p = heapq.heappop(todo)
        if cost != best[p]:
            continue
        if p == goal:
            return cost
        x, y = p
        for q in ((x-1, y), (x, y-1), (x+1, y), (x, y+1)):
            coeff = rate(q)
            if coeff > 0 and cost + 1 / coeff < best.get(q, float("inf")):
                best[q] = cost + 1 / coeff
                heapq.heappush(todo, (best[q], q))
    return None


def line_walk(source, target, cells, cliffs=False, walls=False):
    """Stock line walk on a resolved, immutable layer, without transparent allies."""
    def cell(position):
        return tuple(int(v / 256) for v in position[:2])

    def z(p):
        return cells.get(p, {}).get("level", 0)

    start, end = cell(source), cell(target)
    steps = max(abs(a-b) for a, b in zip(start, end))
    if not (cliffs or walls) or not steps:
        return [], None
    if steps > 4096:
        raise ValueError("sample path too long")
    delta = [int(i32(t-s)/steps) for s, t in zip(source, target)]
    samples, previous = [], start
    for i in range(steps):
        point = [i32(s + d*i) for s, d in zip(source, delta)]
        samples.append(point)
        p = cell(point)
        cliff = cliffs and z(p)-z(previous) >= 4 and z(p) > z(start)
        wall = walls and p != end and z(start) <= z(end) and cells.get(p, {}).get("wall")
        if cliff or wall:
            return samples, p
        previous = p
    return samples, None


def stock_features(rules, art):
    records = {}
    for code in dict.fromkeys(rules["BuildingTypes"].values()):
        obj = rules.get(code)
        if obj is None:
            records[code] = {"error": "missing_rules"}
            continue
        image = obj.get("image", code)
        shape = art.get(image, {}).get("foundation")
        if not shape or shape.lower() not in SHAPES:
            records[code] = {"error": "unsupported_art", "image": image}
            continue
        bib = enabled(obj, "bib")
        cells, blocked = footprint(shape, bib=bib)
        records[code] = {
            "image": image, "foundation": shape, "bib": bib,
            "size": dimensions(shape), "adjacent": int(obj.get("adjacent", 3)),
            "base_normal": enabled({"basenormal": "yes", **obj}, "basenormal"),
            "occupy": sorted(cells, key=lambda p: p[::-1]),
            "ground_block": sorted(blocked, key=lambda p: p[::-1]),
        }
    movement = {}
    for name, row in rules.items():
        if "foot" not in row or "track" not in row:
            continue
        movement[name] = {}
        for key in TYPES:
            if key in row:
                token = row[key]
                movement[name][key] = float(token.removesuffix("%")) / (100 if token.endswith("%") else 1)
        movement[name]["buildable"] = enabled(row, "buildable")
    return records, movement


def compare(tools):
    checks = {}

    def record(group, key, actual, expected):
        stats = checks.setdefault(group, {"matches": 0, "mismatches": []})
        if actual == expected:
            stats["matches"] += 1
        else:
            stats["mismatches"].append([key, actual, expected])

    p = json.loads(load(tools / "spatial_oracle/placement_render.json"))["centering"]
    names = {r["input"]["selector"]: r["input"]["name"] for r in p["controls"]}
    for i, r in enumerate(p["controls"] + p["edge_controls"]):
        name = names[r["input"]["selector"]]
        out = r["output"]
        record("cursor", i, cursor_origin(r["input"]["center"], name), out["marker_origin"])
        if "bounds" in out:
            record("bounds", i, [max(1, d) for d in dimensions(name)], out["bounds"])
    for row in json.loads(load(tools / "projectile_oracle/line_walk_vectors.json"))["cases"]:
        cells = {tuple(map(int, k.split(","))): v for k, v in row.get("cells", {}).items()}
        samples, hit = line_walk(row["source_coord"], row["target_coord"], cells,
                                 row.get("cliffs"), row.get("walls"))
        record("samples", row["name"], samples, row["samples"])
        record("first_cell", row["name"], list(hit) if hit else None, row["blocking_cell"])
    return checks


def example(data, terrain):
    """Same 10x5 corridor and GAWEAP, vary placement, or invalidate bib handling."""
    obj = data["GAWEAP"]
    floor = {(x, y): "Clear" for x in range(1, 11) for y in range(1, 6)}
    factors = {"Clear": terrain["Clear"]["track"]}
    costs = {}
    for label, origin in (("center", (3, 2)), ("edge", (3, 1))):
        full, blocked = footprint(obj["foundation"], origin, obj["bib"])
        costs[label] = route_cost((1, 3), (10, 3), floor, factors, blocked)
        costs[label + "_east"] = route_cost((7, 1), (7, 5), floor, factors, blocked)
        costs[label + "_if_full_blocked"] = route_cost((7, 1), (7, 5), floor, factors, full)
    return costs


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("rules", type=Path)
    cli.add_argument("art", type=Path)
    cli.add_argument("tools", type=Path)
    args = cli.parse_args()
    try:
        data = [load(args.rules), load(args.art)]
        records, terrain = stock_features(*(parse(b)[0] for b in data))
        rows = compare(args.tools)
        summary = {"buildings": len(records), "known": sum("size" in r for r in records.values()),
                   "bib": sum(r.get("bib", False) for r in records.values()),
                   "terrain": len(terrain), "example": example(records, terrain)}
    except (ValueError, TypeError, OSError, KeyError) as exc:
        cli.error(str(exc))
    print(json.dumps({"sha256": [hashlib.sha256(b).hexdigest() for b in data],
                      "summary": summary, "oracle": rows, "terrain": terrain,
                      "buildings": records}, indent=2, allow_nan=False))
    raise SystemExit(int(any(not r["matches"] or r["mismatches"] for r in rows.values())))
