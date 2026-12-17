"""Director linear policy re-scoring, IPS/SNIPS/DR off-policy evaluation, and offline weight search."""
import argparse
from collections import defaultdict
import gzip
import json
import math
from pathlib import Path
import random
import sys

POSTURES = ("Attack", "Harass", "Expand", "Develop", "Defend", "Wait", "BaseTrade")

# Exact defaults and bounds from crates/cli/src/params.rs and crates/strategy/src/director.rs
DEFAULT_SPECS = {
    "director.aggression_pct": (100, 50, 150),
    "director.attack_odds_pivot_bps": (5000, 0, 10000),
    "director.attack_odds_n60": (30, 0, 240),
    "director.attack_target_n60": (10, 0, 240),
    "director.attack_target_cap": (3000, 0, 9000),
    "director.attack_urgency_n60": (15, 0, 240),
    "director.attack_wait_cost_n60": (30, 0, 240),
    "director.attack_home_gap_n60": (120, 0, 240),
    "director.harass_min_force": (1000, 0, 3000),
    "director.harass_base": (900, 0, 2700),
    "director.harass_eco_n60": (30, 0, 240),
    "director.harass_anti_boom_n60": (10, 0, 240),
    "director.harass_home_gap_n60": (60, 0, 240),
    "director.expand_gain_n60": (90, 0, 240),
    "director.expand_cost_n60": (20, 0, 240),
    "director.expand_urgency_n60": (12, 0, 240),
    "director.expand_home_gap_n60": (60, 0, 240),
    "director.develop_deficit_bonus": (2400, 0, 7200),
    "director.develop_base_bonus": (600, 0, 1800),
    "director.develop_gain_n60": (60, 0, 240),
    "director.develop_cost_n60": (20, 0, 240),
    "director.develop_rush_n60": (10, 0, 240),
    "director.develop_home_gap_n60": (60, 0, 240),
    "director.defend_gap_base": (2500, 0, 7500),
    "director.defend_gap_n60": (180, 0, 360),
    "director.defend_threat_base": (800, 0, 2400),
    "director.defend_threat_n60": (30, 0, 240),
    "director.defend_idle": (-1500, -4500, 0),
    "director.wait_growth_bonus": (900, 0, 2700),
    "director.wait_decline_n60": (60, 0, 240),
    "director.wait_cost_n60": (60, 0, 240),
    "director.wait_urgency_n60": (20, 0, 240),
    "director.wait_loss_bonus": (1200, 0, 3600),
    "director.trade_min_force": (2500, 0, 7500),
    "director.trade_min_odds_bps": (5500, 0, 10000),
    "director.trade_base": (1800, 0, 5400),
    "director.trade_target_n60": (12, 0, 240),
    "director.trade_target_cap": (3500, 0, 10500),
    "director.trade_home_gap_n60": (60, 0, 240),
    "director.trade_threat_n60": (20, 0, 240),
    "director.trade_idle": (-10000, -30000, 0),
    "director.pivot_aa_gap": (400, 0, 1200),
    "director.pivot_tech_bps": (7000, 0, 10000),
    "director.pivot_siege_gap": (600, 0, 1800),
    "director.pivot_armor_aggression_bps": (6500, 0, 10000),
    "director.gate_urgent_threshold_bps": (7000, 0, 10000),
    "director.gate_urgent_bps": (7800, 7200, 12000),
    "director.gate_pressing_threshold_bps": (4500, 0, 10000),
    "director.gate_pressing_bps": (8800, 7200, 12000),
    "director.gate_cautious_growth": (300, -1000, 1000),
    "director.gate_cautious_bps": (11200, 7200, 12000),
    "director.share_attack_bps": (8200, 0, 10000),
    "director.share_harass_bps": (4000, 0, 10000),
    "director.share_defend_bps": (1500, 0, 10000),
    "director.share_idle_bps": (2500, 0, 10000),
    "director.cash_combat_n60": (20, 0, 60),
    "director.cash_idle_n60": (40, 0, 60),
    "director.pace_expand_bps": (12500, 5000, 20000),
    "director.pace_slow_bps": (6500, 2000, 10000),
    "director.pace_decline_growth": (-400, -2000, 0),
    "director.deadline_min_frames": (900, 160, 3600),
}
DEFAULT_WEIGHTS = {k: v[0] for k, v in DEFAULT_SPECS.items()}
DEFAULT_BOUNDS = {k: (v[1], v[2]) for k, v in DEFAULT_SPECS.items()}
SCORING_KEYS = (
    "director.attack_odds_pivot_bps",
    "director.attack_odds_n60",
    "director.attack_target_n60",
    "director.attack_target_cap",
    "director.attack_urgency_n60",
    "director.attack_wait_cost_n60",
    "director.attack_home_gap_n60",
    "director.harass_min_force",
    "director.harass_base",
    "director.harass_eco_n60",
    "director.harass_anti_boom_n60",
    "director.harass_home_gap_n60",
    "director.expand_gain_n60",
    "director.expand_cost_n60",
    "director.expand_urgency_n60",
    "director.expand_home_gap_n60",
    "director.develop_deficit_bonus",
    "director.develop_base_bonus",
    "director.develop_gain_n60",
    "director.develop_cost_n60",
    "director.develop_rush_n60",
    "director.develop_home_gap_n60",
    "director.defend_gap_base",
    "director.defend_gap_n60",
    "director.defend_threat_base",
    "director.defend_threat_n60",
    "director.defend_idle",
    "director.wait_growth_bonus",
    "director.wait_decline_n60",
    "director.wait_cost_n60",
    "director.wait_urgency_n60",
    "director.wait_loss_bonus",
    "director.trade_min_force",
    "director.trade_min_odds_bps",
    "director.trade_base",
    "director.trade_target_n60",
    "director.trade_target_cap",
    "director.trade_home_gap_n60",
    "director.trade_threat_n60",
    "director.trade_idle",
)

INPUT_BOOL_KEYS = ("can_attack", "can_harass", "can_base_trade", "can_expand", "can_develop_tech")
INPUT_NUM_KEYS = (
    "available_force",
    "home_threat",
    "home_defense",
    "target_value",
    "expand_cost",
    "expand_income_gain",
    "tech_cost",
    "tech_counter_gain",
    "win_prob_bps",
    "anti_air_gap",
    "siege_gap",
    "net_growth_delta_900",
    "urgency_bps",
    "wait_cost_per_900",
    "inferred_expansion_bps",
    "inferred_aggression_bps",
    "inferred_tech_bps",
)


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


def idiv(a, b):
    """Exact C/Rust truncating integer division toward zero."""
    check(b != 0, "division by zero")
    q = abs(a) // abs(b)
    return -q if (a < 0) ^ (b < 0) else q


def merge_weights(weights=None, defaults=None):
    merged = dict(DEFAULT_WEIGHTS)
    if defaults:
        for k, v in defaults.items():
            merged[k] = int(v)
    if weights:
        for k, v in weights.items():
            merged[k] = int(v)
    return merged


def score_director(inp, weights=None):
    """Exact integer posture scores matching crates/strategy/src/director.rs lines 237-331."""
    w = merge_weights(weights)

    available_force = int(inp["available_force"])
    home_threat = int(inp["home_threat"])
    home_defense = int(inp["home_defense"])
    target_value = int(inp["target_value"])
    expand_cost = int(inp["expand_cost"])
    expand_income_gain = int(inp["expand_income_gain"])
    tech_cost = int(inp["tech_cost"])
    tech_counter_gain = int(inp["tech_counter_gain"])
    win_prob = int(inp["win_prob_bps"])
    anti_air_gap = int(inp["anti_air_gap"])
    siege_gap = int(inp["siege_gap"])
    net_growth = int(inp["net_growth_delta_900"])
    urgency_bps = int(inp["urgency_bps"])
    wait_cost = int(inp["wait_cost_per_900"])
    inferred_exp = int(inp["inferred_expansion_bps"])
    inferred_agg = int(inp["inferred_aggression_bps"])
    is_loss = str(inp.get("outcome", "")).lower() == "loss"

    home_gap = max(home_threat - home_defense, 0)

    # 0: Attack
    if not inp["can_attack"] or available_force <= 0:
        attack = -50_000
    else:
        odds_term = idiv((win_prob - w["director.attack_odds_pivot_bps"]) * w["director.attack_odds_n60"], 60)
        target_term = min(idiv(target_value * w["director.attack_target_n60"], 60), w["director.attack_target_cap"])
        timing_term = (
            idiv(urgency_bps * w["director.attack_urgency_n60"], 60)
            + idiv(wait_cost * w["director.attack_wait_cost_n60"], 60)
        )
        home_pen = idiv(home_gap * w["director.attack_home_gap_n60"], 60)
        attack = odds_term + target_term + timing_term - home_pen

    # 1: Harass
    if not inp["can_harass"] or available_force < w["director.harass_min_force"]:
        harass = -40_000
    else:
        eco_pressure = idiv(max(-net_growth, 0) * w["director.harass_eco_n60"], 60)
        anti_boom = idiv(inferred_exp * w["director.harass_anti_boom_n60"], 60)
        harass = w["director.harass_base"] + eco_pressure + anti_boom - idiv(home_gap * w["director.harass_home_gap_n60"], 60)

    # 2: Expand
    if not inp["can_expand"]:
        expand = -40_000
    else:
        roi = idiv(expand_income_gain * w["director.expand_gain_n60"], 60) - idiv(expand_cost * w["director.expand_cost_n60"], 60)
        urgency_pen = idiv(urgency_bps * w["director.expand_urgency_n60"], 60)
        expand = roi - idiv(home_gap * w["director.expand_home_gap_n60"], 60) - urgency_pen

    # 3: Develop
    if not inp["can_develop_tech"]:
        develop = -40_000
    else:
        deficit_bonus = (
            w["director.develop_deficit_bonus"]
            if (anti_air_gap > 0 or siege_gap > 0)
            else w["director.develop_base_bonus"]
        )
        counter = (
            idiv(tech_counter_gain * w["director.develop_gain_n60"], 60)
            + deficit_bonus
            - idiv(tech_cost * w["director.develop_cost_n60"], 60)
        )
        rush_pen = idiv(inferred_agg * w["director.develop_rush_n60"], 60)
        develop = counter - idiv(home_gap * w["director.develop_home_gap_n60"], 60) - rush_pen

    # 4: Defend
    if home_gap > 0:
        defend = w["director.defend_gap_base"] + idiv(home_gap * w["director.defend_gap_n60"], 60)
    elif home_threat > 0:
        defend = w["director.defend_threat_base"] + idiv(home_threat * w["director.defend_threat_n60"], 60)
    else:
        defend = w["director.defend_idle"]

    # 5: Wait
    growth_ok = (
        w["director.wait_growth_bonus"]
        if net_growth >= 0
        else idiv(-net_growth * w["director.wait_decline_n60"], 60)
    )
    wait_pen = (
        idiv(wait_cost * w["director.wait_cost_n60"], 60)
        + idiv(urgency_bps * w["director.wait_urgency_n60"], 60)
    )
    loss_bonus = w["director.wait_loss_bonus"] if (is_loss and home_gap == 0) else 0
    wait = growth_ok + loss_bonus - wait_pen

    # 6: BaseTrade
    if not inp["can_base_trade"] or available_force < w["director.trade_min_force"]:
        base_trade = -60_000
    elif home_gap > 0 and win_prob >= w["director.trade_min_odds_bps"]:
        base_trade = (
            w["director.trade_base"]
            + min(idiv(target_value * w["director.trade_target_n60"], 60), w["director.trade_target_cap"])
            + idiv(home_gap * w["director.trade_home_gap_n60"], 60)
            - idiv(home_threat * w["director.trade_threat_n60"], 60)
        )
    else:
        base_trade = w["director.trade_idle"]

    return [attack, harass, expand, develop, defend, wait, base_trade]


def target_policy_probs(scores, eval_tau=0.0):
    """Return action probabilities for scores: argmax (last on tie) when tau==0, else softmax."""
    check(len(scores) > 0, "empty scores")
    if eval_tau <= 0.0:
        best_score = max(scores)
        best_idx = max(i for i, s in enumerate(scores) if s == best_score)
        probs = [0.0] * len(scores)
        probs[best_idx] = 1.0
        return probs
    m = max(scores)
    exps = [math.exp(max(-700.0, min(700.0, (s - m) / float(eval_tau)))) for s in scores]
    z = sum(exps)
    return [e / z for e in exps]


def _extract_input_vec(inp):
    vec = [1.0 if inp.get(k) else 0.0 for k in INPUT_BOOL_KEYS]
    vec.extend(float(inp.get(k, 0.0)) for k in INPUT_NUM_KEYS)
    vec.append(1.0 if str(inp.get("outcome", "")).lower() == "loss" else 0.0)
    return vec


def _solve_linear(A, b):
    """Gaussian elimination with partial pivoting for small dense systems."""
    m = len(b)
    M = [row[:] + [rhs] for row, rhs in zip(A, b)]
    for col in range(m):
        piv = max(range(col, m), key=lambda r: abs(M[r][col]))
        M[col], M[piv] = M[piv], M[col]
        diag = M[col][col]
        if abs(diag) < 1e-12:
            continue
        inv = 1.0 / diag
        for j in range(col, m + 1):
            M[col][j] *= inv
        for r in range(m):
            if r != col and M[r][col] != 0.0:
                factor = M[r][col]
                for j in range(col, m + 1):
                    M[r][j] -= factor * M[col][j]
    return [M[i][m] for i in range(m)]


def _fit_ridge_action(X, y, ridge=10.0):
    d = len(X[0])
    # Add intercept as last column; standardize first d columns
    n = len(X)
    means = [sum(row[j] for row in X) / n for j in range(d)]
    stds = []
    for j in range(d):
        var = sum((row[j] - means[j]) ** 2 for row in X) / n
        s = math.sqrt(var)
        stds.append(s if s >= 1e-12 else 1.0)

    dim = d + 1
    XtX = [[0.0] * dim for _ in range(dim)]
    Xty = [0.0] * dim
    for row, yi in zip(X, y):
        z = [(row[j] - means[j]) / stds[j] for j in range(d)] + [1.0]
        for j in range(dim):
            zj = z[j]
            Xty[j] += zj * yi
            for k in range(j, dim):
                XtX[j][k] += zj * z[k]
    for j in range(dim):
        for k in range(j):
            XtX[j][k] = XtX[k][j]
    for j in range(d):
        XtX[j][j] += ridge
    XtX[d][d] += 1e-6
    theta = _solve_linear(XtX, Xty)
    return means, stds, theta


def _predict_ridge(model, x):
    means, stds, theta = model
    d = len(means)
    val = theta[d]
    for j in range(d):
        val += theta[j] * ((x[j] - means[j]) / stds[j])
    return val


def _cross_fit_rewards(rows, reward_key, ridge=10.0):
    n = len(rows)
    X = [_extract_input_vec(r["input"]) for r in rows]
    games = sorted({str(r.get("game_id", "")) for r in rows})
    if len(games) >= 2:
        fold0_games = set(games[0::2])
        folds = [0 if str(r.get("game_id", "")) in fold0_games else 1 for r in rows]
    else:
        folds = [i % 2 for i in range(n)]

    r_hat = [[0.0] * len(POSTURES) for _ in range(n)]
    for val_fold in (0, 1):
        train_idx = [i for i in range(n) if folds[i] != val_fold]
        val_idx = [i for i in range(n) if folds[i] == val_fold]
        if not train_idx or not val_idx:
            continue
        global_mean = sum(float(rows[i][reward_key]) for i in train_idx) / len(train_idx)
        by_action = defaultdict(list)
        for i in train_idx:
            by_action[int(rows[i]["chosen_idx"])].append(i)

        models = {}
        for a in range(len(POSTURES)):
            idxs = by_action.get(a, [])
            if len(idxs) >= 3:
                models[a] = _fit_ridge_action(
                    [X[i] for i in idxs],
                    [float(rows[i][reward_key]) for i in idxs],
                    ridge=ridge,
                )
            elif idxs:
                models[a] = sum(float(rows[i][reward_key]) for i in idxs) / len(idxs)
            else:
                models[a] = global_mean

        for i in val_idx:
            xi = X[i]
            for a in range(len(POSTURES)):
                m = models[a]
                r_hat[i][a] = m if isinstance(m, float) else _predict_ridge(m, xi)
    return r_hat


def _filter_rows(rows, reward_key):
    filtered = [
        r for r in rows
        if r.get("propensity") is not None
        and float(r["propensity"]) > 0.0
        and r.get(reward_key) is not None
        and r.get("chosen_idx") is not None
        and r.get("input") is not None
    ]
    check(filtered, f"no valid rows with propensity > 0 and non-null {reward_key}")
    return filtered


def _score_cached(filtered, r_hat, weights, eval_tau, clip_w, reward_key):
    n = len(filtered)
    ws = [0.0] * n
    rs = [0.0] * n
    drs = [0.0] * n
    sum_w = 0.0
    sum_w2 = 0.0
    sum_wr = 0.0
    sum_dr = 0.0
    sum_r = 0.0

    for i, row in enumerate(filtered):
        scores = score_director(row["input"], weights)
        probs = target_policy_probs(scores, eval_tau=eval_tau)
        a_i = int(row["chosen_idx"])
        p_i = float(row["propensity"])
        r_i = float(row[reward_key])
        w_i = min(float(clip_w), probs[a_i] / p_i)
        dm_i = sum(probs[a] * r_hat[i][a] for a in range(len(POSTURES)))
        dr_i = dm_i + w_i * (r_i - r_hat[i][a_i])

        ws[i] = w_i
        rs[i] = r_i
        drs[i] = dr_i
        sum_w += w_i
        sum_w2 += w_i * w_i
        sum_wr += w_i * r_i
        sum_dr += dr_i
        sum_r += r_i

    ips = sum_wr / n
    snips = (sum_wr / sum_w) if sum_w > 1e-15 else 0.0
    dr = sum_dr / n
    ess = (sum_w * sum_w / sum_w2) if sum_w2 > 1e-15 else 0.0
    baseline_mean = sum_r / n
    return {
        "n": n,
        "ips": ips,
        "snips": snips,
        "dr": dr,
        "baseline_mean": baseline_mean,
        "delta_snips": snips - baseline_mean,
        "delta_dr": dr - baseline_mean,
        "ess": ess,
        "ess_fraction": ess / n,
        "_ws": ws,
        "_rs": rs,
        "_drs": drs,
    }


def _quantile(sorted_vals, q):
    if not sorted_vals:
        return None
    pos = q * (len(sorted_vals) - 1)
    lo = int(math.floor(pos))
    hi = int(math.ceil(pos))
    if lo == hi:
        return sorted_vals[lo]
    return sorted_vals[lo] + (pos - lo) * (sorted_vals[hi] - sorted_vals[lo])


def evaluate_offpolicy(rows, candidate_weights, default_weights=None, eval_tau=0.0,
                       clip_w=10.0, reward_key="reward_asset_delta_900", bootstrap=200, seed=42,
                       bootstrap_by="game"):
    """Evaluate candidate director weights with IPS, SNIPS, cross-fitted DR, ESS, and bootstrap CIs.

    ``bootstrap_by="game"`` is a cluster bootstrap: each replicate draws as many game ids as
    there are games and keeps every row of each drawn game, because rows of one game are
    correlated and an iid row bootstrap understates the CI width. It falls back to rows when
    ``game_id`` is missing; the mode actually used is reported as ``bootstrap_by``.
    """
    check(bootstrap_by in ("game", "row"), "bootstrap_by must be 'game' or 'row'")
    filtered = _filter_rows(rows, reward_key)
    weights = merge_weights(candidate_weights, defaults=default_weights)
    r_hat = _cross_fit_rewards(filtered, reward_key)
    res = _score_cached(filtered, r_hat, weights, eval_tau, clip_w, reward_key)
    ws = res.pop("_ws")
    rs = res.pop("_rs")
    drs = res.pop("_drs")

    game_ids = [str(r["game_id"]) if r.get("game_id") is not None else None for r in filtered]
    by_game = bootstrap_by == "game" and all(g is not None for g in game_ids)
    if by_game:
        members = defaultdict(list)
        for g, triple in zip(game_ids, zip(ws, rs, drs)):
            members[g].append(triple)
        clusters = [members[g] for g in sorted(members)]
    else:
        clusters = [[(ws[i], rs[i], drs[i])] for i in range(len(filtered))]
    res["bootstrap_by"] = "game" if by_game else "row"
    res["n_games"] = len(clusters) if by_game else None

    if bootstrap > 0:
        rng = random.Random(seed)
        n_clusters = len(clusters)
        b_snips = []
        b_dr = []
        b_delta_dr = []
        for _ in range(bootstrap):
            sw = 0.0
            swr = 0.0
            sdr = 0.0
            sr = 0.0
            n = 0
            for _ in range(n_clusters):
                cluster = clusters[rng.randrange(n_clusters)]
                n += len(cluster)
                for wj, rj, dj in cluster:
                    sw += wj
                    swr += wj * rj
                    sdr += dj
                    sr += rj
            sn = (swr / sw) if sw > 1e-15 else 0.0
            dm = sdr / n
            bm = sr / n
            b_snips.append(sn)
            b_dr.append(dm)
            b_delta_dr.append(dm - bm)
        b_snips.sort()
        b_dr.sort()
        b_delta_dr.sort()
        res["snips_ci95"] = [_quantile(b_snips, 0.025), _quantile(b_snips, 0.975)]
        res["dr_ci95"] = [_quantile(b_dr, 0.025), _quantile(b_dr, 0.975)]
        res["delta_dr_ci95"] = [_quantile(b_delta_dr, 0.025), _quantile(b_delta_dr, 0.975)]
    else:
        res["snips_ci95"] = None
        res["dr_ci95"] = None
        res["delta_dr_ci95"] = None

    return res


def optimize_weights(rows, init_weights=None, reg_bounds=None, eval_tau=0.0, clip_w=10.0,
                     reward_key="reward_asset_delta_900", min_ess_frac=0.25, max_iters=60,
                     bootstrap=200, seed=42, bootstrap_by="game"):
    """Deterministic coordinate and random perturbation search maximizing DR subject to ESS."""
    filtered = _filter_rows(rows, reward_key)
    bounds = dict(DEFAULT_BOUNDS)
    if reg_bounds:
        for k, b in reg_bounds.items():
            bounds[k] = (int(b[0]), int(b[1]))

    search_keys = tuple(reg_bounds.keys()) if reg_bounds else SCORING_KEYS
    current = merge_weights(init_weights)
    r_hat = _cross_fit_rewards(filtered, reward_key)

    def obj(w):
        s = _score_cached(filtered, r_hat, w, eval_tau, clip_w, reward_key)
        return s["dr"], s["snips"], s["ess_fraction"]

    best_dr, best_snips, best_ess = obj(current)
    rng = random.Random(seed)
    steps_run = 0

    for scale_div in (4, 10, 25):
        improved = True
        while improved and steps_run < max_iters:
            improved = False
            steps_run += 1
            for k in search_keys:
                lo, hi = bounds[k]
                step = max(1, (hi - lo) // scale_div)
                base_val = current[k]
                for cand_val in (max(lo, base_val - step), min(hi, base_val + step)):
                    if cand_val == base_val:
                        continue
                    trial = dict(current)
                    trial[k] = cand_val
                    dr, snips, ess = obj(trial)
                    if ess >= min_ess_frac and (dr > best_dr + 1e-9 or (abs(dr - best_dr) <= 1e-9 and snips > best_snips + 1e-9)):
                        current = trial
                        best_dr, best_snips, best_ess = dr, snips, ess
                        improved = True
                        break

    # Random multi-coordinate perturbations within remaining budget
    for _ in range(max(20, max_iters)):
        trial = dict(current)
        k_count = rng.randint(2, min(5, len(search_keys)))
        for k in rng.sample(search_keys, k=k_count):
            lo, hi = bounds[k]
            span = max(1, (hi - lo) // 6)
            delta = rng.randint(-span, span)
            trial[k] = min(hi, max(lo, trial[k] + delta))
        dr, snips, ess = obj(trial)
        if ess >= min_ess_frac and (dr > best_dr + 1e-9 or (abs(dr - best_dr) <= 1e-9 and snips > best_snips + 1e-9)):
            current = trial
            best_dr, best_snips, best_ess = dr, snips, ess

    changed = {k: v for k, v in sorted(current.items()) if v != DEFAULT_WEIGHTS.get(k)}
    base_eval = evaluate_offpolicy(
        filtered,
        init_weights or {},
        eval_tau=eval_tau,
        clip_w=clip_w,
        reward_key=reward_key,
        bootstrap=bootstrap,
        seed=seed,
        bootstrap_by=bootstrap_by,
    )
    cand_eval = evaluate_offpolicy(
        filtered,
        current,
        eval_tau=eval_tau,
        clip_w=clip_w,
        reward_key=reward_key,
        bootstrap=bootstrap,
        seed=seed,
        bootstrap_by=bootstrap_by,
    )
    return {
        "params": changed,
        "all_weights": current,
        "baseline": base_eval,
        "candidate": cand_eval,
        "note": f"DR={cand_eval['dr']:.2f} (delta={cand_eval['delta_dr']:+.2f}, ESS={cand_eval['ess_fraction']:.3f}); verify in paired arena",
    }


def _load_params_arg(spec):
    if not spec:
        return {}
    out = {}
    for item in spec:
        p = Path(item)
        if p.is_file():
            doc = json.loads(p.read_text(encoding="utf-8-sig"))
            params = doc.get("params", doc) if isinstance(doc, dict) else {}
            for k, v in params.items():
                out[k] = int(v)
        elif "=" in item:
            k, _, v = item.partition("=")
            out[k] = int(v)
        else:
            doc = json.loads(item)
            for k, v in doc.items():
                out[k] = int(v)
    return out


def parse_args(argv):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    ev = sub.add_parser("eval", help="Off-policy IPS/SNIPS/DR evaluation")
    ev.add_argument("director_jsonl", type=Path)
    ev.add_argument("--params", nargs="*", default=[])
    ev.add_argument("--eval-tau", type=float, default=0.0)
    ev.add_argument("--clip-w", type=float, default=10.0)
    ev.add_argument("--reward", default="reward_asset_delta_900")
    ev.add_argument("--bootstrap", type=int, default=200)
    ev.add_argument("--bootstrap-by", choices=["game", "row"], default="game",
                    help="Resample whole games (default) or rows independently for CIs")
    ev.add_argument("--seed", type=int, default=42)
    ev.add_argument("--out", type=Path)

    opt = sub.add_parser("optimize", help="Search director weights offline via DR/SNIPS")
    opt.add_argument("director_jsonl", type=Path)
    opt.add_argument("--init", nargs="*", default=[])
    opt.add_argument("--eval-tau", type=float, default=0.0)
    opt.add_argument("--clip-w", type=float, default=10.0)
    opt.add_argument("--reward", default="reward_asset_delta_900")
    opt.add_argument("--min-ess-frac", type=float, default=0.25)
    opt.add_argument("--bootstrap", type=int, default=200)
    opt.add_argument("--bootstrap-by", choices=["game", "row"], default="game",
                     help="Resample whole games (default) or rows independently for CIs")
    opt.add_argument("--seed", type=int, default=42)
    opt.add_argument("--out", type=Path)

    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    rows = _read_jsonl(args.director_jsonl)
    if args.cmd == "eval":
        cand = _load_params_arg(args.params)
        report = evaluate_offpolicy(
            rows,
            cand,
            eval_tau=args.eval_tau,
            clip_w=args.clip_w,
            reward_key=args.reward,
            bootstrap=args.bootstrap,
            seed=args.seed,
            bootstrap_by=args.bootstrap_by,
        )
    else:
        init = _load_params_arg(args.init)
        report = optimize_weights(
            rows,
            init_weights=init,
            eval_tau=args.eval_tau,
            clip_w=args.clip_w,
            reward_key=args.reward,
            min_ess_frac=args.min_ess_frac,
            bootstrap=args.bootstrap,
            seed=args.seed,
            bootstrap_by=args.bootstrap_by,
        )
    text = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.write_text(text, encoding="utf-8")
    print(text, end="")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, json.JSONDecodeError) as err:
        sys.exit(f"offpolicy failed: {err}")
