"""Learned state-value model V(s) in (0, 1) and truncated-game rank-correlation validator."""
import argparse
from collections import defaultdict
import gzip
import json
import math
from pathlib import Path
import random
import sys


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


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


def _log_loss(probs, labels):
    if not probs:
        return None
    eps = 1e-12
    total = 0.0
    for p, y in zip(probs, labels):
        pc = min(1.0 - eps, max(eps, p))
        total -= y * math.log(pc) + (1.0 - y) * math.log(1.0 - pc)
    return total / len(probs)


def _brier(probs, labels):
    if not probs:
        return None
    return sum((p - y) ** 2 for p, y in zip(probs, labels)) / len(probs)


def _ece(probs, labels, bins=10):
    if not probs:
        return None
    counts = [0] * bins
    sum_p = [0.0] * bins
    sum_y = [0.0] * bins
    for p, y in zip(probs, labels):
        b = min(bins - 1, max(0, int(p * bins)))
        counts[b] += 1
        sum_p[b] += p
        sum_y[b] += y
    n = len(probs)
    return sum(
        (counts[b] / n) * abs((sum_y[b] / counts[b]) - (sum_p[b] / counts[b]))
        for b in range(bins)
        if counts[b] > 0
    )


def _roc_auc(probs, labels):
    n = len(probs)
    if n == 0:
        return None
    n_pos = sum(1 for y in labels if y >= 0.5)
    n_neg = n - n_pos
    if n_pos == 0 or n_neg == 0:
        return None
    order = sorted(range(n), key=lambda i: probs[i])
    ranks = [0.0] * n
    i = 0
    while i < n:
        j = i + 1
        while j < n and probs[order[j]] == probs[order[i]]:
            j += 1
        avg_rank = 0.5 * ((i + 1) + j)
        for k in range(i, j):
            ranks[order[k]] = avg_rank
        i = j
    sum_pos_ranks = sum(ranks[idx] for idx in range(n) if labels[idx] >= 0.5)
    return (sum_pos_ranks - n_pos * (n_pos + 1) / 2.0) / (n_pos * n_neg)


def _evaluate_predictions(probs, labels, game_ids=None):
    return {
        "n": len(probs),
        "n_games": len(set(game_ids)) if game_ids is not None else None,
        "log_loss": _log_loss(probs, labels),
        "brier": _brier(probs, labels),
        "roc_auc": _roc_auc(probs, labels),
        "ece": _ece(probs, labels, bins=10),
    }


def _extract_feature_keys(rows, feature_keys, observable_only):
    if feature_keys is not None:
        keys = [k for k in feature_keys if not (observable_only and k.startswith("snap_"))]
        check(keys, "no feature keys selected")
        return list(keys)
    found = set()
    for row in rows:
        feats = row.get("features") or {}
        for k, v in feats.items():
            if observable_only and k.startswith("snap_"):
                continue
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                found.add(k)
    keys = sorted(found)
    check(keys, "no numeric features found in training rows")
    return keys


def _standardize_fit(rows, keys):
    n = len(rows)
    d = len(keys)
    means = [0.0] * d
    counts = [0] * d
    for row in rows:
        feats = row.get("features") or {}
        for j, k in enumerate(keys):
            v = feats.get(k)
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                means[j] += float(v)
                counts[j] += 1
    for j in range(d):
        if counts[j] > 0:
            means[j] /= counts[j]

    variances = [0.0] * d
    for row in rows:
        feats = row.get("features") or {}
        for j, k in enumerate(keys):
            v = feats.get(k)
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                diff = float(v) - means[j]
                variances[j] += diff * diff
    stds = []
    for j in range(d):
        if counts[j] > 0:
            s = math.sqrt(variances[j] / counts[j])
            stds.append(s if s >= 1e-12 else 1.0)
        else:
            stds.append(1.0)

    X = []
    for row in rows:
        feats = row.get("features") or {}
        vec = []
        for j, k in enumerate(keys):
            v = feats.get(k)
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                vec.append((float(v) - means[j]) / stds[j])
            else:
                vec.append(0.0)
        X.append(vec)
    return X, means, stds


def train_value_model(rows, feature_keys=None, l2=1.0, lr=0.1, steps=400,
                      val_frac=0.2, seed=42, observable_only=True):
    """Train L2-regularized logistic regression grouped strictly by game_id."""
    filtered = [r for r in rows if r.get("y_win") in (0.0, 1.0)]
    check(filtered, "no rows with binary y_win in (0.0, 1.0)")

    game_ids = sorted({str(r["game_id"]) for r in filtered})
    rng = random.Random(seed)
    rng.shuffle(game_ids)

    if len(game_ids) >= 2 and val_frac > 0.0:
        n_val = min(len(game_ids) - 1, max(1, int(round(len(game_ids) * val_frac))))
        val_set = set(game_ids[:n_val])
    else:
        val_set = set()

    train_rows = [r for r in filtered if str(r["game_id"]) not in val_set]
    val_rows = [r for r in filtered if str(r["game_id"]) in val_set]
    check(train_rows, "empty training split")

    keys = _extract_feature_keys(train_rows, feature_keys, observable_only)
    X_train, means, stds = _standardize_fit(train_rows, keys)
    y_train = [float(r["y_win"]) for r in train_rows]

    n = len(X_train)
    d = len(keys)
    w = [0.0] * d
    b = 0.0
    vw = [0.0] * d
    vb = 0.0
    momentum = 0.9
    reg = float(l2) / n

    for _ in range(steps):
        w_look = [w[j] - momentum * vw[j] for j in range(d)]
        b_look = b - momentum * vb
        gw = [0.0] * d
        gb = 0.0
        for xi, yi in zip(X_train, y_train):
            z = b_look + sum(w_look[j] * xi[j] for j in range(d))
            err = _sigmoid(z) - yi
            gb += err
            for j in range(d):
                gw[j] += err * xi[j]
        inv_n = 1.0 / n
        gb *= inv_n
        for j in range(d):
            gw[j] = gw[j] * inv_n + reg * w_look[j]
            vw[j] = momentum * vw[j] + lr * gw[j]
            w[j] -= vw[j]
        vb = momentum * vb + lr * gb
        b -= vb

    model = {
        "format": 1,
        "observable_only": bool(observable_only),
        "feature_keys": keys,
        "mean": means,
        "std": stds,
        "weights": w,
        "bias": b,
    }

    eval_rows = val_rows if val_rows else train_rows
    eval_probs = [predict_value(model, r.get("features") or {}) for r in eval_rows]
    eval_labels = [float(r["y_win"]) for r in eval_rows]
    eval_games = [str(r["game_id"]) for r in eval_rows]
    metrics = _evaluate_predictions(eval_probs, eval_labels, eval_games)
    metrics["n_train"] = len(train_rows)
    metrics["n_val"] = len(val_rows)
    metrics["n_train_games"] = len({str(r["game_id"]) for r in train_rows})
    metrics["n_val_games"] = len({str(r["game_id"]) for r in val_rows})

    strata = defaultdict(list)
    for row, prob in zip(eval_rows, eval_probs):
        key = f"{row.get('side')}|{row.get('opponent')}"
        strata[key].append((prob, float(row["y_win"]), str(row["game_id"])))
    stratified = {
        k: _evaluate_predictions([x[0] for x in v], [x[1] for x in v], [x[2] for x in v])
        for k, v in sorted(strata.items())
    }

    model["metrics"] = metrics
    model["stratified"] = stratified
    return model


def predict_value(model, features):
    """Evaluate V(s) in (0, 1) for a feature dictionary."""
    z = float(model["bias"])
    for k, m, s, wt in zip(model["feature_keys"], model["mean"], model["std"], model["weights"]):
        v = features.get(k)
        if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
            z += wt * ((float(v) - m) / s)
    return _sigmoid(z)


def score_game_at_horizon(model, game_rows, horizon_frame):
    """Score a single game at the latest decision step at or before horizon_frame."""
    check(game_rows, "empty game_rows")
    eligible = [r for r in game_rows if int(r["frame"]) <= int(horizon_frame)]
    chosen = max(eligible, key=lambda r: int(r["frame"])) if eligible else min(game_rows, key=lambda r: int(r["frame"]))
    return predict_value(model, chosen.get("features") or {})


def _average_ranks(values):
    n = len(values)
    order = sorted(range(n), key=lambda i: values[i])
    ranks = [0.0] * n
    i = 0
    while i < n:
        j = i + 1
        while j < n and values[order[j]] == values[order[i]]:
            j += 1
        avg = 0.5 * ((i + 1) + j)
        for k in range(i, j):
            ranks[order[k]] = avg
        i = j
    return ranks


def _pearson(xs, ys):
    n = len(xs)
    mx = sum(xs) / n
    my = sum(ys) / n
    num = sum((x - mx) * (y - my) for x, y in zip(xs, ys))
    dx = sum((x - mx) ** 2 for x in xs)
    dy = sum((y - my) ** 2 for y in ys)
    denom = math.sqrt(dx * dy)
    return num / denom if denom > 1e-15 else 0.0


def _kendall_tau_b(xs, ys):
    n = len(xs)
    concordant = 0
    discordant = 0
    ties_x = 0
    ties_y = 0
    for i in range(n):
        for j in range(i + 1, n):
            dx = xs[i] - xs[j]
            dy = ys[i] - ys[j]
            if dx == 0 and dy == 0:
                ties_x += 1
                ties_y += 1
            elif dx == 0:
                ties_x += 1
            elif dy == 0:
                ties_y += 1
            elif (dx > 0 and dy > 0) or (dx < 0 and dy < 0):
                concordant += 1
            else:
                discordant += 1
    total_pairs = n * (n - 1) // 2
    denom = math.sqrt((total_pairs - ties_x) * (total_pairs - ties_y))
    return (concordant - discordant) / denom if denom > 1e-15 else 0.0


def validate_truncation(candidate_scores_trunc, candidate_scores_full):
    """Compare candidate rankings under truncated vs full games via Spearman and Kendall."""
    if isinstance(candidate_scores_trunc, dict) and isinstance(candidate_scores_full, dict):
        keys = sorted(set(candidate_scores_trunc).intersection(candidate_scores_full))
        check(len(keys) == len(candidate_scores_trunc) == len(candidate_scores_full),
              "candidate score key mismatch")
        xs = [float(candidate_scores_trunc[k]) for k in keys]
        ys = [float(candidate_scores_full[k]) for k in keys]
    else:
        xs = [float(x) for x in candidate_scores_trunc]
        ys = [float(y) for y in candidate_scores_full]
        check(len(xs) == len(ys), "score sequences must have equal length")

    n = len(xs)
    check(n >= 2, "need at least 2 candidates to validate truncation")
    spearman = _pearson(_average_ranks(xs), _average_ranks(ys))
    kendall = _kendall_tau_b(xs, ys)
    return {
        "spearman": spearman,
        "kendall": kendall,
        "n_candidates": n,
        "passed": spearman >= 0.80,
    }


def evaluate_rows(model, rows):
    """Evaluate an already-trained value model on rows with binary y_win."""
    filtered = [r for r in rows if r.get("y_win") in (0.0, 1.0)]
    check(filtered, "no rows with binary y_win in (0.0, 1.0)")
    probs = [predict_value(model, r.get("features") or {}) for r in filtered]
    labels = [float(r["y_win"]) for r in filtered]
    games = [str(r["game_id"]) for r in filtered]
    strata = defaultdict(list)
    for row, prob in zip(filtered, probs):
        key = f"{row.get('side')}|{row.get('opponent')}"
        strata[key].append((prob, float(row["y_win"]), str(row["game_id"])))
    return {
        "metrics": _evaluate_predictions(probs, labels, games),
        "stratified": {
            k: _evaluate_predictions([x[0] for x in v], [x[1] for x in v], [x[2] for x in v])
            for k, v in sorted(strata.items())
        },
    }


def parse_args(argv):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    tr = sub.add_parser("train", help="Train logistic value model from value.jsonl")
    tr.add_argument("value_jsonl", type=Path)
    tr.add_argument("--out", type=Path, required=True)
    tr.add_argument("--l2", type=float, default=1.0)
    tr.add_argument("--lr", type=float, default=0.1)
    tr.add_argument("--steps", type=int, default=400)
    tr.add_argument("--val-frac", type=float, default=0.2)
    tr.add_argument("--seed", type=int, default=42)
    tr.add_argument("--include-snap", action="store_true")

    ev = sub.add_parser("eval", help="Evaluate saved value model on value.jsonl")
    ev.add_argument("model_json", type=Path)
    ev.add_argument("value_jsonl", type=Path)
    ev.add_argument("--out", type=Path)

    vt = sub.add_parser("validate-truncation", help="Check Spearman/Kendall rank correlation")
    vt.add_argument("trunc_json", type=Path)
    vt.add_argument("full_json", type=Path)

    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.cmd == "train":
        rows = _read_jsonl(args.value_jsonl)
        model = train_value_model(
            rows,
            l2=args.l2,
            lr=args.lr,
            steps=args.steps,
            val_frac=args.val_frac,
            seed=args.seed,
            observable_only=not args.include_snap,
        )
        args.out.write_text(json.dumps(model, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(model["metrics"], indent=2))
    elif args.cmd == "eval":
        model = json.loads(args.model_json.read_text(encoding="utf-8-sig"))
        rows = _read_jsonl(args.value_jsonl)
        report = evaluate_rows(model, rows)
        if args.out:
            args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report, indent=2))
    elif args.cmd == "validate-truncation":
        trunc_doc = json.loads(args.trunc_json.read_text(encoding="utf-8-sig"))
        full_doc = json.loads(args.full_json.read_text(encoding="utf-8-sig"))
        result = validate_truncation(trunc_doc, full_doc)
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, json.JSONDecodeError) as err:
        sys.exit(f"value failed: {err}")
