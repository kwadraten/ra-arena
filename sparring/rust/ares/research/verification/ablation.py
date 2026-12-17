"""Random group/factorial ablation across Ares modules.

Designs deterministic paired ablation masks (with optional replay zero-trigger
filtering and module dependency propagation), runs paired matches via
league.play (requiring --allow-training), and estimates simultaneous main
effects via ridge-regularized OLS with paired bootstrap confidence intervals.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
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

import league
import registry

ROOT = league.ROOT
VALID = ("win", "loss", "draw", "timeout")
SCORE = {"win": 1.0, "loss": -1.0, "draw": 0.0, "timeout": 0.0}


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


def _validate_runs_out(path, *, is_dir=False):
    out = Path(path).resolve()
    runs = (ROOT / "runs").resolve()
    check(out.is_relative_to(runs) and out != runs, "output must live under runs/")
    if not is_dir:
        check(out.parent.is_dir(), f"output directory missing: {out.parent}")
    check(not out.exists() and not out.is_symlink(), f"output already exists: {out}")
    return out


def _write_json_x(path, doc):
    with Path(path).open("x", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=2)


def load_modules(bot=None, describe_json=None):
    """Load module tuple from --describe-json or a bot binary."""
    if describe_json is not None:
        return registry.parse(_read_json(describe_json)).modules
    binary = bot or (league.HOME / f"target/fast/ares-bot{league.EXE}")
    return registry.load(binary).modules


def load_deps(path, modules=None):
    """Load dependency mapping {parent: [children]} and validate module names."""
    doc = _read_json(path)
    check(isinstance(doc, dict), "deps must be a JSON object")
    known = set(modules) if modules is not None else None
    deps = {}
    for parent, children in doc.items():
        check(isinstance(parent, str) and isinstance(children, list)
              and all(isinstance(c, str) for c in children), f"bad deps entry for {parent}")
        if known is not None:
            check(parent in known, f"unknown parent module in deps: {parent}")
            for child in children:
                check(child in known, f"unknown child module in deps: {child}")
        deps[parent] = list(dict.fromkeys(children))
    return deps


def expand_deps(disabled, deps):
    """Transitive closure of disabled modules under parent -> [children] deps."""
    if not deps:
        return sorted(set(disabled))
    seen = set()
    stack = list(disabled)
    while stack:
        mod = stack.pop()
        if mod in seen:
            continue
        seen.add(mod)
        for child in deps.get(mod, ()):
            if child not in seen:
                stack.append(child)
    return sorted(seen)


def filter_zero_trigger(modules, diverge_summary=None):
    """Exclude modules with diverged == 0 in replay summarize output.

    Zero divergence in replay means the module did not trigger on the tapped
    games; we record its observed trigger rate (0.0) without claiming zero effect.
    """
    if diverge_summary is None:
        return list(modules), {}
    doc = _read_json(diverge_summary) if isinstance(diverge_summary, (str, Path)) else diverge_summary
    check(isinstance(doc, dict) and doc.get("schema") == 1
          and isinstance(doc.get("variants"), dict), "bad diverge summary")
    variants = doc["variants"]
    active, skipped = [], {}
    for mod in modules:
        info = variants.get(mod)
        if info is not None and info.get("diverged") == 0:
            skipped[mod] = {
                "trigger_rate": float(info.get("fraction", 0.0)),
                "games": int(info.get("games", 0)),
                "diverged": 0,
            }
        else:
            active.append(mod)
    return active, skipped


def build_design(modules, n_pairs, *, seed=42, prob=0.15, deps=None,
                 diverge_summary=None, scenarios=None):
    """Generate N deterministic paired ablation masks."""
    check(modules and len(set(modules)) == len(modules), "modules must be non-empty and unique")
    check(isinstance(n_pairs, int) and n_pairs >= 1, "n_pairs must be >= 1")
    check(0.0 < prob < 1.0, "prob must be in (0, 1)")
    deps = dict(deps or {})
    active, skipped = filter_zero_trigger(modules, diverge_summary)
    check(active, "no active modules remaining after filtering")
    active_set = set(active)
    rng = random.Random(seed)
    pairs = []
    for pair_id in range(n_pairs):
        ablate = [m for m in active if rng.random() < prob]
        effective = [m for m in expand_deps(ablate, deps) if m in active_set]
        entry = {
            "pair_id": pair_id,
            "ablate": ablate,
            "disabled": effective,
        }
        if scenarios:
            entry["scenario"] = scenarios[pair_id % len(scenarios)]
        pairs.append(entry)
    return {
        "schema": 1,
        "seed": seed,
        "prob": prob,
        "n_pairs": n_pairs,
        "all_modules": list(modules),
        "active_modules": active,
        "skipped_zero_trigger": skipped,
        "deps": deps,
        "pairs": pairs,
    }


def _solve_gauss(A, b):
    """Gaussian elimination with partial pivoting for p x p system A x = b."""
    p = len(b)
    if p == 0:
        return []
    aug = [row[:] + [b[i]] for i, row in enumerate(A)]
    for col in range(p):
        piv = max(range(col, p), key=lambda r: abs(aug[r][col]))
        check(abs(aug[piv][col]) > 1e-15, "singular linear system")
        if piv != col:
            aug[col], aug[piv] = aug[piv], aug[col]
        diag = aug[col][col]
        for r in range(col + 1, p):
            factor = aug[r][col] / diag
            if factor:
                for c in range(col, p + 1):
                    aug[r][c] -= factor * aug[col][c]
    x = [0.0] * p
    for r in range(p - 1, -1, -1):
        s = aug[r][p] - sum(aug[r][c] * x[c] for c in range(r + 1, p))
        x[r] = s / aug[r][r]
    return x


def _solve_spd(A, b):
    """Cholesky solver for SPD system A x = b, with Gaussian fallback."""
    p = len(b)
    if p == 0:
        return []
    L = [[0.0] * p for _ in range(p)]
    for i in range(p):
        for j in range(i + 1):
            s = A[i][j] - sum(L[i][k] * L[j][k] for k in range(j))
            if i == j:
                if s <= 1e-15:
                    return _solve_gauss(A, b)
                L[i][j] = math.sqrt(s)
            else:
                L[i][j] = s / L[j][j]
    y = [0.0] * p
    for i in range(p):
        y[i] = (b[i] - sum(L[i][k] * y[k] for k in range(i))) / L[i][i]
    x = [0.0] * p
    for i in range(p - 1, -1, -1):
        x[i] = (y[i] - sum(L[k][i] * x[k] for k in range(i + 1, p))) / L[i][i]
    return x


def fit_ridge(row_cols, deltas, n_cols, ridge=0.1):
    """Solve (X^T X + ridge * I) beta = X^T y from sparse binary row indices."""
    check(ridge >= 0.0, "ridge must be non-negative")
    if n_cols == 0:
        return []
    xtx = [[ridge if i == j else 0.0 for j in range(n_cols)] for i in range(n_cols)]
    xty = [0.0] * n_cols
    for cols, dy in zip(row_cols, deltas):
        for i in cols:
            xty[i] += dy
            for j in cols:
                xtx[i][j] += 1.0
    return _solve_spd(xtx, xty)


def _quantile(sorted_vals, q):
    if not sorted_vals:
        return 0.0
    if len(sorted_vals) == 1:
        return sorted_vals[0]
    pos = q * (len(sorted_vals) - 1)
    lo = int(math.floor(pos))
    hi = min(len(sorted_vals) - 1, lo + 1)
    frac = pos - lo
    return sorted_vals[lo] * (1.0 - frac) + sorted_vals[hi] * frac


def analyze_trials(trials, modules=None, *, deps=None, skipped_zero_trigger=None,
                   ridge=0.1, bootstrap=200, seed=42):
    """Fit ridge OLS main effects and paired bootstrap 95% CIs."""
    check(bootstrap >= 1, "bootstrap must be >= 1")
    deps = dict(deps or {})
    skipped = dict(skipped_zero_trigger or {})

    valid_trials = []
    excluded = 0
    opponent_forfeits = 0
    inferred = set()
    for t in trials:
        raw_dis = t.get("disabled")
        if raw_dis is None:
            raw_dis = t.get("ablate", ())
        eff = expand_deps(raw_dis, deps) if deps else sorted(set(raw_dis))
        inferred.update(eff)
        opp_forfeit = bool(t.get("opponent_forfeit"))
        delta = t.get("delta")
        is_valid = (not opp_forfeit) and bool(t.get("valid", True)) and delta is not None and math.isfinite(float(delta))
        if not is_valid:
            excluded += 1
            if opp_forfeit:
                opponent_forfeits += 1
            continue
        valid_trials.append((eff, float(delta)))

    check(valid_trials, "no valid paired trials to analyze")
    active = list(modules) if modules is not None else sorted(inferred)
    check(active, "no modules to analyze")
    index = {m: i for i, m in enumerate(active)}

    row_cols = [tuple(sorted({index[m] for m in eff if m in index})) for eff, _ in valid_trials]
    deltas = [dy for _, dy in valid_trials]
    n_valid = len(valid_trials)
    p = len(active)

    beta = fit_ridge(row_cols, deltas, p, ridge=ridge)
    counts = [0] * p
    for cols in row_cols:
        for j in cols:
            counts[j] += 1

    rng = random.Random(seed)
    boot = [[] for _ in range(p)]
    for _ in range(bootstrap):
        sample = [rng.randrange(n_valid) for _ in range(n_valid)]
        b_beta = fit_ridge([row_cols[i] for i in sample],
                           [deltas[i] for i in sample], p, ridge=ridge)
        for j in range(p):
            boot[j].append(b_beta[j])

    effects = {}
    for j, mod in enumerate(active):
        vals = sorted(boot[j])
        ci_low = _quantile(vals, 0.025)
        ci_high = _quantile(vals, 0.975)
        mean_b = sum(vals) / len(vals)
        se = math.sqrt(sum((v - mean_b) ** 2 for v in vals) / (len(vals) - 1)) if len(vals) > 1 else 0.0
        if ci_high < 0.0:
            flag = "helpful"
        elif ci_low > 0.0:
            flag = "harmful"
        else:
            flag = "inconclusive"
        effects[mod] = {
            "beta": beta[j],
            "se": se,
            "ci_low": ci_low,
            "ci_high": ci_high,
            "n_disabled": counts[j],
            "flag": flag,
        }

    ranking = sorted(active, key=lambda m: (-abs(effects[m]["beta"]), m))
    return {
        "schema": 1,
        "total_pairs": len(trials),
        "valid_pairs": n_valid,
        "excluded": excluded,
        "opponent_forfeits": opponent_forfeits,
        "ridge": ridge,
        "bootstrap": bootstrap,
        "seed": seed,
        "modules": effects,
        "ranking": ranking,
        "skipped_zero_trigger": skipped,
    }


def _load_trials(path):
    p = Path(path)
    if p.suffix.lower() == ".jsonl":
        trials = []
        with p.open("r", encoding="utf-8-sig") as f:
            for line in f:
                s = line.strip()
                if s:
                    trials.append(json.loads(s))
        return trials
    doc = _read_json(p)
    if isinstance(doc, list):
        return doc
    check(isinstance(doc, dict), "results must be JSON list or object")
    if "trials" in doc:
        return doc["trials"]
    if "pairs" in doc:
        return doc["pairs"]
    raise ValueError("unrecognized results JSON format")


def _score_summary(doc):
    check(isinstance(doc, dict), "summary must be a JSON object")
    if "rows" in doc:
        rows = doc.get("rows")
        check(isinstance(rows, list) and rows, "missing summary rows")
    elif "outcome" in doc:
        rows = [doc]
    else:
        raise ValueError("missing summary rows")
    scores = []
    has_opp_forfeit = False
    has_other_invalid = False
    for row in rows:
        outcome = row.get("outcome")
        if outcome not in VALID:
            if _is_opp_forfeit(row):
                has_opp_forfeit = True
            else:
                has_other_invalid = True
            continue
        scores.append(SCORE[outcome])
    if has_opp_forfeit or has_other_invalid:
        return None, False, has_opp_forfeit
    return sum(scores) / len(scores), True, False


def trials_from_summaries(design, pairs_or_dir):
    """Build trial records from design JSON and matched base/masked summary.json files."""
    pairs = design["pairs"]
    trials = []
    if isinstance(pairs_or_dir, (str, Path)) and Path(pairs_or_dir).is_dir():
        root = Path(pairs_or_dir)
        for p in pairs:
            pid = p["pair_id"]
            base_path = root / f"pair-{pid:04d}" / "base" / "summary.json"
            masked_path = root / f"pair-{pid:04d}" / "masked" / "summary.json"
            if not base_path.is_file() or not masked_path.is_file():
                trials.append({"pair_id": pid, "disabled": p["disabled"], "delta": None, "valid": False,
                               "opponent_forfeit": False})
                continue
            b_score, b_ok, b_opp = _score_summary(_read_json(base_path))
            m_score, m_ok, m_opp = _score_summary(_read_json(masked_path))
            opp_forfeit = b_opp or m_opp
            valid = b_ok and m_ok and not opp_forfeit
            trials.append({
                "pair_id": pid,
                "disabled": p["disabled"],
                "delta": (m_score - b_score) if valid else None,
                "valid": valid,
                "opponent_forfeit": opp_forfeit,
            })
        return trials

    files = list(pairs_or_dir)
    check(len(files) == 2 * len(pairs), "expected 2 summary files (base, masked) per design pair")
    for p, base_file, masked_file in zip(pairs, files[0::2], files[1::2]):
        b_score, b_ok, b_opp = _score_summary(_read_json(base_file))
        m_score, m_ok, m_opp = _score_summary(_read_json(masked_file))
        opp_forfeit = b_opp or m_opp
        valid = b_ok and m_ok and not opp_forfeit
        trials.append({
            "pair_id": p["pair_id"],
            "disabled": p["disabled"],
            "delta": (m_score - b_score) if valid else None,
            "valid": valid,
            "opponent_forfeit": opp_forfeit,
        })
    return trials


def _build_league_env(out_dir, args, design=None):
    """Prepare shared bot snapshot and map atlases for league.play."""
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
    map_names = list(getattr(args, "maps", None) or ())
    if design is not None:
        for pair in design.get("pairs", ()):
            sc = pair.get("scenario")
            if isinstance(sc, dict) and sc.get("map"):
                map_names.append(sc["map"])
    map_names = list(dict.fromkeys(map_names))
    check(map_names, "at least one map is required")
    maps = {}
    for name in map_names:
        check(name in league.MAPS, f"unknown map: {name}")
        raw = load_map(game / "multimd.mix", name)
        data = build(raw, rules.read_bytes(), league.MAPS[name])
        maps[name] = data
        _write_json_x(out_dir / f"{name}.json", data)

    return dict(bot=frozen, judge=judge, host=host, game=game, rules=rules,
                art=art, terrain=terrain, maps=maps, atlas_dir=out_dir)


def _league_ns(out_dir, env, scenario, ablate, frames, timeout):
    atlas_dir = env.get("atlas_dir", out_dir.parent.parent)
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
        atlas_path=atlas_dir / f"{scenario['map']}.json",
        waypoints=None,
        public=False,
        public_defender=False,
        nodes=192,
        short_game=True,
        entry="adaptive",
        focus="adaptive",
        ablate=list(ablate),
        tune=[],
        params=None,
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


def run_design(design, out_dir, *, allow_training=False, runner=None,
               ridge=0.1, bootstrap=200, seed=42, league_args=None, jobs=None):
    """Execute paired base vs masked trials and analyze results."""
    out_dir = Path(out_dir)
    if runner is None:
        check(allow_training, "require --allow-training before launching real games")
    if jobs is None:
        if league_args is not None and getattr(league_args, "jobs", None) is not None:
            jobs = int(league_args.jobs)
        else:
            jobs = int(os.environ.get("ARES_JOBS", "1"))
    else:
        jobs = int(jobs)
    check(1 <= jobs <= 64, "jobs must be in 1..64")
    out_dir.mkdir(parents=True, exist_ok=False)

    pairs = design["pairs"]
    if runner is not None:
        def _eval_runner(pair):
            res = runner(pair)
            if isinstance(res, tuple):
                b_row, m_row = res
                b_ok = b_row.get("outcome") in VALID
                m_ok = m_row.get("outcome") in VALID
                opp_forfeit = _is_opp_forfeit(b_row) or _is_opp_forfeit(m_row)
                valid = b_ok and m_ok and not opp_forfeit
                delta = (SCORE[m_row["outcome"]] - SCORE[b_row["outcome"]]) if valid else None
                return {
                    "pair_id": pair["pair_id"],
                    "disabled": pair["disabled"],
                    "delta": delta,
                    "valid": valid,
                    "opponent_forfeit": opp_forfeit,
                }
            opp_forfeit = bool(res.get("opponent_forfeit"))
            valid = bool(res.get("valid", True)) and not opp_forfeit
            return {
                "pair_id": res.get("pair_id", pair["pair_id"]),
                "disabled": res.get("disabled", pair["disabled"]),
                "delta": None if opp_forfeit else res.get("delta"),
                "valid": valid,
                "opponent_forfeit": opp_forfeit,
            }

        if jobs == 1:
            trials = [_eval_runner(pair) for pair in pairs]
        else:
            with ThreadPoolExecutor(max_workers=jobs) as pool:
                trials = list(pool.map(_eval_runner, pairs))
    else:
        env = _build_league_env(out_dir, league_args, design=design)

        def _eval_league(pair):
            pid = pair["pair_id"]
            sc = pair.get("scenario") or {
                "map": league_args.maps[pid % len(league_args.maps)],
                "side": league_args.side,
                "enemy_side": league_args.enemy_side,
                "opponent": league_args.opponent,
                "seed": league_args.seed_base + pid,
                "swap": bool(pid % 2),
                "shroud": bool((pid // 2) % 2),
            }
            task = (sc["map"], sc["side"], sc["enemy_side"], sc["opponent"],
                    sc["seed"], sc["swap"], "asymmetric", 4, "balanced")
            pair_dir = out_dir / f"pair-{pid:04d}"
            base_dir = pair_dir / "base"
            masked_dir = pair_dir / "masked"
            base_dir.mkdir(parents=True)
            masked_dir.mkdir(parents=True)
            b_row = league.play(
                _league_ns(base_dir, env, sc, [], league_args.frames, league_args.timeout),
                (0, task))
            m_row = league.play(
                _league_ns(masked_dir, env, sc, pair["ablate"], league_args.frames, league_args.timeout),
                (0, task))
            opp_forfeit = _is_opp_forfeit(b_row) or _is_opp_forfeit(m_row)
            valid = b_row.get("outcome") in VALID and m_row.get("outcome") in VALID and not opp_forfeit
            delta = (SCORE[m_row["outcome"]] - SCORE[b_row["outcome"]]) if valid else None
            return {
                "pair_id": pid,
                "disabled": pair["disabled"],
                "delta": delta,
                "valid": valid,
                "opponent_forfeit": opp_forfeit,
            }

        if jobs == 1:
            trials = [_eval_league(pair) for pair in pairs]
        else:
            with ThreadPoolExecutor(max_workers=jobs) as pool:
                trials = list(pool.map(_eval_league, pairs))

    trials.sort(key=lambda t: int(t["pair_id"]))

    with (out_dir / "trials.jsonl").open("x", encoding="utf-8") as f:
        for row in trials:
            f.write(json.dumps(row) + "\n")

    report = analyze_trials(
        trials,
        modules=design["active_modules"],
        deps=design.get("deps"),
        skipped_zero_trigger=design.get("skipped_zero_trigger"),
        ridge=ridge,
        bootstrap=bootstrap,
        seed=seed,
    )
    _write_json_x(out_dir / "report.json", report)
    return report


def cmd_design(a):
    out = _validate_runs_out(a.out)
    modules = load_modules(a.bot, a.describe_json)
    deps = load_deps(a.deps, modules) if a.deps else {}
    scenarios = None
    if a.map:
        scenarios = [
            {
                "map": a.map[i % len(a.map)],
                "side": a.side,
                "enemy_side": a.enemy_side,
                "opponent": a.opponent,
                "seed": a.seed_base + i,
                "swap": bool(i % 2),
                "shroud": bool((i // 2) % 2),
            }
            for i in range(a.pairs)
        ]
    doc = build_design(
        modules,
        a.pairs,
        seed=a.seed,
        prob=a.prob,
        deps=deps,
        diverge_summary=a.diverge_summary,
        scenarios=scenarios,
    )
    _write_json_x(out, doc)
    print(json.dumps({
        "pairs": doc["n_pairs"],
        "active_modules": len(doc["active_modules"]),
        "skipped_zero_trigger": len(doc["skipped_zero_trigger"]),
        "out": str(out),
    }))
    return 0


def cmd_analyze(a):
    design = _read_json(a.design) if a.design else None
    modules = design["active_modules"] if design else None
    deps = load_deps(a.deps, modules) if a.deps else (design.get("deps") if design else None)
    skipped = design.get("skipped_zero_trigger") if design else None
    if a.results:
        trials = _load_trials(a.results)
    elif design and a.results_dir:
        trials = trials_from_summaries(design, a.results_dir)
    elif design and a.summaries:
        trials = trials_from_summaries(design, a.summaries)
    else:
        raise ValueError("provide --results, or --design with --results-dir / --summaries")
    report = analyze_trials(
        trials,
        modules=modules,
        deps=deps,
        skipped_zero_trigger=skipped,
        ridge=a.ridge,
        bootstrap=a.bootstrap,
        seed=a.seed,
    )
    if a.out:
        _write_json_x(a.out, report)
    print(json.dumps(report, indent=2))
    return 0


def cmd_run(a):
    check(a.allow_training, "require --allow-training before launching real games")
    jobs = a.jobs if a.jobs is not None else int(os.environ.get("ARES_JOBS", "1"))
    check(1 <= jobs <= 64, "jobs must be in 1..64")
    out = _validate_runs_out(a.out, is_dir=True)
    design = _read_json(a.design)
    league_args = SimpleNamespace(
        bot=a.bot, judge=a.judge, host=a.host, game=a.game, rules=a.rules,
        art=a.art, terrain=a.terrain, maps=a.map, side=a.side,
        enemy_side=a.enemy_side, opponent=a.opponent, seed_base=a.seed_base,
        frames=a.frames, timeout=a.timeout, jobs=jobs,
    )
    report = run_design(
        design,
        out,
        allow_training=a.allow_training,
        ridge=a.ridge,
        bootstrap=a.bootstrap,
        seed=a.seed,
        league_args=league_args,
        jobs=jobs,
    )
    print(json.dumps(report, indent=2))
    return 0


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    d = sub.add_parser("design")
    d.add_argument("--bot", type=Path)
    d.add_argument("--describe-json", type=Path)
    d.add_argument("--diverge-summary", type=Path)
    d.add_argument("--deps", type=Path)
    d.add_argument("--pairs", type=int, default=64)
    d.add_argument("--seed", type=int, default=42)
    d.add_argument("--prob", type=float, default=0.15)
    d.add_argument("--map", nargs="+", choices=league.MAPS, default=["PCOFDUNE.MAP"])
    d.add_argument("--side", type=int, choices=range(10), default=6)
    d.add_argument("--enemy-side", type=int, choices=range(10), default=0)
    d.add_argument("--opponent", default="native-brutal")
    d.add_argument("--seed-base", type=int, default=1000)
    d.add_argument("--out", type=Path, required=True)

    an = sub.add_parser("analyze")
    an.add_argument("--results", type=Path)
    an.add_argument("--design", type=Path)
    an.add_argument("--results-dir", type=Path)
    an.add_argument("--summaries", nargs="+", type=Path)
    an.add_argument("--deps", type=Path)
    an.add_argument("--ridge", type=float, default=0.1)
    an.add_argument("--bootstrap", type=int, default=200)
    an.add_argument("--seed", type=int, default=42)
    an.add_argument("--out", type=Path)

    r = sub.add_parser("run")
    r.add_argument("--design", type=Path, required=True)
    r.add_argument("--out", type=Path, required=True)
    r.add_argument("--allow-training", action="store_true")
    r.add_argument("--bot", type=Path)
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
    r.add_argument("--frames", type=int, default=60000)
    r.add_argument("--timeout", type=int, default=1200)
    r.add_argument("--jobs", type=int, default=None,
                   help="concurrent pairs in 1..64 (default: ARES_JOBS or 1)")
    r.add_argument("--ridge", type=float, default=0.1)
    r.add_argument("--bootstrap", type=int, default=200)
    r.add_argument("--seed", type=int, default=42)

    a = p.parse_args(argv)
    return {"design": cmd_design, "analyze": cmd_analyze, "run": cmd_run}[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, TypeError, IndexError) as error:
        sys.exit(f"ablation failed: {error}")
