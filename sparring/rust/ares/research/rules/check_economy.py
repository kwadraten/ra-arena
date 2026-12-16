"""Run offline game economy comparisons against the repository's oracle corpus."""
import argparse
import json
import struct
from pathlib import Path

from economy import (Queue, Swing, curve, deposit, duration, infiltration, oil_income,
                     protected, step_rate, stock_rate, transfer)
from rules_model import MAX_BYTES, parse


def load(path):
    with path.open("rb") as src:
        data = src.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError(f"input exceeds 8 MiB: {path}")
    return data


def reference_duration(row):
    def scalar(name, size=4):
        binary = row[name + "_bits"].to_bytes(size, "little")
        return struct.unpack("<f" if size == 4 else "<d", binary)[0]

    return duration(
        row["cost"], scalar("build_speed", 8), scalar("country"), scalar("btm"),
        row["power_output"], row["power_drain"], scalar("penalty"), scalar("min_speed"),
        scalar("max_speed"), row["factory_count"], scalar("multiple_factory"),
        scalar("wall_coefficient", 8) if row["kind"] == "building" and row["wall"] else 1,
    )


def audit(root):
    results = {}

    def check(group, key, actual, expected):
        stats = results.setdefault(group, {"matched": 0, "mismatches": []})
        if actual == expected:
            stats["matched"] += 1
        else:
            stats["mismatches"].append({"id": key, "actual": actual, "expected": expected})

    def data(name):
        return json.loads(load(root / (name + ".json")))

    for i, r in enumerate(data("spatial_oracle/time_to_build")):
        check("duration", i, reference_duration(r), r["time_to_build"])
    cadence = data("spatial_oracle/factory_cadence")
    for i, r in enumerate(cadence["starts"]):
        check("initial_period", i, step_rate(reference_duration(r)), r["after_start"]["rate"])
    for i, r in enumerate(cadence["builds"]):
        q = Queue(r["cost"], step_rate(reference_duration(r)))
        sim = curve(r["credits"], [q], r["deposits"], r["last_frame"], cadence["start_frame"])
        check("attempt_count", i, len(sim["attempts"]), len(r["attempts"]))
        for n, (a, e) in enumerate(zip(sim["attempts"], r["attempts"])):
            check("payments", [i, n], a[:4], e)
        check("cash_and_spent", i, [sim["balance"], sim["spent"]],
              [r["final"]["credits"], r["final"]["spent"]])
    for r in data("house_money_oracle")["add_tiberium_credits"]:
        cash = deposit(r["balance"], r["bales"], r["value"],
                       r["income_ppm"] / 1e6, r["scale_ppm"] / 1e6)
        check("mining_cash", r["name"], cash, r["expected"]["balance"])
    for r in data("spy_infiltration_oracle")["infiltrate"]:
        t = r["type"]
        if t["storage"] <= 0:
            continue
        a, b = r["infiltrator"]["balance"], r["owner"]["balance"]
        if r["own"] or t["radar"] or t["power"] > 0 or t["build_tech"] or t["super_weapon"]:
            actual = (a, b, 0)
        else:
            actual = infiltration(a, b, r["rules"]["percent"])
        e = r["expected"]
        check("spy_wallets", r["name"], actual,
              (e["infiltrator"]["balance"], e["owner"]["balance"], e["owner"]["spent"]))
    return results


def experiments(rules):
    def price(code):
        return int(rules[code]["cost"])

    def plan(factories=1, output=100, drain=100):
        return Queue(price("MTNK"), stock_rate(rules, "MTNK", output, drain, factories), 8)

    def summary(model):
        return {k: v for k, v in model.items() if k != "attempts"}

    q = plan()
    ore = int(rules["Riparius"]["value"])
    full = int(rules["CMIN"]["storage"])
    late = [(360, deposit(0, full, ore)), (720, deposit(0, full, ore))]
    split = [(120, deposit(0, full // 2, ore)), (360, deposit(0, full - full // 2, ore)), late[1]]
    delayed = [(120, deposit(0, full // 2, ore)), (720, deposit(0, full, ore))]
    cash = {}
    for initial in (100, 5000):
        for key, timeline in (("full", late), ("early", split), ("lost_trip", delayed)):
            cash[f"{initial}_{key}"] = summary(curve(initial, [q], timeline, 1800))
    capacity = {}
    for initial in (700, 10000):
        for name, queue in (("one", q), ("two", plan(2)), ("short", plan(2, 99)),
                            ("blackout", plan(2, 0))):
            capacity[f"{initial}_{name}"] = summary(curve(initial, [queue], [], 2400))
    spy = {}
    for b in (0, 999, 1000, 1002, 3000):
        new_a, new_b, _ = infiltration(0, b, rules["General"]["spymoneystealpercent"])
        swing = Swing(cash_a=new_a, cash_b=new_b-b, assets_a=-price("SPY"))
        spy[b] = {"cash_a": new_a, "cash_b": new_b-b, "net": swing.net}
    oil = sum(v for _, v in oil_income(rules, 1000))
    engineer = price("ENGINEER")
    asset = price("GAWEAP")
    effects = {
        "engineer_neutral_oil": transfer(0, 1000, 1000, neutral=True, income_a=oil,
                                          actor_loss=engineer)[0].net,
        "engineer_enemy_factory": transfer(asset, 1000, 1000, actor_loss=engineer)[0].net,
        "engineer_failed": Swing(assets_a=-engineer).net,
        "control_released": transfer(price("MTNK"), 300, 1000)[0].net,
        "control_credit_frames": transfer(price("MTNK"), 300, 1000)[1],
        "control_released_actor_lost": transfer(price("MTNK"), 300, 1000,
                                                actor_loss=price("YURI"))[0].net,
        "protect_helpful": protected(price("CMIN"), .75, .25, 200).net,
        "protect_redundant": protected(price("CMIN"), .25, .25, 200).net,
    }
    return {"model_only": {"cash": cash, "capacity": capacity, "spy": spy, "effects": effects}}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("ini", type=Path)
    cli.add_argument("oracle_dir", type=Path)
    args = cli.parse_args()
    try:
        rows = audit(args.oracle_dir)
        scenarios = experiments(parse(load(args.ini))[0])
    except (OSError, ValueError, KeyError, TypeError, struct.error) as err:
        cli.error(str(err))
    print(json.dumps({"oracle": rows, **scenarios}, indent=2, allow_nan=False))
    raise SystemExit(int(any(not s["matched"] or s["mismatches"] for s in rows.values())))
