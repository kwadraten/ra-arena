"""Audit the opponent belief ledger against referee snapshots and Ares observations.

Rebuilds the labels with the referee's pricing (full rules Cost for non-building
units), the referee snapshots (positions.jsonl) and the Ares observation stream
(ares.tap.in.gz), then compares them with the model predictions recorded in
ares.learn.jsonl(.gz). Learn steps are aligned to the first snapshot at or after
the step frame within --tolerance frames, the same rule dataset.py uses.

python -B belief_audit.py audit runs/<run> [game or run dirs...] --rules ini/rulesmd.ini [--out runs/<audit>.json]
"""
import argparse
from bisect import bisect_left
import gzip
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[5]
WINDOW = 900
BUILDING_CATEGORIES = ("building", "defense")


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def load_costs(path):
    """Parse section Cost= values from a rules INI. Section names keep their case."""
    costs = {}
    section = None
    with Path(path).open(encoding="latin-1") as stream:
        for raw in stream:
            line = raw.split(";", 1)[0].strip()
            if not line:
                continue
            if line.startswith("[") and line.endswith("]"):
                section = line[1:-1].strip()
                continue
            if section is None or "=" not in line:
                continue
            key, value = line.split("=", 1)
            if key.strip().lower() != "cost":
                continue
            try:
                costs[section] = int(value.strip())
            except ValueError:
                continue
    return costs


def _read_optional_jsonl(path, gz=False):
    if not path.is_file():
        return None
    opener = (lambda p: gzip.open(p, "rt", encoding="utf-8-sig")) if gz else (lambda p: p.open(encoding="utf-8-sig"))
    rows = []
    with opener(path) as stream:
        for raw in stream:
            line = raw.strip()
            if not line:
                continue
            obj = json.loads(line)
            if isinstance(obj, dict) and obj.get("truncated") is True:
                continue
            rows.append(obj)
    return rows


def read_learn(game_dir):
    for name in ("ares.learn.jsonl.gz", "ares.learn.jsonl"):
        rows = _read_optional_jsonl(game_dir / name, gz=name.endswith(".gz"))
        if rows is not None:
            return rows
    raise FileNotFoundError(f"missing ares.learn.jsonl(.gz) in {game_dir}")


def read_snapshots(game_dir):
    snaps = _read_optional_jsonl(game_dir / "positions.jsonl") or _read_optional_jsonl(game_dir / "positions.jsonl.gz")
    if snaps is None:
        raise FileNotFoundError(f"missing positions.jsonl(.gz) in {game_dir}")
    snaps.sort(key=lambda s: int(s["frame"]))
    return snaps


def read_observations(game_dir):
    path = game_dir / "ares.tap.in.gz"
    if not path.is_file():
        path = game_dir / "ares.tap.in"
    if not path.is_file():
        raise FileNotFoundError(f"missing ares.tap.in.gz in {game_dir}")
    by_frame = {}
    opener = gzip.open if path.suffix == ".gz" else Path.open
    with opener(path, "rt", encoding="utf-8-sig") as stream:
        for raw in stream:
            line = raw.strip()
            if not line or line == "BOOT":
                continue
            frame = json.loads(line)
            by_frame[int(frame["frame"])] = frame
    return by_frame


def unit_objects(objects):
    return [o for o in objects if o[5] not in BUILDING_CATEGORIES]


def unit_value(objects, costs):
    """Referee unitValue: full rules Cost of each non-building object; unknown types count 0."""
    return sum(costs.get(o[0], 0) for o in objects)


def visible_unit_value(observation, costs):
    return sum(
        costs.get(e["type"], 0)
        for e in observation.get("enemies") or []
        if e.get("category") not in BUILDING_CATEGORIES and e.get("owner") != "Neutral"
    )


def align_steps(rows, snap_frames, tolerance=64):
    """Pair each learn step with the first snapshot at or after its frame."""
    aligned = []
    for row in rows:
        if not isinstance(row, dict) or "frame" not in row:
            continue
        frame = int(row["frame"])
        idx = bisect_left(snap_frames, frame)
        if idx < len(snap_frames) and snap_frames[idx] - frame <= tolerance:
            aligned.append((row, idx))
    return aligned


def pricing_check(snaps, costs):
    checked = 0
    matched = 0
    unknown = set()
    mismatches = []
    for snap in snaps:
        for seat, player in (snap.get("players") or {}).items():
            objects = player.get("objects") or []
            for o in unit_objects(objects):
                if o[0] not in costs:
                    unknown.add(o[0])
            calc = unit_value(unit_objects(objects), costs)
            ref = int(((player.get("stats") or {}).get("unitValue")) or 0)
            checked += 1
            if calc == ref:
                matched += 1
            elif len(mismatches) < 8:
                mismatches.append({"frame": int(snap["frame"]), "seat": seat, "calc": calc, "ref": ref})
    return {"checked": checked, "matched": matched, "unknown_types": sorted(unknown), "mismatches": mismatches}


def _mean(values):
    return int(round(sum(values) / len(values))) if values else None


def audit_game(game_dir, costs, foe_seat="p2", tolerance=64):
    game_dir = Path(game_dir)
    rows = read_learn(game_dir)
    snaps = read_snapshots(game_dir)
    observations = read_observations(game_dir)
    snap_frames = [int(s["frame"]) for s in snaps]

    observed_types = {}
    seen = set()
    for frame in sorted(observations):
        for e in observations[frame].get("enemies") or []:
            if e.get("category") not in BUILDING_CATEGORIES and e.get("owner") != "Neutral":
                seen.add(e["type"])
        observed_types[frame] = frozenset(seen)

    aligned = align_steps(rows, snap_frames, tolerance)
    hidden_true, hidden_pred, never_true, cash_true, cash_pred = [], [], [], [], []
    zero_while_positive = 0
    tiers = []
    cap_true, cap_pred, inc_true, inc_pred = [], [], [], []
    for row, idx in aligned:
        frame = int(row["frame"])
        snap = snaps[idx]
        foe = (snap.get("players") or {}).get(foe_seat)
        observation = observations.get(frame)
        belief = (row.get("predictions") or {}).get("belief")
        if foe is None or observation is None or not isinstance(belief, dict):
            continue
        stats = foe.get("stats") or {}
        foe_units = unit_objects(foe.get("objects") or [])
        true_hidden = max(0, int(stats.get("unitValue", 0)) - visible_unit_value(observation, costs))
        pred_hidden = int(belief.get("expected_hidden_army", 0))
        hidden_true.append(true_hidden)
        hidden_pred.append(pred_hidden)
        if true_hidden > 0 and pred_hidden == 0:
            zero_while_positive += 1
        known = observed_types.get(frame, frozenset())
        never_true.append(sum(costs.get(o[0], 0) for o in foe_units if o[0] not in known))
        cash_true.append(int(foe.get("credits", 0)))
        cash_pred.append(int(belief.get("expected_cash", 0)))
        tiers.append(int(belief.get("dominant_tier", 0)))

        target = int(snap["frame"]) + WINDOW
        nxt = bisect_left(snap_frames, target)
        if nxt < len(snap_frames) and snap_frames[nxt] == target:
            later = (snaps[nxt].get("players") or {}).get(foe_seat)
            if later is not None:
                before_made = stats.get("producedByType") or {}
                after_made = (later.get("stats") or {}).get("producedByType") or {}
                produced = sum(
                    (int(count) - int(before_made.get(name, 0))) * costs.get(name, 0)
                    for name, count in after_made.items()
                )
                later_stats = later.get("stats") or {}
                income = max(
                    0,
                    int(later.get("credits", 0)) - int(foe.get("credits", 0))
                    + int(later_stats.get("spent", 0)) - int(stats.get("spent", 0)),
                )
                cap_true.append(produced)
                cap_pred.append(int(belief.get("expected_capacity900", 0)))
                inc_true.append(income)
                inc_pred.append(int(belief.get("expected_income900", 0)))

    hidden = {
        "steps": len(hidden_true),
        "true_mean": _mean(hidden_true),
        "pred_mean": _mean(hidden_pred),
        "bias": _mean([p - t for p, t in zip(hidden_pred, hidden_true)]),
        "pred_zero_while_true_positive": zero_while_positive,
    }
    return {
        "game": str(game_dir),
        "steps": len(aligned),
        "pricing": pricing_check(snaps, costs),
        "hidden_now": hidden,
        "hidden_never": {"steps": len(never_true), "true_mean": _mean(never_true)},
        "capacity900": {
            "steps": len(cap_true),
            "true_mean": _mean(cap_true),
            "pred_mean": _mean(cap_pred),
            "bias": _mean([p - t for p, t in zip(cap_pred, cap_true)]),
        },
        "cash": {"steps": len(cash_true), "true_mean": _mean(cash_true), "pred_mean": _mean(cash_pred)},
        "income900": {
            "steps": len(inc_true),
            "true_mean": _mean(inc_true),
            "pred_mean": _mean(inc_pred),
            "bias": _mean([p - t for p, t in zip(inc_pred, inc_true)]),
        },
        "tier": {"first": tiers[0] if tiers else None, "last": tiers[-1] if tiers else None, "observed": sorted(set(tiers))},
    }


def game_dirs(target):
    target = Path(target)
    if (target / "ares.learn.jsonl.gz").is_file() or (target / "ares.learn.jsonl").is_file():
        return [target]
    found = []
    for child in sorted(target.iterdir()):
        if child.is_dir() and ((child / "ares.learn.jsonl.gz").is_file() or (child / "ares.learn.jsonl").is_file()):
            found.append(child)
    return found


def audit_targets(targets, costs, foe_seat="p2", tolerance=64):
    games = []
    for target in targets:
        for gdir in game_dirs(target):
            result = audit_game(gdir, costs, foe_seat=foe_seat, tolerance=tolerance)
            if result["steps"] > 0:
                games.append(result)
    check(games, "no game with learn log, snapshots and observation stream found")
    return {"schema": 1, "window_frames": WINDOW, "tolerance": tolerance, "games": games}


def parse_args(argv):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("audit", help="Recompute belief labels and compare with recorded predictions")
    a.add_argument("targets", nargs="+", type=Path)
    a.add_argument("--rules", type=Path, default=ROOT / "ini" / "rulesmd.ini")
    a.add_argument("--foe-seat", default="p2")
    a.add_argument("--tolerance", type=int, default=64)
    a.add_argument("--out", type=Path, default=None)
    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.cmd != "audit":
        raise ValueError(f"unknown command: {args.cmd}")
    costs = load_costs(args.rules)
    payload = audit_targets(args.targets, costs, foe_seat=args.foe_seat, tolerance=args.tolerance)
    text = json.dumps(payload, indent=2) + "\n"
    if args.out is not None:
        check(not args.out.exists(), f"output already exists: {args.out}")
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text, encoding="utf-8", newline="\n")
    sys.stdout.write(text)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, json.JSONDecodeError) as err:
        sys.exit(f"belief_audit failed: {err}")
