"""SPSA numeric optimizer, sequential paired stopping, and successive halving.

All learning is external to Ares. Numeric perturbations operate in normalized
[0, 1] parameter space (log-scaled when scale == "log" and min > 0), project
every candidate back onto registry bounds and integer constraints, and validate
exported --params JSON via registry.check_tune.
"""
import argparse
from dataclasses import dataclass, replace
from hashlib import sha256
import json
import math
from pathlib import Path
import random
import shutil
import sys
from types import SimpleNamespace

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import league
import registry

ROOT = league.ROOT
VALID = ("win", "loss", "draw", "timeout")
SCORE = {"win": 1.0, "loss": -1.0, "draw": 0.0, "timeout": 0.0}
MICRO_PREFIXES = (
    "kiting.", "armor_line.", "posture.", "intercept.",
    "micro.", "tactics.", "field.", "tower.", "volley.",
)
MACRO_PREFIXES = (
    "director.", "economy.", "campaign.", "fronts.",
    "operations.", "timing.", "reactions.", "naval.", "emergency.",
)
LAYER_FRAMES = {"micro": 6000, "macro": 30000, "full": 60000}


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def _is_opp_forfeit(row):
    return bool(row.get("opponent_forfeit")) and row.get("outcome") == "invalid"


def _read_json(path, limit=32 << 20):
    with Path(path).open("rb") as f:
        data = f.read(limit + 1)
    check(len(data) <= limit, f"oversized {path}")
    return json.loads(data.decode("utf-8-sig"))


def _write_json_x(path, doc):
    with Path(path).open("x", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=2)


def _validate_runs_dir(path):
    out = Path(path).resolve()
    runs = (ROOT / "runs").resolve()
    check(out.is_relative_to(runs) and out != runs, "output must live under runs/")
    check(not out.exists() and not out.is_symlink(), f"output already exists: {out}")
    return out


def select_params(reg, prefixes=None, names=None, include_all=False):
    """Select tunable parameter names from a Registry in deterministic order."""
    if include_all:
        selected = list(reg.params)
        check(selected, "registry has no parameters")
        return selected
    prefixes = tuple(prefixes or ())
    names = tuple(names or ())
    check(prefixes or names, "specify prefixes, names, or include_all=True")
    for name in names:
        check(name in reg.params, f"unknown param {name}")
    name_set = set(names)
    selected = [
        k for k in reg.params
        if k in name_set or any(k.startswith(p) for p in prefixes)
    ]
    check(selected, "no parameters matched selection")
    return selected


def _is_log(spec):
    return spec["scale"] == "log" and spec["min"] > 0


def _clamp(val, lo, hi):
    return hi if val > hi else (lo if val < lo else val)


def project(values, reg):
    """Clamp parameters to [min, max], round to int, and enforce a <= b constraints."""
    for name in values:
        check(name in reg.params, f"unknown param {name}")
    tunable = set(values)
    merged = {k: float(reg.default(k)) for k in reg.params}
    for name, val in values.items():
        check(math.isfinite(float(val)), f"non-finite value for {name}")
        lo, hi = reg.bounds(name)
        merged[name] = _clamp(float(val), float(lo), float(hi))

    passes = max(4, 2 * len(reg.constraints))
    for _ in range(passes):
        changed = False
        for a, b in reg.constraints:
            if merged[a] <= merged[b]:
                continue
            changed = True
            lo_a, hi_a = reg.bounds(a)
            lo_b, hi_b = reg.bounds(b)
            if a in tunable and b in tunable:
                if _is_log(reg.params[a]) and _is_log(reg.params[b]):
                    mid = math.sqrt(merged[a] * merged[b])
                else:
                    mid = 0.5 * (merged[a] + merged[b])
                if lo_b <= hi_a:
                    mid = _clamp(mid, float(lo_b), float(hi_a))
                merged[a] = _clamp(mid, float(lo_a), float(hi_a))
                merged[b] = _clamp(mid, float(lo_b), float(hi_b))
            elif a in tunable:
                merged[a] = _clamp(min(merged[a], merged[b]), float(lo_a), float(hi_a))
            elif b in tunable:
                merged[b] = _clamp(max(merged[b], merged[a]), float(lo_b), float(hi_b))
        if not changed:
            break

    rounded = {}
    for name, val in merged.items():
        lo, hi = reg.bounds(name)
        rounded[name] = int(_clamp(int(round(val)), lo, hi))

    for _ in range(passes):
        changed = False
        for a, b in reg.constraints:
            if rounded[a] <= rounded[b]:
                continue
            changed = True
            lo_a, hi_a = reg.bounds(a)
            lo_b, hi_b = reg.bounds(b)
            if a in tunable and b in tunable:
                mid = (rounded[a] + rounded[b]) // 2
                if lo_b <= hi_a:
                    mid = _clamp(mid, lo_b, hi_a)
                rounded[a] = _clamp(mid, lo_a, hi_a)
                rounded[b] = _clamp(mid, lo_b, hi_b)
            elif a in tunable:
                rounded[a] = _clamp(min(rounded[a], rounded[b]), lo_a, hi_a)
            elif b in tunable:
                rounded[b] = _clamp(max(rounded[b], rounded[a]), lo_b, hi_b)
        if not changed:
            break

    out = {name: rounded[name] for name in values}
    reg.check_tune(list(out.items()))
    return out


def encode_params(values, reg, param_names):
    """Map integer/float parameters into normalized [0, 1]^d space."""
    theta = []
    for name in param_names:
        spec = reg.params[name]
        lo, hi = spec["min"], spec["max"]
        if lo == hi:
            theta.append(0.0)
            continue
        val = _clamp(float(values[name]), float(lo), float(hi))
        if _is_log(spec):
            u = (math.log(val) - math.log(lo)) / (math.log(hi) - math.log(lo))
        else:
            u = (val - lo) / (hi - lo)
        theta.append(_clamp(u, 0.0, 1.0))
    return tuple(theta)


def decode_params(theta, reg, param_names):
    """Map normalized [0, 1]^d vector back to projected integer parameters."""
    check(len(theta) == len(param_names), "theta length mismatch")
    raw = {}
    for u, name in zip(theta, param_names):
        spec = reg.params[name]
        lo, hi = spec["min"], spec["max"]
        u = _clamp(float(u), 0.0, 1.0)
        if lo == hi:
            raw[name] = float(lo)
        elif _is_log(spec):
            raw[name] = math.exp(math.log(lo) + u * (math.log(hi) - math.log(lo)))
        else:
            raw[name] = lo + u * (hi - lo)
    return project(raw, reg)


@dataclass(frozen=True)
class SpsaConfig:
    a: float = 0.25
    c: float = 0.12
    A: float = 10.0
    alpha: float = 0.602
    gamma: float = 0.101
    iterations: int = 50
    seed: int = 42
    grad_clip: float | None = 5.0


@dataclass(frozen=True)
class SpsaState:
    k: int
    theta: tuple
    config: SpsaConfig
    best_score: float | None = None
    best_params: dict | None = None
    best_k: int | None = None
    history: tuple = ()
    opponent_forfeits: int = 0


def init_state(reg, param_names, config, initial_params=None):
    """Create initial SpsaState from defaults or initial_params."""
    base = {k: reg.default(k) for k in param_names}
    if initial_params:
        for k in param_names:
            if k in initial_params:
                base[k] = initial_params[k]
    projected = project(base, reg)
    theta = encode_params(projected, reg, param_names)
    return SpsaState(k=0, theta=theta, config=config)


def state_params(state, reg, param_names):
    """Decode and project the current SPSA center iterate."""
    return decode_params(state.theta, reg, param_names)


def export_params(params, reg, note=""):
    """Build and validate a --params JSON payload against reg.check_tune."""
    check(isinstance(note, str) and len(note.encode("utf-8")) <= 256, "bad params note")
    clean = {k: int(v) for k, v in sorted(params.items())}
    reg.check_tune(list(clean.items()))
    doc = {"params": clean}
    if note:
        doc["note"] = note
    return doc


def _rademacher(seed, k, dim):
    digest = sha256(f"{seed}:{k}".encode("utf-8")).digest()
    rng = random.Random(int.from_bytes(digest, "big"))
    return tuple(rng.choice((-1, 1)) for _ in range(dim))


def spsa_step(state, eval_pair_fn, reg, param_names):
    """Perform one deterministic SPSA iteration maximizing score."""
    cfg = state.config
    k = state.k
    dim = len(param_names)
    check(dim > 0, "param_names must be non-empty")
    ak = cfg.a / ((k + 1.0 + cfg.A) ** cfg.alpha)
    ck = cfg.c / ((k + 1.0) ** cfg.gamma)
    delta = _rademacher(cfg.seed, k, dim)

    u_plus = [_clamp(u + ck * s, 0.0, 1.0) for u, s in zip(state.theta, delta)]
    u_minus = [_clamp(u - ck * s, 0.0, 1.0) for u, s in zip(state.theta, delta)]
    params_plus = decode_params(u_plus, reg, param_names)
    params_minus = decode_params(u_minus, reg, param_names)

    score_plus, score_minus, meta = eval_pair_fn(k, params_plus, params_minus)
    if (score_plus is None and score_minus is None
            and isinstance(meta, dict) and meta.get("skipped") == "opponent_forfeit"):
        opp_count = int(meta.get("opponent_forfeits", 1))
        entry = {
            "iter": k,
            "k": k,
            "ak": ak,
            "ck": ck,
            "delta": list(delta),
            "skipped": "opponent_forfeit",
            "params_plus": params_plus,
            "params_minus": params_minus,
            "center_params": state_params(state, reg, param_names),
            "meta": meta,
        }
        return replace(
            state,
            k=k + 1,
            opponent_forfeits=state.opponent_forfeits + opp_count,
            history=state.history + (entry,),
        )
    score_plus = float(score_plus)
    score_minus = float(score_minus)
    check(math.isfinite(score_plus) and math.isfinite(score_minus), "non-finite SPSA score")

    diff = score_plus - score_minus
    grad = []
    for name, s in zip(param_names, delta):
        if params_plus[name] == params_minus[name]:
            grad.append(0.0)
        else:
            grad.append(diff / (2.0 * ck * s))

    if cfg.grad_clip is not None and cfg.grad_clip > 0.0:
        norm = math.sqrt(sum(g * g for g in grad))
        if norm > cfg.grad_clip:
            scale = cfg.grad_clip / norm
            grad = [g * scale for g in grad]

    theta_next = tuple(_clamp(u + ak * g, 0.0, 1.0) for u, g in zip(state.theta, grad))
    center_params = decode_params(theta_next, reg, param_names)

    best_score = state.best_score
    best_params = state.best_params
    best_k = state.best_k
    for s_val, p_val in ((score_plus, params_plus), (score_minus, params_minus)):
        if best_score is None or s_val >= best_score:
            best_score = s_val
            best_params = dict(p_val)
            best_k = k

    entry = {
        "k": k,
        "ak": ak,
        "ck": ck,
        "delta": list(delta),
        "score_plus": score_plus,
        "score_minus": score_minus,
        "params_plus": params_plus,
        "params_minus": params_minus,
        "center_params": center_params,
        "meta": meta,
    }
    opp_count = int(meta.get("opponent_forfeits", 0)) if isinstance(meta, dict) else 0
    return replace(
        state,
        k=k + 1,
        theta=theta_next,
        best_score=best_score,
        best_params=best_params,
        best_k=best_k,
        history=state.history + (entry,),
        opponent_forfeits=state.opponent_forfeits + opp_count,
    )


def sequential_decision(diffs, alpha=0.05, min_n=8, max_n=64, margin=0.0):
    """Anytime-valid empirical Bernstein paired stopping rule for diffs in [-2, 2]."""
    bound = 2.0
    check(0.0 < alpha < 1.0, "alpha must be in (0, 1)")
    check(min_n >= 1 and max_n >= min_n, "require 1 <= min_n <= max_n")
    vals = [float(x) for x in diffs]
    check(all(math.isfinite(x) and -bound <= x <= bound for x in vals),
          "paired diffs must be finite and within [-2, 2]")
    n = len(vals)
    if n == 0:
        return {"decision": "continue", "n": 0, "mean": 0.0, "radius": bound, "ci": [-bound, bound]}

    mean = sum(vals) / n
    v_hat = sum((x - mean) ** 2 for x in vals) / (n - 1) if n > 1 else 0.0
    log_term = math.log(2.0 * ((math.log2(n) + 1.0) ** 2) / alpha)
    radius = math.sqrt(2.0 * v_hat * log_term / n) + 3.0 * bound * log_term / n
    ci = [mean - radius, mean + radius]

    if n < min_n:
        decision = "continue"
    elif mean - radius > margin:
        decision = "accept"
    elif mean + radius < -margin:
        decision = "reject"
    elif n >= max_n:
        decision = "reject"
    else:
        decision = "continue"

    return {
        "decision": decision,
        "n": n,
        "mean": mean,
        "radius": radius,
        "ci": ci,
    }


def halving_schedule(n_candidates, min_budget, max_budget, eta=2):
    """Deterministic successive halving bracket schedule."""
    check(isinstance(n_candidates, int) and n_candidates >= 1, "n_candidates must be >= 1")
    check(isinstance(min_budget, int) and min_budget >= 1, "min_budget must be >= 1")
    check(isinstance(max_budget, int) and max_budget >= min_budget, "max_budget must be >= min_budget")
    check(eta > 1, "eta must be > 1")

    rounds = []
    n = n_candidates
    budget = float(min_budget)
    while True:
        b = min(max_budget, int(round(budget)))
        keep = 1 if n == 1 else max(1, math.ceil(n / eta))
        rounds.append({
            "round": len(rounds),
            "candidates": n,
            "budget": b,
            "keep": keep,
        })
        if n == 1 or b >= max_budget:
            break
        n = keep
        budget = min(float(max_budget), budget * eta)
    return rounds


def select_survivors(scores_by_arm, eta=2):
    """Promote top ceil(n / eta) arms with deterministic tie-break by arm name."""
    check(eta > 1, "eta must be > 1")
    check(scores_by_arm, "scores_by_arm must be non-empty")
    items = []
    for name, score in scores_by_arm.items():
        val = float(score)
        check(math.isfinite(val), f"non-finite score for {name}")
        items.append((name, val))
    keep = max(1, math.ceil(len(items) / eta))
    ranked = sorted(items, key=lambda item: (-item[1], item[0]))
    return [name for name, _ in ranked[:keep]]


def _build_league_env(out_dir, args):
    bot = (args.bot or (league.HOME / f"target/fast/ares-bot{league.EXE}")).resolve()
    judge = (args.judge or (league.HOME / f"judge-main/RaArena{league.EXE}")).resolve()
    host = (args.host or (league.HOME / f"judge-rust/release/ra-arena-vera{league.EXE}")).resolve()
    game = (args.game or (ROOT / "runtime/yr")).resolve()
    rules = (args.rules or (ROOT / "ini/rulesmd.ini")).resolve()
    art = (args.art or (ROOT / "ini/artmd.ini")).resolve()
    terrain = args.terrain.resolve() if args.terrain else None

    frozen = out_dir / f"ares-bot{league.EXE}"
    shutil.copy2(bot, frozen)

    rules_dir = str(Path(__file__).resolve().parents[1] / "rules")
    if rules_dir not in sys.path:
        sys.path.insert(0, rules_dir)
    from atlas import build, load_map
    maps = {}
    for name in args.maps:
        raw = load_map(game / "multimd.mix", name)
        data = build(raw, rules.read_bytes(), league.MAPS[name])
        maps[name] = data
        _write_json_x(out_dir / f"{name}.json", data)

    return dict(bot=frozen, judge=judge, host=host, game=game, rules=rules,
                art=art, terrain=terrain, maps=maps, atlas_dir=out_dir)


def _league_ns(out_dir, env, scenario, params_path, frames, timeout):
    return SimpleNamespace(
        out=out_dir,
        frozen=env["bot"],
        judge=env["judge"],
        host=env["host"],
        game=env["game"],
        rules=env["rules"],
        art=env["art"],
        terrain=env["terrain"],
        layer=[],
        maps=env["maps"],
        atlas_path=env["atlas_dir"] / f"{scenario['map']}.json",
        waypoints=None,
        public=False,
        public_defender=False,
        nodes=192,
        short_game=True,
        entry="adaptive",
        focus="adaptive",
        ablate=[],
        tune=[],
        params=params_path,
        tap=False,
        superweapons=False,
        redeploy=False,
        crates=False,
        mode=None,
        diagnostics=True,
        record_economy=False,
        frames=frames,
        timeout=timeout,
        shroud=scenario["shroud"],
        fog=False,
        credits=10000,
        units=0,
        trace=False,
        fixture=None,
        stage=ROOT / "runtime/cpp-sparring",
    )


def run_spsa(reg, param_names, config, out_dir, *, allow_training=False,
             eval_pair_fn=None, initial_params=None, league_args=None):
    """Run SPSA iterations, writing per-iter params, history.jsonl, and best-params.json."""
    out_dir = Path(out_dir)
    if eval_pair_fn is None:
        check(allow_training, "require --allow-training before launching real games")
    out_dir.mkdir(parents=True, exist_ok=False)

    env = _build_league_env(out_dir, league_args) if eval_pair_fn is None else None

    def _eval_and_record(k, params_plus, params_minus):
        plus_path = out_dir / f"iter-{k:03d}-plus.json"
        minus_path = out_dir / f"iter-{k:03d}-minus.json"
        _write_json_x(plus_path, export_params(params_plus, reg, f"spsa iter {k} plus"))
        _write_json_x(minus_path, export_params(params_minus, reg, f"spsa iter {k} minus"))
        if eval_pair_fn is not None:
            return eval_pair_fn(k, params_plus, params_minus)

        n_pairs = max(1, int(getattr(league_args, "pairs_per_iter", 1)))
        iter_dir = out_dir / f"iter-{k:03d}"
        valid_scores = []
        scenarios = []
        opp_forfeits = 0
        for p in range(n_pairs):
            idx = k * n_pairs + p
            sc = {
                "map": league_args.maps[idx % len(league_args.maps)],
                "side": league_args.side,
                "enemy_side": league_args.enemy_side,
                "opponent": league_args.opponent,
                "seed": league_args.seed_base + idx,
                "swap": bool(idx % 2),
                "shroud": bool((idx // 2) % 2),
            }
            scenarios.append(sc)
            task = (sc["map"], sc["side"], sc["enemy_side"], sc["opponent"],
                    sc["seed"], sc["swap"], "asymmetric", 4, "balanced")
            pair_dir = iter_dir if n_pairs == 1 else (iter_dir / f"pair-{p:02d}")
            plus_dir = pair_dir / "plus"
            minus_dir = pair_dir / "minus"
            plus_dir.mkdir(parents=True)
            minus_dir.mkdir(parents=True)
            p_row = league.play(
                _league_ns(plus_dir, env, sc, plus_path, league_args.frames, league_args.timeout),
                (0, task))
            m_row = league.play(
                _league_ns(minus_dir, env, sc, minus_path, league_args.frames, league_args.timeout),
                (0, task))
            p_out = p_row.get("outcome")
            m_out = m_row.get("outcome")
            p_opp = _is_opp_forfeit(p_row)
            m_opp = _is_opp_forfeit(m_row)
            check(p_out in VALID or p_opp, f"invalid game outcome at iter {k}: plus={p_out}")
            check(m_out in VALID or m_opp, f"invalid game outcome at iter {k}: minus={m_out}")
            if p_opp or m_opp:
                opp_forfeits += 1
                continue
            valid_scores.append((SCORE[p_out], SCORE[m_out]))

        if not valid_scores:
            return None, None, {
                "iter": k,
                "skipped": "opponent_forfeit",
                "opponent_forfeits": opp_forfeits,
                "scenarios": scenarios,
            }
        avg_plus = sum(sp for sp, _ in valid_scores) / len(valid_scores)
        avg_minus = sum(sm for _, sm in valid_scores) / len(valid_scores)
        meta = {
            "scenario": scenarios[0],
            "valid_pairs": len(valid_scores),
            "opponent_forfeits": opp_forfeits,
        }
        if n_pairs > 1:
            meta["scenarios"] = scenarios
        return avg_plus, avg_minus, meta

    state = init_state(reg, param_names, config, initial_params=initial_params)
    for _ in range(config.iterations):
        state = spsa_step(state, _eval_and_record, reg, param_names)

    with (out_dir / "history.jsonl").open("x", encoding="utf-8") as f:
        for entry in state.history:
            f.write(json.dumps(entry) + "\n")

    best = state.best_params if state.best_params is not None else state_params(state, reg, param_names)
    best_doc = export_params(best, reg, f"spsa best (k={state.best_k}, seed={config.seed})")
    _write_json_x(out_dir / "best-params.json", best_doc)
    return state, best_doc


def _load_registry(bot=None, describe_json=None):
    if describe_json is not None:
        return registry.parse(_read_json(describe_json))
    return registry.load(bot or (league.HOME / f"target/fast/ares-bot{league.EXE}"))


def _resolve_layer_params(reg, a):
    if a.params_prefix or a.param:
        return select_params(reg, prefixes=a.params_prefix, names=a.param, include_all=False)
    if a.layer == "micro":
        return select_params(reg, prefixes=MICRO_PREFIXES)
    if a.layer == "macro":
        return select_params(reg, prefixes=MACRO_PREFIXES)
    return select_params(reg, include_all=True)


def cmd_run(a):
    check(a.allow_training, "require --allow-training before launching real games")
    frames = LAYER_FRAMES[a.layer] if a.frames is None else a.frames
    check(160 <= frames <= 200000 and frames % 16 == 0, "invalid frames")
    out = _validate_runs_dir(a.out)
    reg = _load_registry(a.bot, a.describe_json)
    param_names = _resolve_layer_params(reg, a)
    cfg = SpsaConfig(
        a=a.a,
        c=a.c,
        A=a.A,
        alpha=a.alpha,
        gamma=a.gamma,
        iterations=a.iterations,
        seed=a.seed,
        grad_clip=a.grad_clip,
    )
    league_args = SimpleNamespace(
        bot=a.bot, judge=a.judge, host=a.host, game=a.game, rules=a.rules,
        art=a.art, terrain=a.terrain, maps=a.map, side=a.side,
        enemy_side=a.enemy_side, opponent=a.opponent, seed_base=a.seed_base,
        frames=frames, timeout=a.timeout,
    )
    state, best_doc = run_spsa(
        reg, param_names, cfg, out,
        allow_training=a.allow_training,
        league_args=league_args,
    )
    print(json.dumps({
        "iterations": state.k,
        "best_k": state.best_k,
        "best_score": state.best_score,
        "best_params": best_doc["params"],
        "opponent_forfeits": getattr(state, "opponent_forfeits", 0),
        "out": str(out),
    }, indent=2))
    return 0


def cmd_halving_plan(a):
    schedule = halving_schedule(a.candidates, a.min_budget, a.max_budget, eta=a.eta)
    print(json.dumps({
        "candidates": a.candidates,
        "min_budget": a.min_budget,
        "max_budget": a.max_budget,
        "eta": a.eta,
        "rounds": schedule,
    }, indent=2))
    return 0


def parse_args(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    r = sub.add_parser("run")
    r.add_argument("--bot", type=Path)
    r.add_argument("--describe-json", type=Path)
    r.add_argument("--params-prefix", action="append", default=[])
    r.add_argument("--param", action="append", default=[])
    r.add_argument("--layer", choices=("micro", "macro", "full"), default="full")
    r.add_argument("--out", type=Path, required=True)
    r.add_argument("--allow-training", action="store_true")
    r.add_argument("--iterations", type=int, default=50)
    r.add_argument("--seed", type=int, default=42)
    r.add_argument("--a", type=float, default=0.25)
    r.add_argument("--c", type=float, default=0.12)
    r.add_argument("--A", type=float, default=10.0)
    r.add_argument("--alpha", type=float, default=0.602)
    r.add_argument("--gamma", type=float, default=0.101)
    r.add_argument("--grad-clip", type=float, default=5.0)
    r.add_argument("--judge", type=Path)
    r.add_argument("--host", type=Path)
    r.add_argument("--game", type=Path)
    r.add_argument("--rules", type=Path)
    r.add_argument("--art", type=Path)
    r.add_argument("--terrain", type=Path)
    r.add_argument("--map", nargs="+", choices=league.MAPS, default=["PCOFDUNE.MAP"])
    r.add_argument("--side", type=int, choices=range(10), default=6)
    r.add_argument("--enemy-side", type=int, choices=range(10), default=0)
    r.add_argument("--opponent", default="native-brutal")
    r.add_argument("--seed-base", type=int, default=1000)
    r.add_argument("--frames", type=int, default=None,
                   help="frames per game (default: 6000 micro, 30000 macro, 60000 full)")
    r.add_argument("--timeout", type=int, default=1200)

    h = sub.add_parser("halving-plan")
    h.add_argument("--candidates", type=int, required=True)
    h.add_argument("--min-budget", type=int, required=True)
    h.add_argument("--max-budget", type=int, required=True)
    h.add_argument("--eta", type=float, default=2.0)

    a = p.parse_args(argv)
    if a.cmd == "run" and a.frames is None:
        a.frames = LAYER_FRAMES[a.layer]
    return a


def main(argv=None):
    a = parse_args(argv)
    return {"run": cmd_run, "halving-plan": cmd_halving_plan}[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, TypeError, IndexError) as error:
        sys.exit(f"spsa failed: {error}")
