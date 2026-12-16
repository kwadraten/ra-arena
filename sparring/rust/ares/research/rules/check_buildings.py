"""Verify static YR cases against local data and compare conditional orders."""
import argparse
import json
from pathlib import Path

from buildings import compare, full_orders, generation, heal, sale, tech
from interactions import control, traits
from rules_model import MAX_BYTES, exchange, index_rules, parse


def read(path):
    with path.open("rb") as f:
        data = f.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError(path)
    return data


def check(label, got, expected):
    if got != expected:
        raise ValueError((label, got, expected))


def verify(r, idx, oracle):
    g = r["General"]
    sales = json.loads(read(oracle / "building_sale.json"))["crew"]
    check("crew rows", len(sales), 26)
    for row in sales:
        i = row["input"]
        attrs = {"crewed": str(i.get("crewed", True)),
                 "factory": "BuildingType" if i.get("yard") else ""}
        refund = i["cost"] // (2 if i.get("human", True) else 1)
        count, p = sale(g, attrs, i["side"], refund, captured=i.get("captured", False),
                        no_survivor=i.get("no_survivor", False))
        check(i["name"], count, row["survivors"])
        engineers = sum(c["type"] == "ENGINEER" for c in row["infantry"].values())
        if engineers > int(p > 0):
            raise ValueError((i, engineers, p))
    n = 0
    for row in json.loads(read(oracle / "power_health.json"))["rows"]:
        i = row["input"]
        if (0 <= i["actual"] <= i["strength"] and i["strength"] > 0 and i["online"]
                and not i["warped"] and i["power"] > 0 and not i["extra"] and not i["occupants"]):
            check(i, generation(i["power"], i["actual"], i["strength"]), row["output"]["output"])
            n += 1
    check("generation rows", n, 63)

    for actor in ("YURI", "YURIPR", "MIND"):
        a = traits(r, actor, "VehicleTypes" if actor == "MIND" else "InfantryTypes")
        for code in ("HARV", "CMIN", "SMIN", "DRON", "MTNK"):
            check((actor, code), control(a, traits(r, code, "VehicleTypes")),
                  "admit" if code == "MTNK" else "blocked")
    check("beam", exchange(idx, "DESO", "DRON")["a_status"], "immune_radiation")
    for wh in ("RadSite", "RadBeamWarhead", "RadEruptionWarhead"):
        check(wh, r[wh]["radiation"].lower(), "yes")
    buildings = {k: tech(r, k) for k in ("CAAIRP", "CAOUTP", "CATHOSP", "CAHOSP", "CAMACH")}
    for code, b in buildings.items():
        check(code, (b["capturable"], b["unsellable"]), (True, True))
    check("outpost", (buildings["CAOUTP"]["repair"], buildings["CAOUTP"]["primary"]),
          (True, "HoverMissile"))
    check("drop", buildings["CAAIRP"]["payloads"],
          {"ally": [("E1", 6)], "sov": [("E2", 9)], "yuri": [("INIT", 6)]})
    for code in ("CATHOSP", "CAHOSP"):
        check(code, heal(10, 100, buildings[code]["infantry"], int(g["selfhealinfantryamount"]),
                         int(g["selfhealinfantryframes"]), 0, 100), 40)
    check("shop", heal(10, 100, buildings["CAMACH"]["units"], int(g["selfhealunitamount"]),
                       int(g["selfhealunitframes"]), 0, 150), 10)
    return dict(sales=len(sales), generators=n, tech=buildings)


def scenarios(r):
    sites = dict(P="GAPOWR", W="GAWEAP", B="GAPILE")
    plans = full_orders("PWB") + [[("P", 1), ("W", None), ("B", None), ("P", None)]]
    for supply in (0, 200):
        for progress in (25, 30, 32):
            for horizon in (300, 600):
                base, rows = compare(r, sites, plans, dict(W=("MTNK", progress, 12), B=("GGI", 0, 4)),
                                     supply=supply, drain=150, hits=dict.fromkeys(sites, 100),
                                     interval=30, horizon=horizon)
                yield dict(supply=supply, progress=progress, horizon=horizon,
                           baseline=base, alternatives=rows)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("rules", type=Path)
    cli.add_argument("oracle", type=Path)
    cli.add_argument("--details", action="store_true")
    args = cli.parse_args()
    data = read(args.rules)
    idx = index_rules(data)
    rules = parse(data)[0]
    report = verify(rules, idx, args.oracle)
    print(idx["sha256"], json.dumps(report))
    for case in scenarios(rules):
        denied = [x["denied"] for x in case["alternatives"]]
        key = case["supply"], case["progress"], case["horizon"]
        # Regression snapshots only. These are not engine observations.
        expected = {(0, 25, 600): [1100, 1500, 700, 1100, 800, 800, 1100],
                    (200, 25, 600): [0, 400, 700, 1100, 800, 800, 700],
                    (0, 32, 600): [400, 800, 0, 400, 800, 800, 1100]}
        if key in expected:
            check(key, denied, expected[key])
        if args.details:
            print(json.dumps(case))
        else:
            print(*key, denied)
