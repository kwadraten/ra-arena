"""Read-only YR fixture checks and optional public-ledger review. See RESERVE.md."""
import argparse
import json
from pathlib import Path

from check_prism import TICK, analyze, lines, profile, read_sections

GUNS = ("GAPILL", "NALASR")


def power(assets):
    result = {}
    for code, x, y, hp, nominal, *_ in assets:
        if nominal > 0 and isinstance(hp, int) and 0 <= hp <= 100:
            bound = nominal * max(2 * hp - 5, 0) // 200
            if bound:
                result.setdefault((code, x, y), bound)
    return result


def slack(previous, current):
    if previous["output"] <= 0 or current["output"] != 0 or current["drain"] <= 0:
        return None
    old, new = power(previous["assets"]), power(current["assets"])
    kept = sum(new[k] for k in new.keys() & old.keys())
    if not kept:
        return None
    added = sum(new[k] for k in new.keys() - old.keys())
    return min(kept, previous["output"]) + added - current["drain"]


def episodes(folder):
    path = folder / "ares.jsonl"
    report = analyze(lines(folder / "ares.tsv"), lines(path))
    starts = {e["start"]: e for e in report["zero_output"]}
    previous = None
    for line in lines(path):
        row = json.loads(line)
        if row["frame"] in starts:
            grid = None
            if previous and previous["frame"] + TICK == row["frame"]:
                grid = slack(previous["ledger"], row["ledger"])
            yield dict(starts[row["frame"]], opening_margin=grid)
        previous = row


def ring(rect, cell, adjacent):
    x, y, w, h = rect
    u, v = cell
    gap = max(x - u, u - (x + w - 1), y - v, v - (y + h - 1))
    return w > 0 and h > 0 and 0 < gap <= adjacent + 1


def online(section, low):
    flagged = section.get("Powered", "no").lower() in {"yes", "true", "1"}
    return not (low and flagged and int(section.get("Power", 0)) < 0)


def survives(short_game, counted, base_units, other_units):
    return counted > 0 or base_units > 0 or (not short_game and other_units > 0)


def interval(hit, group):
    if group <= 0:
        raise ValueError("invalid group size")
    return [(hits - 1) // group * hit["reload"] for hits in hit["hit_bounds"]]


def summary(ini):
    sites = {}
    for name in (*GUNS, "NABNKR", "NATBNK", "YAGGUN"):
        cfg = ini[name]
        sites[name] = dict(combat=cfg["BuildCat"] == "Combat",
                           placed_gap=int(cfg["Adjacent"]) + 1,
                           low_power_gate=online(cfg, True), cost=int(cfg["Cost"]))
    pairs = [(a, b) for a in GUNS for b in
             ("ENGINEER", "SENGINEER", "YENGINEER", "HTK", "FV", "HTNK", "MTNK")]
    pairs += [(a, b) for a in ("HTNK", "MTNK", "LTNK") for b in
              ("NAPOWR", "GAPOWR", "NAWEAP", "GAWEAP", "GAPILE", "NACNST")]
    windows = {}
    for a, b in pairs:
        hit = profile(ini, a, b)
        windows[f"{a}->{b}"] = [interval(hit, n) for n in ((1,) if a in GUNS else (1, 2, 3))]
    return dict(sites=sites, direct_frames=windows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rules", type=Path)
    parser.add_argument("matches", nargs="*", type=Path)
    args = parser.parse_args()
    result = summary(read_sections(args.rules.read_text(encoding="latin1")))
    result["episodes"] = [list(episodes(p)) for p in args.matches]
    print(json.dumps(result, indent=2))
