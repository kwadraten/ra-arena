"""Inspect authored spy fixtures only. See ../human/COVERED_ENTRY.md."""
import argparse
from collections import Counter
import json
from pathlib import Path
import sys

from infiltration_fixture import INFILTRATION, AT
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "human"))
try:
    from review import OUTCOMES, TICK, lines, parse
finally:
    sys.path.pop(0)


def audit(fixture, metrics, diags, samples):
    expected = INFILTRATION[fixture]
    stages = []
    claims = Counter()
    before = prev_cash = issued = None
    masked = False
    steps = 0
    outcome = "no_order"
    for f, cash, _, orders, _, _, row in parse(metrics, diags):
        steps += 1
        ledger = row["ledger"]
        if cash < 0 or ledger["balance"] != cash or ledger["schema"] != 1:
            raise ValueError("ledger mismatch")
        runners = ledger["runners"]
        spies = [r for r in runners if r[0] == "SPY"]
        if len(runners) >= 48 or len(spies) > 1 or len(spies) != ledger["units"].get("SPY", 0):
            raise ValueError("ambiguous spy evidence")
        spy = spies[0][1:3] if spies else None
        if f == 0 and (spy != [60, 82] or ledger["units"].get("E1", 0) !=
                       (0 if fixture == "spy-solo" else 2)):
            raise ValueError("fixture squad absent or unexpected")
        claims.update(e for e in row["skills"] if e.startswith(("spy_", "cell_")))
        if "disguise-" in orders and spy:
            stages.append(dict(frame=f, event="disguise_order"))
            masked = True
        if before and not spy:
            near = sum((x-y)**2 for x, y in zip(before, AT)) <= 9
            gain = cash - prev_cash
            recent = issued is not None and f - issued <= 192
            if near and recent:
                outcome = "near_exit"
                if expected == "GAREFN" and gain >= 500:
                    outcome = "cash_coincidence"
            else:
                outcome = "missing"
            stages.append(dict(frame=f, event=outcome, net_change=gain, at=before,
                               e1=ledger["units"].get("E1", 0)))
            issued = None
        for action, target, x, y, actor, *_ in ledger["intents"]:
            if (action, target, x, y, actor) != ("infiltrate", expected, *AT, "SPY"):
                continue
            if not spy or "infiltrate-" not in orders:
                raise ValueError("unpaired infiltration order")
            issued = f
            outcome = "ordered"
            stages.append(dict(frame=f, event="entry_order", target=target, at=spy,
                               disguise_order_prior=masked,
                               team_claim="cell_infiltrate" in row["skills"]))
        before, prev_cash = spy, cash
    if steps != samples or steps < 1:
        raise ValueError("missing samples")
    return dict(evidence=outcome, stages=stages, claims=claims)


def small(path):
    if path.stat().st_size > 8 * 1024 * 1024:
        raise ValueError("oversized metadata")
    return json.loads(path.read_text(encoding="utf-8-sig"))


def check(folder):
    m = small(folder / "summary.json")
    config = small(folder.parent / "inputs.json")
    fixture = m["intervention"]
    if (fixture not in INFILTRATION or config["fixture"] != fixture or config["interval"] != TICK
            or m["swap"] or m["waypoints"] != [0, 1] or m["map"] != "PCOFDUNE.MAP"
            or not config["record_economy"] or m["outcome"] not in OUTCOMES):
        raise ValueError("unexpected intervention")
    ablated = config["ablate"]
    if ablated not in ([], ["infiltration"]):
        raise ValueError("multiple interventions")
    meta = dict(fixture=fixture, ablated=bool(ablated), outcome=m["outcome"])
    if m["outcome"] == "invalid":
        return None, dict(meta, evidence="invalid")
    hashes = sorted((Path(k.replace(chr(92), "/")).name, v) for k, v in config["sha256"].items())
    if not {"fixture.map", "ares-bot.exe", "rulesmd.ini", "ra-arena-vera.exe"} <= {k for k, _ in hashes}:
        raise ValueError("missing provenance")
    key = [fixture, hashes, [m[k] for k in ("seed", "side", "enemy_side", "planner", "opponent", "style", "free")],
           {k: v for k, v in config.items() if k not in ("sha256", "ablate", "tasks")}]
    return key, dict(meta, **audit(fixture, lines(folder / "ares.tsv"),
                                  lines(folder / "ares.jsonl"), m["samples"]))


def compare(key, result, other_key, other):
    if key is None or key != other_key or result["ablated"] == other["ablated"]:
        raise ValueError("expected a matching pair, changing only infiltration")
    return [result, other] if not result["ablated"] else [other, result]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path, help="one seat directory (e.g. 0000)")
    parser.add_argument("--pair", type=Path, help="same intervention and seed, opposite ablation")
    args = parser.parse_args()
    key, report = check(args.case)
    if args.pair:
        report = compare(key, report, *check(args.pair))
    print(json.dumps(report, ensure_ascii=False))
