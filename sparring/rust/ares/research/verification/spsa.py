"""SPSA numeric optimizer, sequential paired stopping, and successive halving.

All learning is external to Ares. Numeric perturbations operate in normalized
[0, 1] parameter space (log-scaled when scale == "log" and min > 0), project
every candidate back onto registry bounds and integer constraints, and validate
exported --params JSON via registry.check_tune.

A parameter only receives gradient when its two arms were shown to issue
different orders on the same recorded inputs (`run --tap`), or when the
`activity` subcommand measured that it changes orders at all. The final
parameters are selected on one fixed panel, never by comparing probe arms that
played different scenarios.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, replace
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
from types import SimpleNamespace

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import evolution
import league
import registry
import replay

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


def gradient_terms(param_names, params_plus, params_minus, meta=None, active=None):
    """Names whose perturbation may carry gradient in this iteration.

    A score difference says nothing about a parameter whose two arms issue the
    same orders. Measured action divergence for the pair wins, then a measured
    per-parameter activity mask, and only then integer inequality.
    """
    changed = [n for n in param_names if params_plus[n] != params_minus[n]]
    if not changed:
        return []
    measured = meta.get("action_divergence") if isinstance(meta, dict) else None
    if isinstance(measured, dict):
        return [n for n in changed if measured.get(n)]
    if active is not None:
        return [n for n in changed if n in active]
    return changed


def spsa_step(state, eval_pair_fn, reg, param_names, active=None):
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

    terms = gradient_terms(param_names, params_plus, params_minus, meta, active)
    diff = score_plus - score_minus
    grad = []
    for name, s in zip(param_names, delta):
        if name in terms:
            grad.append(diff / (2.0 * ck * s))
        else:
            grad.append(0.0)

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
        "iter": k,
        "ak": ak,
        "ck": ck,
        "delta": list(delta),
        "score_plus": score_plus,
        "score_minus": score_minus,
        "params_plus": params_plus,
        "params_minus": params_minus,
        "center_before": state_params(state, reg, param_names),
        "center_params": center_params,
        "gradient_terms": terms,
        "zero_terms": [n for n in param_names if n not in terms],
        "theta_moved": math.sqrt(sum((b - a) ** 2 for a, b in zip(state.theta, theta_next))),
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


def _atomic_write(path, text):
    """Replace `path` with `text` in one step so a killed run leaves a whole file."""
    tmp = Path(path).with_name(Path(path).name + ".tmp")
    with tmp.open("w", encoding="utf-8", newline="\n") as f:
        f.write(text)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def export_state(state, reg, param_names):
    """A restorable checkpoint: center, probe-best and the optimizer gains."""
    cfg = state.config
    return {
        "schema": 1,
        "k": state.k,
        "theta": list(state.theta),
        "center_params": state_params(state, reg, param_names),
        "best_score": state.best_score,
        "best_params": state.best_params,
        "best_k": state.best_k,
        "opponent_forfeits": state.opponent_forfeits,
        "config": {f: getattr(cfg, f) for f in
                   ("a", "c", "A", "alpha", "gamma", "iterations", "seed", "grad_clip")},
    }


def load_state(path, param_names, config, history_path=None):
    """Rebuild a SpsaState from state.json. The iteration budget may differ; the gains may not."""
    doc = _read_json(path)
    check(doc.get("schema") == 1, "unsupported state file")
    for key in ("a", "c", "A", "alpha", "gamma", "seed", "grad_clip"):
        check(float(doc["config"][key]) == float(getattr(config, key)),
              f"resume needs the same {key}")
    theta = tuple(float(x) for x in doc["theta"])
    check(len(theta) == len(param_names), "state does not match the selected parameters")
    history = ()
    if history_path is not None and Path(history_path).is_file():
        history = tuple(json.loads(line) for line in
                        Path(history_path).read_text(encoding="utf-8").splitlines() if line.strip())
        check(len(history) == int(doc["k"]), "history and state disagree")
    return SpsaState(
        k=int(doc["k"]), theta=theta, config=config,
        best_score=doc["best_score"], best_params=doc["best_params"], best_k=doc["best_k"],
        history=history, opponent_forfeits=int(doc.get("opponent_forfeits", 0)),
    )


def checkpoint(state, reg, param_names, out_dir):
    """Persist history and state after one iteration."""
    _atomic_write(out_dir / "history.jsonl", "".join(json.dumps(e) + "\n" for e in state.history))
    _atomic_write(out_dir / "state.json", json.dumps(export_state(state, reg, param_names), indent=1))


def timeout_reward(game_dir, *, host=None, game=None, timeout=300):
    """Capped asset-difference reward for a timeout, from verified full-map snapshots."""
    pos = Path(game_dir) / "positions.jsonl"
    if not pos.is_file():
        check(host is not None and game is not None,
              f"asset scoring of a timeout needs the host and game dir: {game_dir}")
        cfg, rep = Path(game_dir) / "match/engine/round-1.json", Path(game_dir) / "match/replays/round-1.json"
        check(cfg.is_file() and rep.is_file(), f"missing replay for {game_dir}")
        job = subprocess.run(
            [str(host), "verify", "--ra2-dir", str(game), "--config", str(cfg),
             "--replay", str(rep), "--review-snapshots", str(pos)],
            capture_output=True, text=True, timeout=timeout,
        )
        check(job.returncode == 0 and pos.is_file(),
              f"snapshot review failed for {game_dir}: {(job.stderr or job.stdout)[-300:]}")
    snaps = [json.loads(line) for line in pos.read_text(encoding="utf-8").splitlines() if line.strip()]
    return evolution.reward("timeout", snaps) if snaps else 0.0


def row_score(row, game_dir, *, timeout_score="zero", host=None, game=None):
    """win +1, loss -1, draw 0; a timeout is 0 (`zero`) or the snapshot reward (`asset`)."""
    out = row["outcome"]
    if out == "timeout" and timeout_score == "asset":
        return timeout_reward(game_dir, host=host, game=game)
    return SCORE[out]


def _replace_flag(args, flag, value):
    """Return args with the value after `flag` replaced, or the pair appended."""
    out = list(args)
    if flag in out:
        i = out.index(flag)
        check(i + 1 < len(out), f"dangling {flag}")
        out[i + 1] = str(value)
    else:
        out += [flag, str(value)]
    return out


def pair_diverges(game_dir, bot, params_path, timeout=900):
    """Replay the game's recorded inputs with other parameters.

    True when at least one reply differs from what was recorded, i.e. the two
    parameter sets do not issue the same orders on the same observations.
    """
    binary, args, in_bytes, expected = replay.load(game_dir, bot)
    res = replay.divergence(binary, _replace_flag(args, "--params", params_path),
                            in_bytes, expected, False, timeout)
    return res["first_divergence"] is not None


def activity_variants(reg, param_names, center, delta):
    """{name: (plus, minus) | None} for one-at-a-time +-delta probes in normalized space."""
    theta = encode_params(project({n: center[n] for n in param_names}, reg), reg, param_names)
    out = {}
    for i, name in enumerate(param_names):
        up, um = list(theta), list(theta)
        up[i], um[i] = _clamp(theta[i] + delta, 0.0, 1.0), _clamp(theta[i] - delta, 0.0, 1.0)
        pair = (decode_params(up, reg, param_names)[name], decode_params(um, reg, param_names)[name])
        out[name] = pair if pair[0] != pair[1] else None
    return out


def summarize_activity(variants, probe, games, min_games=1):
    """Per-parameter action divergence. probe(name, value) returns the game indices that diverged."""
    params = {}
    for name, pair in variants.items():
        if pair is None:
            params[name] = {"plus": None, "minus": None, "rounded_away": True, "games_tested": 0,
                            "divergent_games": 0, "active": False}
            continue
        seen = set()
        for value in pair:
            seen |= set(probe(name, value))
        params[name] = {"plus": pair[0], "minus": pair[1], "rounded_away": False,
                        "games_tested": games, "divergent_games": len(seen),
                        "active": len(seen) >= min_games}
    active = [n for n, row in params.items() if row["active"]]
    return {"params": params, "active": active, "inactive": [n for n in params if n not in active]}


def _recorded_params(game):
    """Params a recorded game was played with, from its config: {} when it used registry defaults."""
    cfg = json.loads((Path(game) / "config.json").read_bytes().decode("utf-8-sig"))
    args = list(cfg["bots"]["ares"]["args"])
    return league.read_params(Path(args[args.index("--params") + 1])) if "--params" in args else {}


def panel_scenarios(league_args, count, seed_base):
    """Fixed evaluation panel: every candidate and the baseline play the same games."""
    return [
        dict(map=league_args.maps[i % len(league_args.maps)], side=league_args.side,
             enemy_side=league_args.enemy_side, opponent=league_args.opponent,
             seed=seed_base + i, swap=bool(i % 2), shroud=bool((i // 2) % 2))
        for i in range(count)
    ]


def evaluate_panel(scenarios, candidates, baseline, play_one):
    """{tag: score, paired_diff, games} on one fixed panel.

    play_one(params, scenario) returns a score or None for an opponent forfeit.
    A scenario the baseline lost to a forfeit is dropped for every arm. Any
    other invalid game fails the selection.
    """
    base = [play_one(baseline, sc) for sc in scenarios]
    keep = [i for i, s in enumerate(base) if s is not None]
    check(keep, "no valid panel scenario for the baseline")
    table = {}
    for tag, params in candidates:
        rows = [play_one(params, sc) for sc in scenarios]
        check(all(rows[i] is not None for i in keep), f"invalid panel game for {tag}")
        scores = [rows[i] for i in keep]
        diffs = [rows[i] - base[i] for i in keep]
        table[tag] = {"score": sum(scores) / len(scores),
                      "paired_diff": sum(diffs) / len(diffs), "games": len(keep)}
    return table


def select_candidate(table):
    """Largest paired advantage over the baseline, then raw score; earlier candidates win ties."""
    best = None
    for tag, res in table.items():
        if best is None or (res["paired_diff"], res["score"]) > (
                table[best]["paired_diff"], table[best]["score"]):
            best = tag
    return best


def panel_candidates(entries, start_params, final_params, keep):
    """Start, final center and the best-scoring probe arms, deduplicated, in preference order."""
    arms = sorted((e for e in entries if "score_plus" in e),
                  key=lambda e: -max(e["score_plus"], e["score_minus"]))
    pool = [("start", dict(start_params)), ("final", dict(final_params))]
    for e in arms:
        sign = "plus" if e["score_plus"] >= e["score_minus"] else "minus"
        pool.append((f"iter-{e['k']:03d}-{sign}", dict(e[f"params_{sign}"])))
    out, seen = [], set()
    for tag, params in pool:
        key = json.dumps(params, sort_keys=True)
        if len(out) < 2 + keep and key not in seen:
            seen.add(key)
            out.append((tag, params))
    return out


def run_spsa(reg, param_names, config, out_dir, *, allow_training=False,
             eval_pair_fn=None, initial_params=None, league_args=None,
             active=None, resume_state=None):
    """Run SPSA iterations, checkpoint after each one, and select on a fixed panel.

    Writes per-iter params, then history.jsonl and state.json after every
    iteration, and best-params.json at the end. With real games the best
    parameters come from a fixed panel where the start, the final center and a
    few frozen probe arms are compared with the registry baseline. With an
    injected evaluator they are the best probe arm, which is not a validated
    choice; selection.json says which method produced the file.
    """
    out_dir = Path(out_dir)
    if eval_pair_fn is None:
        check(allow_training, "require --allow-training before launching real games")
    out_dir.mkdir(parents=True, exist_ok=False)

    env = _build_league_env(out_dir, league_args) if eval_pair_fn is None else None
    timeout_score = getattr(league_args, "timeout_score", "zero") if league_args else "zero"

    def _task(sc):
        return (sc["map"], sc["side"], sc["enemy_side"], sc["opponent"],
                sc["seed"], sc["swap"], "asymmetric", 4, "balanced")

    def _valid_score(row, game_dir):
        check(row.get("outcome") in VALID, f"invalid game outcome in {game_dir}: {row.get('outcome')}")
        return row_score(row, game_dir, timeout_score=timeout_score,
                         host=env["host"], game=env["game"])

    def _eval_and_record(k, params_plus, params_minus):
        plus_path = out_dir / f"iter-{k:03d}-plus.json"
        minus_path = out_dir / f"iter-{k:03d}-minus.json"
        _write_json_x(plus_path, export_params(params_plus, reg, f"spsa iter {k} plus"))
        _write_json_x(minus_path, export_params(params_minus, reg, f"spsa iter {k} minus"))
        if eval_pair_fn is not None:
            return eval_pair_fn(k, params_plus, params_minus)

        n_pairs = max(1, int(getattr(league_args, "pairs_per_iter", 1)))
        use_tap = bool(getattr(league_args, "tap", False))
        iter_dir = out_dir / f"iter-{k:03d}"
        valid_scores = []
        scenarios = []
        opp_forfeits = 0
        diverged = None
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
            pair_dir = iter_dir if n_pairs == 1 else (iter_dir / f"pair-{p:02d}")
            plus_dir = pair_dir / "plus"
            minus_dir = pair_dir / "minus"
            plus_dir.mkdir(parents=True)
            minus_dir.mkdir(parents=True)
            plus_game, minus_game = plus_dir / "0000", minus_dir / "0000"
            p_row = league.play(
                _league_ns(plus_dir, env, sc, plus_path, league_args.frames, league_args.timeout),
                (0, _task(sc)))
            p_opp = _is_opp_forfeit(p_row)
            if not p_opp:
                p_score = _valid_score(p_row, plus_game)
            # The minus arm is only needed when the pair counts.
            m_row = league.play(
                _league_ns(minus_dir, env, sc, minus_path, league_args.frames, league_args.timeout),
                (0, _task(sc)))
            m_out = m_row.get("outcome")
            m_opp = _is_opp_forfeit(m_row)
            check(m_out in VALID or m_opp, f"invalid game outcome at iter {k}: minus={m_out}")
            if p_opp or m_opp:
                opp_forfeits += 1
                continue
            m_score = _valid_score(m_row, minus_game)
            valid_scores.append((p_score, m_score))
            if use_tap and diverged is not True:
                diverged = pair_diverges(plus_game, env["bot"], minus_path,
                                         timeout=league_args.timeout)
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
            "timeout_score": timeout_score,
        }
        if n_pairs > 1:
            meta["scenarios"] = scenarios
        if diverged is not None:
            changed = {n for n in param_names if params_plus[n] != params_minus[n]}
            if active is not None:
                changed &= set(active)
            meta["action_divergence"] = {n: bool(diverged) and n in changed for n in param_names}
            meta["pair_issues_same_orders"] = not diverged
        return avg_plus, avg_minus, meta

    if resume_state is not None:
        state = load_state(resume_state, param_names, config,
                           Path(resume_state).with_name("history.jsonl"))
    else:
        state = init_state(reg, param_names, config, initial_params=initial_params)
    start_params = state_params(state, reg, param_names)
    for _ in range(config.iterations):
        state = spsa_step(state, _eval_and_record, reg, param_names, active=active)
        checkpoint(state, reg, param_names, out_dir)
    final_params = state_params(state, reg, param_names)

    selection = {"method": "probe_arm", "held_out": False,
                 "note": "scored on rotating scenarios; confirm on a fixed panel before use"}
    if env is not None and getattr(league_args, "select_panels", 0) > 0:
        scenarios = panel_scenarios(league_args, league_args.select_panels, league_args.select_seed_base)
        candidates = panel_candidates(state.history, start_params, final_params,
                                      league_args.select_candidates)
        baseline = project({k: reg.default(k) for k in reg.params}, reg)
        panel_dir = out_dir / "panel"
        counter = iter(range(10_000))

        def play_one(params, sc):
            game_dir = panel_dir / f"{next(counter):03d}"
            game_dir.mkdir(parents=True)
            path = game_dir / "params.json"
            _write_json_x(path, export_params(params, reg, "spsa panel"))
            row = league.play(
                _league_ns(game_dir, env, sc, path, league_args.frames, league_args.timeout),
                (0, _task(sc)))
            return None if _is_opp_forfeit(row) else _valid_score(row, game_dir / "0000")

        table = evaluate_panel(scenarios, candidates, baseline, play_one)
        best_tag = select_candidate(table)
        best = dict(dict(candidates)[best_tag])
        selection = {"method": "fixed_panel", "held_out": True, "selected": best_tag,
                     "baseline": "registry defaults", "scenarios": scenarios, "candidates": table}
    else:
        best_tag = "probe"
        best = dict(state.best_params) if state.best_params is not None else final_params
    best_doc = export_params(best, reg, f"spsa {selection['method']} ({best_tag}, seed={config.seed})")
    _write_json_x(out_dir / "selection.json", selection)
    _write_json_x(out_dir / "best-params.json", best_doc)
    return state, best_doc


def cmd_run(a):
    check(a.allow_training, "require --allow-training before launching real games")
    frames = a.frames if a.frames is not None else LAYER_FRAMES[a.layer or "full"]
    check(160 <= frames <= 200000 and frames % 16 == 0, "invalid frames")
    check(a.layer is not None or a.params_prefix or a.param,
          "choose the parameters explicitly: --layer, --params-prefix or --param (no implicit full set)")
    check(a.pairs_per_iter >= 1, "--pairs-per-iter must be >= 1")
    check(a.select_panels >= 0 and a.select_candidates >= 1, "bad --select-panels or --select-candidates")
    out = _validate_runs_dir(a.out)
    reg = _load_registry(a.bot, a.describe_json)
    param_names = _resolve_layer_params(reg, a)
    dropped = []
    if a.activity is not None:
        mask = _read_json(a.activity)
        check(mask.get("schema") == 1 and mask.get("registry") == reg.digest,
              "activity file is missing or was measured on another registry")
        active = set(mask["active"])
        dropped = [n for n in param_names if n not in active]
        param_names = [n for n in param_names if n in active]
        check(param_names, "no selected parameter changes any recorded order")
    initial_params = league.read_params(a.initial_params) if a.initial_params else None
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
        frames=frames, timeout=a.timeout, pairs_per_iter=a.pairs_per_iter,
        tap=a.tap, timeout_score=a.timeout_score,
        select_panels=a.select_panels, select_seed_base=a.select_seed_base,
        select_candidates=a.select_candidates,
    )
    state, best_doc = run_spsa(
        reg, param_names, cfg, out,
        allow_training=a.allow_training,
        league_args=league_args,
        initial_params=initial_params,
        resume_state=a.resume_state,
    )
    print(json.dumps({
        "iterations": state.k,
        "parameters": param_names,
        "inactive_dropped": dropped,
        "probe_best_k": state.best_k,
        "probe_best_score": state.best_score,
        "best_params": best_doc["params"],
        "opponent_forfeits": getattr(state, "opponent_forfeits", 0),
        "out": str(out),
    }, indent=2))
    return 0


def cmd_activity(a):
    """Measure which parameters change the bot's orders on recorded inputs."""
    out = _validate_runs_dir(a.out)
    check(a.tap_game, "pass at least one --tap-game recorded with league.py --tap")
    check(0 < a.delta < 1, "--delta must be in (0, 1)")
    reg = _load_registry(a.bot, a.describe_json)
    param_names = _resolve_layer_params(reg, a)
    center = {k: reg.default(k) for k in param_names}
    if a.initial_params:
        center.update({k: v for k, v in league.read_params(a.initial_params).items() if k in center})
    center = project(center, reg)
    variants = activity_variants(reg, param_names, center, a.delta)
    loaded = []
    for game in a.tap_game:
        recorded = _recorded_params(game)
        for name in param_names:
            check(recorded.get(name, reg.default(name)) == center[name],
                  f"{game} was recorded with another {name}; pass its --initial-params")
        loaded.append((*replay.load(game, a.bot), str(game)))

    def probe(name, value):
        def one(i):
            binary, args, in_bytes, expected = loaded[i][:4]
            res = replay.divergence(binary, [*args, "--tune", f"{name}={value}"],
                                    in_bytes, expected, False, a.timeout)
            return i if res["first_divergence"] is not None else None
        with ThreadPoolExecutor(max_workers=a.jobs) as pool:
            return {i for i in pool.map(one, range(len(loaded))) if i is not None}

    doc = summarize_activity(variants, probe, len(loaded), a.min_games)
    doc.update(schema=1, registry=reg.digest, delta=a.delta, center=center,
               param_names=param_names, games=[row[4] for row in loaded])
    _write_json_x(out, doc)
    print(json.dumps({k: doc[k] for k in ("active", "inactive")}, indent=2))
    return 0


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
    r.add_argument("--layer", choices=("micro", "macro", "full"), default=None,
                   help="parameter set; required unless --param/--params-prefix is given")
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
    r.add_argument("--initial-params", type=Path,
                   help="start center instead of the registry defaults")
    r.add_argument("--pairs-per-iter", type=int, default=1,
                   help="paired games per iteration and arm")
    r.add_argument("--timeout-score", choices=("zero", "asset"), default="asset",
                   help="asset: timeouts get the capped snapshot reward (needs the host)")
    r.add_argument("--tap", action="store_true",
                   help="record the plus arm and zero the gradient when both arms issue the same orders")
    r.add_argument("--activity", type=Path,
                   help="activity.json from the activity subcommand; drops inactive parameters")
    r.add_argument("--resume-state", type=Path,
                   help="state.json of an interrupted run; continues from its center")
    r.add_argument("--select-panels", type=int, default=8,
                   help="fixed games for the final selection; 0 keeps the probe-arm best")
    r.add_argument("--select-seed-base", type=int, default=5000)
    r.add_argument("--select-candidates", type=int, default=4,
                   help="frozen probe arms compared on the panel besides start and final")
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

    t = sub.add_parser("activity")
    t.add_argument("--bot", type=Path)
    t.add_argument("--describe-json", type=Path)
    t.add_argument("--params-prefix", action="append", default=[])
    t.add_argument("--param", action="append", default=[])
    t.add_argument("--layer", choices=("micro", "macro", "full"), default=None)
    t.add_argument("--initial-params", type=Path)
    t.add_argument("--tap-game", type=Path, action="append", default=[])
    t.add_argument("--delta", type=float, default=0.12)
    t.add_argument("--min-games", type=int, default=1,
                   help="recorded games a parameter must change to count as active")
    t.add_argument("--jobs", type=int, default=4, choices=range(1, 33))
    t.add_argument("--timeout", type=int, default=900)
    t.add_argument("--out", type=Path, required=True)

    h = sub.add_parser("halving-plan")
    h.add_argument("--candidates", type=int, required=True)
    h.add_argument("--min-budget", type=int, required=True)
    h.add_argument("--max-budget", type=int, required=True)
    h.add_argument("--eta", type=float, default=2.0)

    a = p.parse_args(argv)
    if a.cmd == "run" and a.frames is None and a.layer is not None:
        a.frames = LAYER_FRAMES[a.layer]
    return a


def main(argv=None):
    a = parse_args(argv)
    return {"run": cmd_run, "activity": cmd_activity,
            "halving-plan": cmd_halving_plan}[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, TypeError, IndexError) as error:
        sys.exit(f"spsa failed: {error}")
