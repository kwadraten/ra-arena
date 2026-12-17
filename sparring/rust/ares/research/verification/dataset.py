"""Offline dataset builder joining summary.json, ares.learn.jsonl(.gz), and positions.jsonl(.gz)."""
import argparse
from bisect import bisect_left
import gzip
import json
from pathlib import Path
import sys

VALID_OUTCOMES = ("win", "loss", "draw", "timeout")
OUTCOME_Y_WIN = {"win": 1.0, "loss": 0.0, "draw": 0.5}
STATE_KEYS = (
    "cash",
    "power_gen",
    "power_use",
    "own_units",
    "own_buildings",
    "own_harvesters",
    "own_tanks",
    "own_infantry",
    "own_aircraft",
    "own_unit_value",
    "own_building_value",
    "own_bases",
    "vis_enemy_units",
    "vis_enemy_buildings",
    "vis_enemy_value",
    "ores_visible",
    "gems_visible",
    "orders_count",
)
DEFAULT_SNAP_TOLERANCE = 64
ROOT = Path(__file__).resolve().parents[5]
DEFAULT_RULES_PATH = ROOT / "ini" / "rulesmd.ini"
BUILDING_CATEGORIES = ("building", "defense")


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def _resolve_optional(candidates):
    for path in candidates:
        if path.is_file():
            return path
    return None


def read_json(path):
    with path.open("rb") as f:
        return json.loads(f.read().decode("utf-8-sig"))


def read_jsonl(path):
    """Read JSON lines from a plain or .gz file, skipping blank lines and truncated sentinels."""
    rows = []
    opener = gzip.open if path.suffix == ".gz" else Path.open
    with opener(path, "rb") as stream:
        for raw in stream:
            line = raw.decode("utf-8-sig").strip()
            if not line:
                continue
            obj = json.loads(line)
            if isinstance(obj, dict) and obj.get("truncated") is True:
                continue
            rows.append(obj)
    return rows


def write_jsonl(path, rows):
    with path.open("w", encoding="utf-8", newline="\n") as f:
        for row in rows:
            f.write(json.dumps(row, separators=(",", ":")) + "\n")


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


def read_observations(game_dir):
    """Read Ares tick observations keyed by frame; None when the tap stream is absent."""
    game_dir = Path(game_dir)
    path = None
    for name in ("ares.tap.in.gz", "ares.tap.in"):
        if (game_dir / name).is_file():
            path = game_dir / name
            break
    if path is None:
        return None
    opener = gzip.open if path.suffix == ".gz" else Path.open
    by_frame = {}
    with opener(path, "rb") as stream:
        for raw in stream:
            line = raw.decode("utf-8-sig").strip()
            if not line or line == "BOOT":
                continue
            observation = json.loads(line)
            if isinstance(observation, dict) and observation.get("truncated") is True:
                continue
            if isinstance(observation, dict) and "frame" in observation:
                by_frame[int(observation["frame"])] = observation
    return by_frame


def visible_enemy_unit_value(observation, costs):
    """Full rules Cost of visible non-building enemy objects (same scope as the referee)."""
    return sum(
        costs.get(e.get("type"), 0)
        for e in observation.get("enemies") or []
        if e.get("category") not in BUILDING_CATEGORIES and e.get("owner") != "Neutral"
    )


def _find_snap_at_or_after(snaps, snap_frames, target_frame, tolerance):
    if not snaps:
        return None
    idx = bisect_left(snap_frames, target_frame)
    if idx < len(snaps) and snap_frames[idx] - target_frame <= tolerance:
        return snaps[idx]
    return None


def _player_assets(player):
    stats = player.get("stats") or {}
    credits_ = int(player.get("credits", 0))
    unit_val = int(stats.get("unitValue", 0))
    bldg_val = int(stats.get("buildingValue", 0))
    spent = int(stats.get("spent", 0))
    return credits_, unit_val, bldg_val, spent


def _snap_features(own_p, foe_p):
    own_c, own_u, own_b, own_s = _player_assets(own_p)
    foe_c, foe_u, foe_b, foe_s = _player_assets(foe_p)
    own_total = own_c + own_u + own_b
    foe_total = foe_c + foe_u + foe_b
    return {
        "snap_own_credits": own_c,
        "snap_own_unit_value": own_u,
        "snap_own_building_value": own_b,
        "snap_own_spent": own_s,
        "snap_foe_credits": foe_c,
        "snap_foe_unit_value": foe_u,
        "snap_foe_building_value": foe_b,
        "snap_foe_spent": foe_s,
        "snap_credits_diff": own_c - foe_c,
        "snap_unit_value_diff": own_u - foe_u,
        "snap_building_value_diff": own_b - foe_b,
        "snap_total_value_diff": own_total - foe_total,
        "snap_spent_diff": own_s - foe_s,
    }


def _net_asset_advantage(snap, own_seat, foe_seat):
    players = snap.get("players") or {}
    own_c, own_u, own_b, _ = _player_assets(players[own_seat])
    foe_c, foe_u, foe_b, _ = _player_assets(players[foe_seat])
    return (own_c + own_u + own_b) - (foe_c + foe_u + foe_b)


def _value_loss(snap0, snap1, seat):
    p0 = (snap0.get("players") or {})[seat]
    p1 = (snap1.get("players") or {})[seat]
    _, u0, b0, s0 = _player_assets(p0)
    _, u1, b1, s1 = _player_assets(p1)
    d_spent = max(0, s1 - s0)
    return max(0, (u0 + b0) + d_spent - (u1 + b1))


def _game_id_from_meta(game_dir, meta_row):
    if meta_row.get("id") is not None:
        return str(meta_row["id"])
    if meta_row.get("index") is not None:
        return f"{int(meta_row['index']):04d}"
    return game_dir.name


def build_game(game_dir, meta_row, horizons=(450, 900, 1800), stride=1, snap_tolerance=DEFAULT_SNAP_TOLERANCE, costs=None):
    """Build value, belief, lanchester, and director records for a single game directory."""
    check(stride >= 1, "stride must be >= 1")
    game_dir = Path(game_dir)
    learn_path = _resolve_optional((game_dir / "ares.learn.jsonl", game_dir / "ares.learn.jsonl.gz"))
    if learn_path is None:
        raise FileNotFoundError(f"missing ares.learn.jsonl(.gz) in {game_dir}")

    steps = read_jsonl(learn_path)
    pos_path = _resolve_optional((
        game_dir / "positions.jsonl",
        game_dir / "positions.jsonl.gz",
        game_dir / "match" / "positions.jsonl",
        game_dir / "match" / "positions.jsonl.gz",
    ))
    snaps = read_jsonl(pos_path) if pos_path is not None else []
    snaps.sort(key=lambda s: int(s["frame"]))
    snap_frames = [int(s["frame"]) for s in snaps]
    observations = read_observations(game_dir)

    own_seat = "p1"
    foe_seat = "p2"
    game_id = _game_id_from_meta(game_dir, meta_row)
    outcome = meta_row.get("outcome")
    y_win = OUTCOME_Y_WIN.get(outcome)
    map_name = meta_row.get("map")
    side = meta_row.get("side")
    enemy_side = meta_row.get("enemy_side")
    opponent = meta_row.get("opponent")
    seed = meta_row.get("seed")

    value_rows = []
    belief_rows = []
    lanchester_rows = []
    director_rows = []

    for idx, step in enumerate(steps):
        if idx % stride != 0:
            continue
        if not isinstance(step, dict) or "frame" not in step or "state" not in step:
            continue
        frame = int(step["frame"])
        state = step["state"]
        preds = step.get("predictions") or {}

        snap_t = _find_snap_at_or_after(snaps, snap_frames, frame, snap_tolerance)
        snap_horizons = {
            h: _find_snap_at_or_after(snaps, snap_frames, frame + int(h), snap_tolerance)
            for h in horizons
        }
        snap_900 = snap_horizons.get(900)
        if snap_900 is None and 900 not in snap_horizons:
            snap_900 = _find_snap_at_or_after(snaps, snap_frames, frame + 900, snap_tolerance)

        asset_delta_900 = None
        if snap_t is not None and snap_900 is not None:
            asset_delta_900 = _net_asset_advantage(snap_900, own_seat, foe_seat) - _net_asset_advantage(
                snap_t, own_seat, foe_seat
            )
        deltas = {
            str(h): (
                _net_asset_advantage(snap_horizons[h], own_seat, foe_seat)
                - _net_asset_advantage(snap_t, own_seat, foe_seat)
                if (snap_t is not None and snap_horizons[h] is not None)
                else None
            )
            for h in horizons
        }

        features = {k: state[k] for k in STATE_KEYS if k in state}
        features["frame"] = frame
        features["power_balance"] = int(state.get("power_gen", 0)) - int(state.get("power_use", 0))
        features["own_total_value"] = int(state.get("own_unit_value", 0)) + int(state.get("own_building_value", 0))
        features["vis_value_diff"] = int(state.get("own_unit_value", 0)) - int(state.get("vis_enemy_value", 0))

        if snap_t is not None:
            players = snap_t.get("players") or {}
            if own_seat in players and foe_seat in players:
                features.update(_snap_features(players[own_seat], players[foe_seat]))

        value_row = {
            "game_id": game_id,
            "map": map_name,
            "side": side,
            "enemy_side": enemy_side,
            "opponent": opponent,
            "seed": seed,
            "frame": frame,
            "outcome": outcome,
            "y_win": y_win,
            "features": features,
            "future_asset_delta_900": asset_delta_900,
        }
        if horizons != (450, 900, 1800) or len(horizons) > 1:
            value_row["future_asset_deltas"] = deltas
        value_rows.append(value_row)

        if snap_t is not None:
            players = snap_t.get("players") or {}
            foe_p = players.get(foe_seat)
            belief = preds.get("belief")
            if foe_p is not None and isinstance(belief, dict):
                foe_stats = foe_p.get("stats") or {}
                foe_unit_val = int(foe_stats.get("unitValue", 0))
                observation = observations.get(frame) if observations is not None else None
                true_hidden = None
                if costs is not None and observation is not None:
                    vis_unit_val = visible_enemy_unit_value(observation, costs)
                    true_hidden = max(0, foe_unit_val - vis_unit_val)
                true_cash = int(foe_p.get("credits", 0))
                true_spend900 = None
                true_income900 = None
                if snap_900 is not None:
                    foe_p900 = (snap_900.get("players") or {}).get(foe_seat)
                    if foe_p900 is not None:
                        s_t = int(foe_stats.get("spent", 0))
                        s_900 = int((foe_p900.get("stats") or {}).get("spent", 0))
                        true_spend900 = s_900 - s_t
                        # Income is the cash that actually arrived over the window: the credit
                        # delta plus what was spent out of it. Spending is not income, so an
                        # opponent that banks its money must not read as earning nothing.
                        # A balance drained by a money drainer is not negative income.
                        c_t = int(foe_p.get("credits", 0))
                        c_900 = int(foe_p900.get("credits", 0))
                        true_income900 = max(0, (c_900 - c_t) + true_spend900)
                belief_rows.append({
                    "game_id": game_id,
                    "side": side,
                    "opponent": opponent,
                    "frame": frame,
                    "pred_hidden_army": belief.get("expected_hidden_army"),
                    "true_hidden_army": true_hidden,
                    "pred_cash": belief.get("expected_cash"),
                    "true_cash": true_cash,
                    "pred_income900": belief.get("expected_income900"),
                    "true_income900": true_income900,
                    "true_spend900": true_spend900,
                })

            lan_list = preds.get("lanchester") or []
            for entry in lan_list:
                dur = int(entry.get("duration_frames", 0))
                end_target = frame + max(450, dur)
                snap_end = _find_snap_at_or_after(snaps, snap_frames, end_target, max(450, snap_tolerance))
                if snap_end is None:
                    continue
                actual_own_loss = _value_loss(snap_t, snap_end, own_seat)
                actual_enemy_loss = _value_loss(snap_t, snap_end, foe_seat)
                lanchester_rows.append({
                    "game_id": game_id,
                    "side": side,
                    "opponent": opponent,
                    "frame": frame,
                    "end_frame": int(snap_end["frame"]),
                    "context": entry.get("context"),
                    "win_prob_bps": entry.get("win_prob_bps"),
                    "own_rem": entry.get("own_rem"),
                    "enemy_rem": entry.get("enemy_rem"),
                    "duration_frames": dur,
                    "own_val": entry.get("own_val"),
                    "enemy_val": entry.get("enemy_val"),
                    "actual_own_loss": actual_own_loss,
                    "actual_enemy_loss": actual_enemy_loss,
                    "actual_won_trade": 1 if actual_enemy_loss > actual_own_loss else 0,
                })

        director = step.get("director")
        if isinstance(director, dict) and "input" in director:
            dir_row = {
                "game_id": game_id,
                "side": side,
                "opponent": opponent,
                "frame": frame,
                "chosen_idx": director.get("chosen_idx"),
                "posture": director.get("posture"),
                "tau": director.get("tau"),
                "propensity": director.get("propensity"),
                "scores": director.get("scores"),
                "input": director.get("input"),
                "reward_asset_delta_900": asset_delta_900,
                "y_win": y_win,
            }
            for h in horizons:
                dir_row.setdefault(f"reward_asset_delta_{int(h)}", deltas[str(h)])
            director_rows.append(dir_row)

    return {
        "value_rows": value_rows,
        "belief_rows": belief_rows,
        "lanchester_rows": lanchester_rows,
        "director_rows": director_rows,
    }


def build_dataset(run_dirs, out_dir, horizons=(450, 900, 1800), stride=1, snap_tolerance=DEFAULT_SNAP_TOLERANCE, costs=None):
    """Build combined dataset tables from one or more league run directories."""
    run_dirs = [Path(d) for d in run_dirs]
    out_dir = Path(out_dir)
    check(len(run_dirs) >= 1, "at least one RUN_DIR is required")
    check(not out_dir.exists(), f"output directory already exists: {out_dir}")

    value_rows = []
    belief_rows = []
    lanchester_rows = []
    director_rows = []
    games_processed = 0
    games_skipped = 0
    opponent_forfeits_skipped = 0

    disambiguate = len(run_dirs) > 1
    run_names = [d.name for d in run_dirs]
    has_dup_names = len(set(run_names)) != len(run_names)

    for run_idx, run_dir in enumerate(run_dirs):
        summary_path = run_dir / "summary.json"
        check(summary_path.is_file(), f"missing summary.json in {run_dir}")
        summary = read_json(summary_path)
        rows = summary["rows"] if isinstance(summary, dict) else summary
        for meta in rows:
            raw_id = _game_id_from_meta(run_dir, meta)
            game_dir = run_dir / raw_id
            outcome = meta.get("outcome")
            if outcome not in VALID_OUTCOMES or meta.get("opponent_forfeit"):
                games_skipped += 1
                if meta.get("opponent_forfeit"):
                    opponent_forfeits_skipped += 1
                continue
            learn_path = _resolve_optional((game_dir / "ares.learn.jsonl", game_dir / "ares.learn.jsonl.gz"))
            if learn_path is None:
                games_skipped += 1
                continue
            if disambiguate:
                prefix = f"{run_idx}_{run_dir.name}" if has_dup_names else run_dir.name
                meta_adj = dict(meta, id=f"{prefix}/{raw_id}")
            else:
                meta_adj = dict(meta, id=raw_id)
            built = build_game(
                game_dir,
                meta_adj,
                horizons=horizons,
                stride=stride,
                snap_tolerance=snap_tolerance,
                costs=costs,
            )
            if not built["value_rows"]:
                games_skipped += 1
                continue
            value_rows.extend(built["value_rows"])
            belief_rows.extend(built["belief_rows"])
            lanchester_rows.extend(built["lanchester_rows"])
            director_rows.extend(built["director_rows"])
            games_processed += 1

    out_dir.mkdir(parents=True, exist_ok=False)
    write_jsonl(out_dir / "value.jsonl", value_rows)
    write_jsonl(out_dir / "belief.jsonl", belief_rows)
    write_jsonl(out_dir / "lanchester.jsonl", lanchester_rows)
    write_jsonl(out_dir / "director.jsonl", director_rows)

    manifest = {
        "schema": 1,
        "source_runs": [str(d) for d in run_dirs],
        "stride": stride,
        "horizons": list(horizons),
        "games_processed": games_processed,
        "games_skipped": games_skipped,
        "opponent_forfeits_skipped": opponent_forfeits_skipped,
        "counts": {
            "value": len(value_rows),
            "belief": len(belief_rows),
            "lanchester": len(lanchester_rows),
            "director": len(director_rows),
        },
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def parse_args(argv):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="Build offline datasets from league run directories")
    b.add_argument("run_dirs", nargs="+", type=Path)
    b.add_argument("--out", type=Path, required=True)
    b.add_argument("--stride", type=int, default=1)
    b.add_argument("--horizons", type=int, nargs="+", default=[450, 900, 1800])
    b.add_argument("--snap-tolerance", type=int, default=DEFAULT_SNAP_TOLERANCE)
    b.add_argument("--rules", type=Path, default=None,
                   help="Rules INI used to price visible enemy units for true_hidden_army")
    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.cmd == "build":
        rules = args.rules
        if rules is None and DEFAULT_RULES_PATH.is_file():
            rules = DEFAULT_RULES_PATH
        costs = load_costs(rules) if rules is not None else None
        manifest = build_dataset(
            args.run_dirs,
            args.out,
            horizons=tuple(args.horizons),
            stride=args.stride,
            snap_tolerance=args.snap_tolerance,
            costs=costs,
        )
        print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, json.JSONDecodeError) as err:
        sys.exit(f"dataset failed: {err}")
