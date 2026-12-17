"""Offline prediction-ledger calibration for belief and lanchester predictions."""
import argparse
from bisect import bisect_right
from collections import defaultdict
import gzip
import json
import math
from pathlib import Path
import sys

GAME_KEY = "game_id"
DEFAULT_VAL_FRAC = 0.25


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def split_by_game(rows, val_frac=DEFAULT_VAL_FRAC, game_key=GAME_KEY):
    """Deterministic game-level train/validation split.

    Game ids are compared as strings and sorted. With N >= 2 games and val_frac > 0 the
    k = min(N - 1, max(1, round(N * val_frac))) validation games are the evenly spaced
    sorted positions N // (2k) + i * (N // k) for i = 0..k-1, so no seed is needed and every
    row of a game stays on one side. Otherwise nothing is held out: every row is train and
    ``held_out`` is False with a ``reason``.

    Returns (train_rows, val_rows, info).
    """
    check(0.0 <= val_frac <= 1.0, "val_frac must be within [0, 1]")
    games = sorted({str(r[game_key]) for r in rows if r.get(game_key) is not None})
    info = {
        "game_key": game_key,
        "val_frac": float(val_frac),
        "n_games": len(games),
        "train_games": games,
        "val_games": [],
        "held_out": False,
        "reason": None,
    }
    reason = None
    if not rows:
        reason = "no rows"
    elif any(r.get(game_key) is None for r in rows):
        reason = f"{game_key} missing on some rows"
    elif len(games) < 2:
        reason = "fewer than 2 games"
    elif val_frac <= 0.0:
        reason = "in-sample split requested"
    if reason is None:
        n = len(games)
        k = min(n - 1, max(1, int(round(n * val_frac))))
        val_idx = {n // (2 * k) + i * (n // k) for i in range(k)}
        info["val_games"] = [g for i, g in enumerate(games) if i in val_idx]
        info["train_games"] = [g for i, g in enumerate(games) if i not in val_idx]
        info["held_out"] = True
    else:
        info["reason"] = reason
    val_set = set(info["val_games"])
    train_rows = [r for r in rows if str(r.get(game_key)) not in val_set]
    val_rows = [r for r in rows if str(r.get(game_key)) in val_set]
    return train_rows, val_rows, info


def _read_jsonl(path):
    rows = []
    opener = gzip.open if path.suffix == ".gz" else Path.open
    with opener(path, "rb") as stream:
        for raw in stream:
            line = raw.decode("utf-8-sig").strip()
            if line:
                rows.append(json.loads(line))
    return rows


def _sigmoid(z):
    if z >= 0.0:
        return 1.0 / (1.0 + math.exp(-min(z, 500.0)))
    ez = math.exp(max(z, -500.0))
    return ez / (1.0 + ez)


def brier_score(probs, labels):
    check(len(probs) == len(labels) and len(probs) > 0, "empty or mismatched inputs")
    return sum((float(p) - float(y)) ** 2 for p, y in zip(probs, labels)) / len(probs)


def ece_score(probs, labels, bins=10):
    check(len(probs) == len(labels) and len(probs) > 0, "empty or mismatched inputs")
    check(bins >= 1, "bins must be >= 1")
    counts = [0] * bins
    sum_p = [0.0] * bins
    sum_y = [0.0] * bins
    for p, y in zip(probs, labels):
        pf = min(1.0, max(0.0, float(p)))
        b = min(bins - 1, int(pf * bins))
        counts[b] += 1
        sum_p[b] += pf
        sum_y[b] += float(y)
    n = len(probs)
    return sum(
        (counts[b] / n) * abs((sum_y[b] / counts[b]) - (sum_p[b] / counts[b]))
        for b in range(bins)
        if counts[b] > 0
    )


def rmse(preds, targets):
    check(len(preds) == len(targets) and len(preds) > 0, "empty or mismatched inputs")
    return math.sqrt(sum((float(p) - float(y)) ** 2 for p, y in zip(preds, targets)) / len(preds))


def _mae(preds, targets):
    return sum(abs(float(p) - float(y)) for p, y in zip(preds, targets)) / len(preds)


def _r2(preds, targets):
    n = len(targets)
    mean_y = sum(float(y) for y in targets) / n
    ss_tot = sum((float(y) - mean_y) ** 2 for y in targets)
    ss_res = sum((float(y) - float(p)) ** 2 for p, y in zip(preds, targets))
    if ss_tot <= 1e-15:
        return 1.0 if ss_res <= 1e-15 else 0.0
    return 1.0 - (ss_res / ss_tot)


def fit_isotonic(scores, labels):
    """Exact Pool Adjacent Violators Algorithm (PAVA) for non-decreasing probability calibration."""
    check(len(scores) == len(labels) and len(scores) > 0, "empty or mismatched inputs")
    grouped = defaultdict(lambda: [0.0, 0])
    for s, y in zip(scores, labels):
        sf = float(s)
        grouped[sf][0] += float(y)
        grouped[sf][1] += 1

    blocks = []
    for x in sorted(grouped):
        sum_y, count = grouped[x]
        blocks.append([x, x, sum_y, count])
        while len(blocks) >= 2:
            prev = blocks[-2]
            curr = blocks[-1]
            if (prev[2] / prev[3]) > (curr[2] / curr[3]):
                prev[1] = curr[1]
                prev[2] += curr[2]
                prev[3] += curr[3]
                blocks.pop()
            else:
                break

    cal_bins = [
        {
            "min_x": b[0],
            "max_x": b[1],
            "prob": min(1.0, max(0.0, b[2] / b[3])),
            "count": b[3],
        }
        for b in blocks
    ]
    return {"kind": "isotonic", "bins": cal_bins}


def apply_isotonic(cal, score):
    """Evaluate a fitted PAVA isotonic calibration model at score."""
    bins = cal["bins"]
    check(bins, "empty isotonic calibrator")
    x = float(score)
    if x <= bins[0]["max_x"]:
        return bins[0]["prob"]
    if x >= bins[-1]["min_x"]:
        return bins[-1]["prob"]
    max_xs = [b["max_x"] for b in bins]
    idx = bisect_right(max_xs, x)
    # bins[idx - 1]["max_x"] <= x < bins[idx]["max_x"]
    if x >= bins[idx]["min_x"]:
        return bins[idx]["prob"]
    left = bins[idx - 1]
    right = bins[idx]
    span = right["min_x"] - left["max_x"]
    if span <= 1e-15:
        return right["prob"]
    t = (x - left["max_x"]) / span
    return min(1.0, max(0.0, left["prob"] + t * (right["prob"] - left["prob"])))


def fit_platt(scores, labels, l2=1e-2):
    """Fit 1D logistic calibration sigma(a * score + b) via damped Newton-Raphson."""
    check(len(scores) == len(labels) and len(scores) > 0, "empty or mismatched inputs")
    xs = [float(s) for s in scores]
    ys = [float(y) for y in labels]
    n = len(xs)
    mean_y = min(1.0 - 1e-4, max(1e-4, sum(ys) / n))
    a = 1.0
    b = math.log(mean_y / (1.0 - mean_y)) - 0.5
    reg = float(l2)

    def objective(ca, cb):
        loss = 0.5 * reg * (ca * ca)
        for x, y in zip(xs, ys):
            z = ca * x + cb
            # stable log(1 + exp(z)) - y * z
            if z >= 0.0:
                loss += z + math.log1p(math.exp(-min(z, 500.0))) - y * z
            else:
                loss += math.log1p(math.exp(max(z, -500.0))) - y * z
        return loss

    cur_loss = objective(a, b)
    for _ in range(40):
        ga = reg * a
        gb = 0.0
        haa = reg + 1e-8
        hab = 0.0
        hbb = 1e-8
        for x, y in zip(xs, ys):
            p = _sigmoid(a * x + b)
            diff = p - y
            w = p * (1.0 - p)
            ga += diff * x
            gb += diff
            haa += w * x * x
            hab += w * x
            hbb += w
        det = haa * hbb - hab * hab
        if det <= 1e-15:
            break
        da = (hbb * ga - hab * gb) / det
        db = (-hab * ga + haa * gb) / det
        if abs(da) < 1e-9 and abs(db) < 1e-9:
            break
        step = 1.0
        while step >= 1e-4:
            na, nb = a - step * da, b - step * db
            new_loss = objective(na, nb)
            if new_loss <= cur_loss + 1e-12:
                a, b, cur_loss = na, nb, new_loss
                break
            step *= 0.5
    return {"kind": "platt", "a": a, "b": b}


def apply_platt(cal, score):
    return _sigmoid(float(cal["a"]) * float(score) + float(cal["b"]))


def _regression_metrics(preds, targets):
    return {
        "n": len(preds),
        "rmse": rmse(preds, targets),
        "mae": _mae(preds, targets),
        "r2": _r2(preds, targets),
    }


def _fit_linear_1d(train_pts, val_pts=None):
    """Fit y = a * x + b on train_pts; score raw and calibrated predictions on train and held-out points."""
    val_pts = list(val_pts or [])
    xs = [p[0] for p in train_pts]
    ys = [p[1] for p in train_pts]
    n = len(xs)
    check(n > 0, "empty regression data")
    mx = sum(xs) / n
    my = sum(ys) / n
    sxx = sum((x - mx) ** 2 for x in xs)
    sxy = sum((x - mx) * (y - my) for x, y in zip(xs, ys))
    if sxx <= 1e-12:
        a = 0.0
        b = my
    else:
        a = sxy / sxx
        b = my - a * mx
    held = bool(val_pts)
    return {
        "held_out": held,
        "n": n + len(val_pts),
        "n_train": n,
        "n_val": len(val_pts),
        "slope": a,
        "intercept": b,
        "raw": {
            "train": _regression_metrics(xs, ys),
            "val": _regression_metrics([p[0] for p in val_pts], [p[1] for p in val_pts]) if held else None,
        },
        "cal": {
            "train": _regression_metrics([a * x + b for x in xs], ys),
            "val": _regression_metrics([a * p[0] + b for p in val_pts], [p[1] for p in val_pts]) if held else None,
        },
    }


def _belief_pairs(rows, pk, tk):
    return [
        (float(r[pk]), float(r[tk]))
        for r in rows
        if r.get(pk) is not None and r.get(tk) is not None
    ]


def _belief_summary(rows, val_frac=DEFAULT_VAL_FRAC):
    """Linear calibration per quantity, fitted on train games and scored on train and held-out games."""
    pairs = {
        "hidden_army": ("pred_hidden_army", "true_hidden_army"),
        "cash": ("pred_cash", "true_cash"),
        # Income must be scored against the cash that arrived (credits delta plus spending),
        # never against the spend delta alone: an opponent that banks its income would make
        # a correct income prediction look wrong.
        "income900": ("pred_income900", "true_income900"),
    }
    train_rows, val_rows, _ = split_by_game(rows, val_frac)
    out = {}
    for name, (pk, tk) in pairs.items():
        all_pts = _belief_pairs(rows, pk, tk)
        train_pts = _belief_pairs(train_rows, pk, tk)
        val_pts = _belief_pairs(val_rows, pk, tk)
        if not all_pts:
            out[name] = None
        elif not train_pts:
            # No usable train rows for this quantity: report in-sample only (held_out False).
            out[name] = _fit_linear_1d(all_pts)
        else:
            out[name] = _fit_linear_1d(train_pts, val_pts)
        if out[name] is not None:
            out[name]["target"] = tk
    return out


def calibrate_belief(rows, val_frac=DEFAULT_VAL_FRAC):
    """Fit linear calibration and compute RMSE/MAE/R^2 for belief predictions.

    ``overall`` is fitted on the train games of ``split`` and reports ``train`` and ``val``
    metrics; ``stratified`` entries stay in-sample per stratum and carry ``held_out: False``.
    """
    overall = _belief_summary(rows, val_frac)
    strata = defaultdict(list)
    for r in rows:
        strata[f"{r.get('side')}|{r.get('opponent')}"].append(r)
    return {
        "split": split_by_game(rows, val_frac)[2],
        "overall": overall,
        "stratified": {k: _belief_summary(v, val_frac=0.0) for k, v in sorted(strata.items())},
    }


def _lanchester_usable(rows):
    return [
        r
        for r in rows
        if r.get("win_prob_bps") is not None and r.get("actual_won_trade") is not None
    ]


def _lanchester_pts(rows):
    return [
        (min(1.0, max(0.0, float(r["win_prob_bps"]) / 10000.0)), int(r["actual_won_trade"]))
        for r in _lanchester_usable(rows)
    ]


def _classification_metrics(probs, labels):
    return {
        "n": len(probs),
        "brier": brier_score(probs, labels),
        "ece": ece_score(probs, labels),
    }


def _lanchester_summary(rows, val_frac=DEFAULT_VAL_FRAC):
    """Platt/isotonic calibration fitted on train games and scored on train and held-out games."""
    if not _lanchester_usable(rows):
        return None
    train_rows, val_rows, split = split_by_game(_lanchester_usable(rows), val_frac)
    sides = (("train", _lanchester_pts(train_rows)), ("val", _lanchester_pts(val_rows)))
    probs = [p for p, _ in sides[0][1]]
    labels = [y for _, y in sides[0][1]]
    platt = fit_platt(probs, labels)
    iso = fit_isotonic(probs, labels)

    def scored(apply_cal):
        out = {}
        for name, pts in sides:
            if not pts:
                out[name] = None
                continue
            p = [x for x, _ in pts]
            y = [v for _, v in pts]
            if apply_cal is not None:
                p = [apply_cal(x) for x in p]
            out[name] = _classification_metrics(p, y)
        return out

    n_total = len(sides[0][1]) + len(sides[1][1])
    return {
        "held_out": split["held_out"],
        "n": n_total,
        "n_train": len(sides[0][1]),
        "n_val": len(sides[1][1]),
        "positive_rate": sum(y for _, pts in sides for _, y in pts) / n_total,
        "raw": scored(None),
        "platt": {"model": platt, **scored(lambda x: apply_platt(platt, x))},
        "isotonic": {"model": iso, **scored(lambda x: apply_isotonic(iso, x))},
    }


def calibrate_lanchester(rows, val_frac=DEFAULT_VAL_FRAC):
    """Compute raw, Platt, and Isotonic calibration metrics for Lanchester predictions.

    ``overall`` is fitted on the train games of ``split`` and reports ``train`` and ``val``
    metrics; ``stratified`` entries stay in-sample per stratum and carry ``held_out: False``.
    """
    overall = _lanchester_summary(rows, val_frac)
    strata = defaultdict(list)
    for r in rows:
        strata[f"{r.get('side')}|{r.get('opponent')}"].append(r)
    return {
        "split": split_by_game(_lanchester_usable(rows), val_frac)[2],
        "overall": overall,
        "stratified": {
            k: res
            for k, v in sorted(strata.items())
            if (res := _lanchester_summary(v, val_frac=0.0)) is not None
        },
    }


def parse_args(argv):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    for name in ("belief", "lanchester"):
        sp = sub.add_parser(name, help=f"Calibrate {name} predictions")
        sp.add_argument("input_jsonl", type=Path)
        sp.add_argument("--out", type=Path)
        sp.add_argument(
            "--val-frac", type=float, default=DEFAULT_VAL_FRAC,
            help="Fraction of games held out for validation metrics (default 0.25; 0 disables)",
        )
    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    rows = _read_jsonl(args.input_jsonl)
    if args.cmd == "belief":
        report = calibrate_belief(rows, val_frac=args.val_frac)
    else:
        report = calibrate_lanchester(rows, val_frac=args.val_frac)
    text = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.write_text(text, encoding="utf-8")
    print(text, end="")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, json.JSONDecodeError) as err:
        sys.exit(f"calibrate failed: {err}")
