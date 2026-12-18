"""Synthetic deterministic unit tests for spsa.py."""
import contextlib
import io
import json
import math
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
from dataclasses import replace
from types import SimpleNamespace
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import league
import registry
import spsa


def _make_registry():
    return registry.parse({
        "format": 1,
        "registry": "d" * 64,
        "modules": ["fronts", "kiting", "economy"],
        "params": [
            {"name": "fronts.push_min", "module": "fronts", "default": 2, "min": 1,
             "max": 12, "scale": "linear", "unit": "count", "doc": "low"},
            {"name": "fronts.push_max", "module": "fronts", "default": 6, "min": 1,
             "max": 12, "scale": "linear", "unit": "count", "doc": "high"},
            {"name": "economy.reserve_calm", "module": "economy", "default": 1200,
             "min": 0, "max": 6000, "scale": "linear", "unit": "credits", "doc": "floor"},
            {"name": "economy.raid_pct", "module": "economy", "default": 25,
             "min": 0, "max": 50, "scale": "linear", "unit": "pct", "doc": "raid"},
            {"name": "kiting.speed_pct", "module": "kiting", "default": 10,
             "min": 1, "max": 50, "scale": "linear", "unit": "pct", "doc": "speed"},
            {"name": "kiting.range_pct", "module": "kiting", "default": 15,
             "min": 1, "max": 50, "scale": "linear", "unit": "pct", "doc": "range"},
            {"name": "director.aggression_pct", "module": None, "default": 100,
             "min": 50, "max": 150, "scale": "linear", "unit": "pct", "doc": "agg"},
            {"name": "director.timeout_ms", "module": None, "default": 100,
             "min": 10, "max": 10000, "scale": "log", "unit": "ms", "doc": "log scale"},
        ],
        "constraints": [["fronts.push_min", "fronts.push_max"]],
        "styles": ["balanced", "pressure"],
        "planners": ["asymmetric"],
    })


class ProjectionAndScaleTests(unittest.TestCase):
    def test_project_enforces_bounds_and_constraints(self):
        reg = _make_registry()
        bad_cases = [
            {"fronts.push_min": 10, "fronts.push_max": 2, "economy.reserve_calm": -500},
            {"fronts.push_min": 99, "fronts.push_max": -10, "director.timeout_ms": 99999},
            {"fronts.push_min": 8.6, "fronts.push_max": 8.4},
            # Subset with only one half of constrained pair: must clamp against default.
            {"fronts.push_min": 11},
            {"fronts.push_max": 1},
        ]
        for raw in bad_cases:
            with self.subTest(raw=raw):
                proj = spsa.project(raw, reg)
                checked = reg.check_tune(list(proj.items()))
                self.assertLessEqual(checked["fronts.push_min"], checked["fronts.push_max"])
                for k, v in proj.items():
                    lo, hi = reg.bounds(k)
                    self.assertIs(type(v), int)
                    self.assertTrue(lo <= v <= hi)

    def test_log_scale_perturbation(self):
        reg = _make_registry()
        names = ["director.timeout_ms"]
        cfg = spsa.SpsaConfig(a=0.1, c=0.25, A=1.0, iterations=1, seed=7)
        state = spsa.init_state(reg, names, cfg)
        # Default 100 in log10([10, 10000]) sits at u = 1/3.
        self.assertAlmostEqual(state.theta[0], 1.0 / 3.0, places=6)

        seen = {}

        def capture(k, plus, minus):
            seen["plus"] = plus["director.timeout_ms"]
            seen["minus"] = minus["director.timeout_ms"]
            return 0.0, 0.0, None

        spsa.spsa_step(state, capture, reg, names)
        hi_val = max(seen["plus"], seen["minus"])
        lo_val = min(seen["plus"], seen["minus"])
        # Geometric midpoint of symmetric log perturbation around 100 is ~100.
        geom_mid = math.sqrt(hi_val * lo_val)
        self.assertAlmostEqual(geom_mid, 100.0, delta=3.0)
        self.assertGreater(hi_val - 100, 100 - lo_val)

    def test_select_params(self):
        reg = _make_registry()
        self.assertEqual(
            spsa.select_params(reg, prefixes=["fronts."]),
            ["fronts.push_min", "fronts.push_max"],
        )
        self.assertEqual(len(spsa.select_params(reg, include_all=True)), 8)
        self.assertEqual(
            spsa.select_params(reg, prefixes=spsa.MICRO_PREFIXES),
            ["kiting.speed_pct", "kiting.range_pct"],
        )
        self.assertEqual(
            spsa.select_params(reg, prefixes=spsa.MACRO_PREFIXES),
            ["fronts.push_min", "fronts.push_max", "economy.reserve_calm",
             "economy.raid_pct", "director.aggression_pct", "director.timeout_ms"],
        )
        with self.assertRaises(ValueError):
            spsa.select_params(reg)


class OptimizationTests(unittest.TestCase):
    def test_quadratic_optimization_8_params_with_constraint(self):
        reg = _make_registry()
        names = spsa.select_params(reg, include_all=True)
        target = {
            "fronts.push_min": 5,
            "fronts.push_max": 9,
            "economy.reserve_calm": 3600,
            "economy.raid_pct": 10,
            "kiting.speed_pct": 35,
            "kiting.range_pct": 30,
            "director.aggression_pct": 130,
            "director.timeout_ms": 1000,
        }

        def objective(params):
            total = 0.0
            for k in names:
                lo, hi = reg.bounds(k)
                if reg.params[k]["scale"] == "log" and lo > 0:
                    span = math.log(hi) - math.log(lo)
                    d = (math.log(params[k]) - math.log(target[k])) / span
                else:
                    span = float(hi - lo)
                    d = (params[k] - target[k]) / span
                total -= d * d
            return total

        initial = {k: reg.default(k) for k in names}
        initial_score = objective(initial)

        cfg = spsa.SpsaConfig(a=0.45, c=0.10, A=10.0, iterations=120, seed=123, grad_clip=5.0)
        with TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "spsa_out"

            def eval_pair(k, plus, minus):
                reg.check_tune(list(plus.items()))
                reg.check_tune(list(minus.items()))
                return objective(plus), objective(minus), {"iter": k}

            state, best_doc = spsa.run_spsa(
                reg, names, cfg, out_dir, eval_pair_fn=eval_pair,
            )
            self.assertTrue((out_dir / "iter-000-plus.json").is_file())
            self.assertTrue((out_dir / "iter-000-minus.json").is_file())
            self.assertTrue((out_dir / "history.jsonl").is_file())
            self.assertTrue((out_dir / "best-params.json").is_file())
            parsed = league.read_params(out_dir / "best-params.json")
            self.assertEqual(parsed, best_doc["params"])

        reg.check_tune(list(best_doc["params"].items()))
        best_score = objective(best_doc["params"])
        self.assertGreater(best_score, initial_score + 0.5)
        self.assertGreater(best_score, -0.15)
        center = spsa.state_params(state, reg, names)
        self.assertGreater(objective(center), -0.15)

    def test_determinism_same_seed_bit_identical(self):
        reg = _make_registry()
        names = spsa.select_params(reg, prefixes=["fronts.", "economy."])
        cfg = spsa.SpsaConfig(a=0.3, c=0.12, A=5.0, iterations=15, seed=99)

        def run_once():
            st = spsa.init_state(reg, names, cfg)
            for _ in range(cfg.iterations):
                st = spsa.spsa_step(
                    st,
                    lambda k, p, m: (
                        -abs(p["economy.reserve_calm"] - 2500) / 1000.0,
                        -abs(m["economy.reserve_calm"] - 2500) / 1000.0,
                        k,
                    ),
                    reg,
                    names,
                )
            return st

        s1 = run_once()
        s2 = run_once()
        self.assertEqual(s1.theta, s2.theta)
        self.assertEqual(s1.history, s2.history)
        self.assertEqual(s1.best_params, s2.best_params)

    def test_run_cli_requires_allow_training(self):
        with self.assertRaises(ValueError):
            spsa.main(["run", "--out", str(spsa.ROOT / "runs/spsa-no-auth")])

    def test_run_cli_layer_frame_and_timeout_defaults(self):
        out = str(spsa.ROOT / "runs/spsa-defaults-check")
        # The parameter set is never implied: without --layer the frames stay open.
        a_none = spsa.parse_args(["run", "--out", out])
        self.assertEqual((a_none.layer, a_none.frames), (None, None))
        with self.assertRaises(ValueError):
            spsa.cmd_run(a_none)
        a_full = spsa.parse_args(["run", "--layer", "full", "--out", out])
        self.assertEqual((a_full.layer, a_full.frames, a_full.timeout), ("full", 60000, 1200))
        a_macro = spsa.parse_args(["run", "--layer", "macro", "--out", out])
        self.assertEqual((a_macro.layer, a_macro.frames, a_macro.timeout), ("macro", 30000, 1200))
        a_micro = spsa.parse_args(["run", "--layer", "micro", "--out", out])
        self.assertEqual((a_micro.layer, a_micro.frames, a_micro.timeout), ("micro", 6000, 1200))
        a_override = spsa.parse_args(["run", "--layer", "micro", "--frames", "12000", "--out", out])
        self.assertEqual(a_override.frames, 12000)

        reg = _make_registry()
        captured = {}

        def fake_run_spsa(r, param_names, cfg, out_dir, **kwargs):
            captured["league_args"] = kwargs["league_args"]
            return SimpleNamespace(k=0, best_k=0, best_score=0.0), {"params": {}}

        runs_dir = spsa.ROOT / "runs"
        runs_dir.mkdir(exist_ok=True)
        with TemporaryDirectory(dir=runs_dir, prefix="spsa-test-") as tmp:
            target = Path(tmp) / "run_out"
            buf = io.StringIO()
            with patch.object(spsa, "_load_registry", return_value=reg), \
                    patch.object(spsa, "run_spsa", side_effect=fake_run_spsa), \
                    contextlib.redirect_stdout(buf):
                rc = spsa.main([
                    "run", "--layer", "macro", "--out", str(target), "--allow-training",
                ])
        self.assertEqual(rc, 0)
        self.assertEqual(captured["league_args"].frames, 30000)
        self.assertEqual(captured["league_args"].timeout, 1200)

    def test_opponent_forfeit_skips_iteration_and_averages_valid_pairs(self):
        reg = _make_registry()
        names = ["economy.reserve_calm", "fronts.push_min"]
        cfg = spsa.SpsaConfig(a=0.4, c=0.1, A=2.0, iterations=3, seed=11)
        init_theta = spsa.init_state(reg, names, cfg).theta

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            # Single pair per iter: iter 0 has p2 opponent forfeit, iter 1 & 2 are valid.
            out_dir = root / "spsa_skip"
            league_args = SimpleNamespace(
                maps=["PCOFDUNE.MAP"], side=6, enemy_side=0, opponent="opponent-bot",
                seed_base=100, frames=160, timeout=10,
            )
            calls = []

            def fake_play(ns, task):
                calls.append(ns.out)
                # First 2 calls are iter 0 (plus, minus): plus is opponent forfeit.
                if len(calls) == 1:
                    return {"outcome": "invalid", "opponent_forfeit": True}
                if len(calls) == 2:
                    return {"outcome": "win", "opponent_forfeit": False}
                # Iter 1 & 2: plus wins, minus loses.
                return {"outcome": "win" if "plus" in str(ns.out) else "loss", "opponent_forfeit": False}

            fake_env = {
                "bot": root / "bot", "judge": root / "judge", "host": root / "host",
                "game": root / "game", "rules": root / "rules", "art": root / "art",
                "terrain": None, "maps": {"PCOFDUNE.MAP": {}}, "atlas_dir": root,
            }
            with patch.object(spsa, "_build_league_env", return_value=fake_env), \
                    patch.object(league, "play", side_effect=fake_play):
                state, _ = spsa.run_spsa(
                    reg, names, cfg, out_dir, allow_training=True, league_args=league_args,
                )

            self.assertEqual(state.k, 3)
            self.assertEqual(state.opponent_forfeits, 1)
            history = [json.loads(line) for line in (out_dir / "history.jsonl").read_text(encoding="utf-8").splitlines()]
            self.assertEqual(len(history), 3)
            self.assertEqual(history[0]["iter"], 0)
            self.assertEqual(history[0]["skipped"], "opponent_forfeit")
            self.assertEqual(history[0]["center_params"], spsa.decode_params(init_theta, reg, names))
            # Iter 1 updated theta from the unchanged init_theta.
            self.assertNotEqual(state.theta, init_theta)

            # Multi-pair per iter: pair 0 is opponent forfeit, pair 1 is valid -> averages only pair 1.
            out_multi = root / "spsa_multi"
            cfg_multi = spsa.SpsaConfig(a=0.4, c=0.1, A=2.0, iterations=1, seed=11)
            league_multi = SimpleNamespace(
                maps=["PCOFDUNE.MAP"], side=6, enemy_side=0, opponent="opponent-bot",
                seed_base=200, frames=160, timeout=10, pairs_per_iter=2,
            )
            multi_outcomes = [
                {"outcome": "win", "opponent_forfeit": False},
                {"outcome": "invalid", "opponent_forfeit": True},
                {"outcome": "win", "opponent_forfeit": False},
                {"outcome": "loss", "opponent_forfeit": False},
            ]
            with patch.object(spsa, "_build_league_env", return_value=fake_env), \
                    patch.object(league, "play", side_effect=multi_outcomes):
                state_m, _ = spsa.run_spsa(
                    reg, names, cfg_multi, out_multi, allow_training=True, league_args=league_multi,
                )
            self.assertEqual(state_m.opponent_forfeits, 1)
            self.assertEqual(state_m.history[0]["score_plus"], 1.0)
            self.assertEqual(state_m.history[0]["score_minus"], -1.0)
            self.assertEqual(state_m.history[0]["meta"]["valid_pairs"], 1)

            # Ares fault, error, and unverified still fail closed.
            for bad_outcome in (
                {"outcome": "invalid", "opponent_forfeit": False},
                {"outcome": "error"},
                {"outcome": "unverified"},
            ):
                with self.subTest(bad_outcome=bad_outcome):
                    out_bad = root / f"spsa_bad_{bad_outcome['outcome']}_{bad_outcome.get('opponent_forfeit', '')}"
                    cfg1 = spsa.SpsaConfig(iterations=1, seed=11)
                    with patch.object(spsa, "_build_league_env", return_value=fake_env), \
                            patch.object(league, "play", side_effect=[bad_outcome, {"outcome": "win"}]), \
                            self.assertRaises(ValueError):
                        spsa.run_spsa(
                            reg, names, cfg1, out_bad, allow_training=True, league_args=league_args,
                        )

    def test_league_ns_resolves_atlas_dir_for_multi_pair_per_iter_and_uses_league_exe(self):
        reg = _make_registry()
        names = ["economy.reserve_calm", "fronts.push_min"]
        cfg = spsa.SpsaConfig(iterations=1, seed=17)
        rules_dir = str(Path(spsa.__file__).resolve().parents[1] / "rules")
        if rules_dir not in sys.path:
            sys.path.insert(0, rules_dir)
        import atlas

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            bot = root / "ares-bot"
            bot.write_bytes(b"#!/bin/sh\necho hi\n")
            bot.chmod(0o755)
            judge = root / "RaArena"
            host = root / "ra-arena-vera"
            game = root / "yr"
            game.mkdir()
            (game / "multimd.mix").write_bytes(b"mix")
            rules = root / "rulesmd.ini"
            rules.write_bytes(b"[General]\n")
            art = root / "artmd.ini"
            art.write_bytes(b"[General]\n")

            out_dir = root / "spsa_multi_atlas"
            league_args = SimpleNamespace(
                bot=bot, judge=judge, host=host, game=game, rules=rules, art=art,
                terrain=None, maps=["PCOFDUNE.MAP", "TOUROFEGYPT.MAP"],
                side=6, enemy_side=0, opponent="opponent-bot",
                seed_base=200, frames=160, timeout=10, pairs_per_iter=2,
            )

            seen_ns = []

            def fake_play(ns, task):
                seen_ns.append((ns.out, ns.atlas_path, ns.frozen))
                return {"outcome": "win" if "plus" in str(ns.out) else "loss", "opponent_forfeit": False}

            with patch.object(league, "EXE", ""), \
                    patch.object(atlas, "load_map", return_value=b"mapbytes"), \
                    patch.object(atlas, "build", side_effect=lambda raw, r, wp: {"source": "S", "rules": "R", "wp": list(wp)}), \
                    patch.object(spsa.shutil, "copy2", wraps=shutil.copy2) as spy_copy2, \
                    patch.object(league, "play", side_effect=fake_play):
                spsa.run_spsa(
                    reg, names, cfg, out_dir, allow_training=True, league_args=league_args,
                )

            spy_copy2.assert_called_once_with(bot.resolve(), out_dir / "ares-bot")
            self.assertEqual(len(seen_ns), 4)
            # First pair (p=0 -> PCOFDUNE.MAP) runs under iter-000/pair-00/plus and minus
            self.assertEqual(seen_ns[0][0], out_dir / "iter-000" / "pair-00" / "plus")
            self.assertEqual(seen_ns[0][1], out_dir / "PCOFDUNE.MAP.json")
            self.assertEqual(seen_ns[0][2], out_dir / "ares-bot")
            # Second pair (p=1 -> TOUROFEGYPT.MAP) runs under iter-000/pair-01/plus and minus
            self.assertEqual(seen_ns[2][0], out_dir / "iter-000" / "pair-01" / "plus")
            self.assertEqual(seen_ns[2][1], out_dir / "TOUROFEGYPT.MAP.json")
            self.assertTrue(seen_ns[0][1].is_file())
            self.assertTrue(seen_ns[2][1].is_file())


class SequentialAndHalvingTests(unittest.TestCase):
    def test_sequential_stopping_rules(self):
        # Never stops before min_n even with maximal positive effect.
        for n in range(1, 8):
            res = spsa.sequential_decision([2.0] * n, alpha=0.05, min_n=8, max_n=64)
            self.assertEqual(res["decision"], "continue")

        # Strong positive effect stops early with "accept".
        pos_decisions = [
            spsa.sequential_decision([2.0] * n, alpha=0.05, min_n=8, max_n=64)
            for n in range(8, 65)
        ]
        accept_idx = next(i for i, r in enumerate(pos_decisions) if r["decision"] == "accept")
        self.assertLess(pos_decisions[accept_idx]["n"], 64)

        # Strong negative effect stops early with "reject".
        neg_decisions = [
            spsa.sequential_decision([-2.0] * n, alpha=0.05, min_n=8, max_n=64)
            for n in range(8, 65)
        ]
        reject_idx = next(i for i, r in enumerate(neg_decisions) if r["decision"] == "reject")
        self.assertLess(neg_decisions[reject_idx]["n"], 64)

        # Zero effect continues for all n < max_n and stops at max_n.
        for n in range(1, 64):
            res = spsa.sequential_decision([0.0] * n, alpha=0.05, min_n=8, max_n=64)
            self.assertEqual(res["decision"], "continue")
        final = spsa.sequential_decision([0.0] * 64, alpha=0.05, min_n=8, max_n=64)
        self.assertEqual(final["decision"], "reject")

        with self.assertRaises(ValueError):
            spsa.sequential_decision([2.5] * 8)

    def test_halving_schedule_and_select_survivors_tie_break(self):
        sched = spsa.halving_schedule(9, 4, 32, eta=2)
        self.assertEqual(
            sched,
            [
                {"round": 0, "candidates": 9, "budget": 4, "keep": 5},
                {"round": 1, "candidates": 5, "budget": 8, "keep": 3},
                {"round": 2, "candidates": 3, "budget": 16, "keep": 2},
                {"round": 3, "candidates": 2, "budget": 32, "keep": 1},
            ],
        )
        scores = {"arm_c": 0.5, "arm_a": 0.5, "arm_b": 0.8, "arm_d": 0.1}
        self.assertEqual(spsa.select_survivors(scores, eta=2), ["arm_b", "arm_a"])

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = spsa.main([
                "halving-plan", "--candidates", "8", "--min-budget", "4", "--max-budget", "16",
            ])
        self.assertEqual(rc, 0)
        plan = json.loads(buf.getvalue())
        self.assertEqual(len(plan["rounds"]), 3)


class GradientEvidenceTests(unittest.TestCase):
    """A score difference is attributed only to parameters that changed the orders."""

    def _state(self, names, seed=5):
        reg = _make_registry()
        return reg, names, spsa.init_state(reg, names, spsa.SpsaConfig(a=0.5, c=0.2, A=1.0, iterations=1, seed=seed))

    def test_same_orders_zeroes_the_whole_gradient(self):
        reg, names, state = self._state(["economy.reserve_calm", "fronts.push_min"])
        before = state.theta
        seen = {}

        def same_orders(k, plus, minus):
            seen["differ"] = plus != minus
            return 1.0, -1.0, {"action_divergence": {n: False for n in names}}

        after = spsa.spsa_step(state, same_orders, reg, names)
        # Integer values differ (the legacy check would attribute the gap) yet nothing moves.
        self.assertTrue(seen["differ"])
        self.assertEqual(after.theta, before)
        self.assertEqual(after.history[0]["gradient_terms"], [])
        self.assertEqual(after.history[0]["theta_moved"], 0.0)
        self.assertEqual(after.history[0]["zero_terms"], names)

    def test_divergent_pair_attributes_only_measured_parameters(self):
        reg, names, state = self._state(["economy.reserve_calm", "fronts.push_min", "kiting.speed_pct"])
        legacy = spsa.spsa_step(
            state, lambda k, p, m: (1.0, -1.0, None), reg, names)
        measured = spsa.spsa_step(
            state,
            lambda k, p, m: (1.0, -1.0, {"action_divergence": {
                n: n != "kiting.speed_pct" and p[n] != m[n] for n in names}}),
            reg, names)
        self.assertEqual(measured.history[0]["gradient_terms"],
                         ["economy.reserve_calm", "fronts.push_min"])
        self.assertEqual(measured.history[0]["zero_terms"], ["kiting.speed_pct"])
        # The active coordinate moves as in the legacy update; the inactive one does not.
        self.assertEqual(measured.theta[0], legacy.theta[0])
        self.assertEqual(measured.theta[2], state.theta[2])
        self.assertNotEqual(measured.theta[0], state.theta[0])

    def test_activity_mask_restricts_the_fallback(self):
        reg, names, state = self._state(["economy.reserve_calm", "fronts.push_min"])
        masked = spsa.spsa_step(state, lambda k, p, m: (1.0, -1.0, None), reg, names,
                                active={"fronts.push_min"})
        self.assertEqual(masked.history[0]["gradient_terms"], ["fronts.push_min"])
        self.assertEqual(masked.theta[0], state.theta[0])
        self.assertEqual(
            spsa.gradient_terms(["a", "b"], {"a": 1, "b": 1}, {"a": 2, "b": 1}, None, None), ["a"])
        self.assertEqual(spsa.gradient_terms(["a", "b"], {"a": 1, "b": 1}, {"a": 2, "b": 1}, 7, None), ["a"])


class CheckpointAndSelectionTests(unittest.TestCase):
    def _eval(self, k, plus, minus):
        s = lambda p: -abs(p["economy.reserve_calm"] - 3000) / 1000.0
        return s(plus), s(minus), {"iter": k}

    def test_history_and_state_are_written_after_every_iteration_and_resume(self):
        reg = _make_registry()
        names = ["economy.reserve_calm", "fronts.push_min"]
        cfg = spsa.SpsaConfig(a=0.3, c=0.2, A=1.0, iterations=4, seed=3)

        class Stop(Exception):
            pass

        real = spsa.checkpoint

        def stop_after_three(state, r, n, out_dir):
            real(state, r, n, out_dir)
            if state.k == 3:
                raise Stop

        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "run"
            with patch.object(spsa, "checkpoint", side_effect=stop_after_three), self.assertRaises(Stop):
                spsa.run_spsa(reg, names, cfg, out, eval_pair_fn=self._eval)
            lines = (out / "history.jsonl").read_text(encoding="utf-8").splitlines()
            self.assertEqual([json.loads(x)["iter"] for x in lines], [0, 1, 2])
            saved = json.loads((out / "state.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["k"], 3)
            self.assertFalse((out / "best-params.json").exists())
            self.assertFalse(list(out.glob("*.tmp")))
            self.assertEqual(sorted(p.name for p in out.iterdir()),
                             sorted(["history.jsonl", "state.json"] +
                                    [f"iter-{i:03d}-{sign}.json" for i in range(3)
                                     for sign in ("minus", "plus")]))

            # Resume continues from the saved center and keeps the earlier history.
            resumed, best = spsa.run_spsa(reg, names, cfg, Path(tmp) / "resumed", eval_pair_fn=self._eval,
                                          resume_state=out / "state.json")
            self.assertEqual(resumed.k, 7)
            self.assertEqual([e["iter"] for e in resumed.history], list(range(7)))
            self.assertEqual(resumed.history[2], json.loads(lines[2]))
            # The first resumed step starts from the saved center, not from the registry defaults.
            self.assertEqual(resumed.history[3]["center_before"], saved["center_params"])
            # The gain schedule and the parameters are part of the checkpoint contract.
            with self.assertRaises(ValueError):
                spsa.run_spsa(reg, names, replace(cfg, a=0.9), Path(tmp) / "other", eval_pair_fn=self._eval,
                              resume_state=out / "state.json")
            with self.assertRaises(ValueError):
                spsa.run_spsa(reg, names[:1], cfg, Path(tmp) / "other2", eval_pair_fn=self._eval,
                              resume_state=out / "state.json")

    def test_injected_evaluator_labels_the_probe_arm_as_unvalidated(self):
        reg = _make_registry()
        names = ["economy.reserve_calm"]
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "probe"
            state, best = spsa.run_spsa(reg, names, spsa.SpsaConfig(iterations=2, seed=1), out,
                                        eval_pair_fn=self._eval)
            selection = json.loads((out / "selection.json").read_text(encoding="utf-8"))
            self.assertEqual(selection["method"], "probe_arm")
            self.assertFalse(selection["held_out"])
            # best-params.json stays a strict --params document.
            self.assertEqual(league.read_params(out / "best-params.json"), best["params"])

    def test_panel_scenarios_candidates_and_tie_breaking(self):
        args = SimpleNamespace(maps=["A", "B"], side=6, enemy_side=0, opponent="native-brutal")
        sc = spsa.panel_scenarios(args, 5, 700)
        self.assertEqual([(s["map"], s["seed"], s["swap"], s["shroud"]) for s in sc],
                         [("A", 700, False, False), ("B", 701, True, False),
                          ("A", 702, False, True), ("B", 703, True, True), ("A", 704, False, False)])
        entries = [
            {"k": 0, "score_plus": -0.2, "score_minus": 0.9, "params_plus": {"x": 1}, "params_minus": {"x": 9}},
            {"k": 1, "skipped": "opponent_forfeit"},
            {"k": 2, "score_plus": 0.5, "score_minus": -1.0, "params_plus": {"x": 5}, "params_minus": {"x": 3}},
        ]
        cands = spsa.panel_candidates(entries, {"x": 0}, {"x": 5}, 3)
        # Start, final, then probe arms by score; an arm equal to an earlier candidate is dropped.
        self.assertEqual([t for t, _ in cands], ["start", "final", "iter-000-minus"])
        self.assertEqual(len(spsa.panel_candidates(entries, {"x": 0}, {"x": 0}, 3)), 3)
        self.assertEqual([t for t, _ in spsa.panel_candidates(entries, {"x": 0}, {"x": 0}, 1)],
                         ["start", "iter-000-minus", "iter-002-plus"])
        self.assertEqual(dict(cands)["iter-000-minus"], {"x": 9})
        table = {"start": {"paired_diff": 0.5, "score": 0.1}, "final": {"paired_diff": 0.5, "score": 0.1}}
        self.assertEqual(spsa.select_candidate(table), "start")
        table["final"]["score"] = 0.9
        self.assertEqual(spsa.select_candidate(table), "final")
        table["final"]["paired_diff"] = 0.4
        self.assertEqual(spsa.select_candidate(table), "start")
        self.assertEqual(spsa.select_candidate({}), None)

    def test_evaluate_panel_pairs_against_the_baseline_and_fails_closed(self):
        # Scenario difficulty varies; only the paired difference may pick a winner.
        truth = {"base": [-1.0, -1.0, -1.0], "steady": [0.1, 0.1, 0.1], "spike": [-1.0, 1.0, -1.0]}

        def play_one(params, sc):
            return truth[params["who"]][sc["seed"]]
        scenarios = [dict(seed=i) for i in range(3)]
        table = spsa.evaluate_panel(scenarios, [("steady", {"who": "steady"}), ("spike", {"who": "spike"})],
                                    {"who": "base"}, play_one)
        self.assertEqual(table["steady"]["paired_diff"], 1.1)
        self.assertEqual(table["spike"]["paired_diff"], 2.0 / 3)
        self.assertEqual(spsa.select_candidate(table), "steady")
        # A baseline forfeit drops the scenario for every arm.
        truth["base"][2] = None
        table = spsa.evaluate_panel(scenarios, [("steady", {"who": "steady"})], {"who": "base"}, play_one)
        self.assertEqual(table["steady"]["games"], 2)
        self.assertEqual(table["steady"]["paired_diff"], 1.1)
        # A candidate forfeit on a kept scenario is not a free pass.
        truth["steady"][1] = None
        with self.assertRaises(ValueError):
            spsa.evaluate_panel(scenarios, [("steady", {"who": "steady"})], {"who": "base"}, play_one)

    def test_real_game_run_selects_on_the_fixed_panel(self):
        reg = _make_registry()
        names = ["economy.reserve_calm", "fronts.push_min"]
        cfg = spsa.SpsaConfig(a=0.5, c=0.3, A=1.0, iterations=2, seed=8)
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            league_args = SimpleNamespace(
                maps=["PCOFDUNE.MAP"], side=6, enemy_side=0, opponent="opponent-bot", seed_base=100,
                frames=160, timeout=10, select_panels=4, select_seed_base=900, select_candidates=2,
            )
            env = {"bot": root / "bot", "judge": root / "j", "host": root / "h", "game": root / "g",
                   "rules": root / "r", "art": root / "a", "terrain": None,
                   "maps": {"PCOFDUNE.MAP": {}}, "atlas_dir": root}
            calls = []

            def fake_play(ns, task):
                calls.append((ns.out, task))
                # Only a calm reserve of at least 3000 wins; the registry default (1200) loses.
                win = spsa.league.read_params(ns.params)["economy.reserve_calm"] >= 3000
                return {"outcome": "win" if win else "loss", "opponent_forfeit": False}

            with patch.object(spsa, "_build_league_env", return_value=env), \
                    patch.object(league, "play", side_effect=fake_play), \
                    patch.object(spsa, "checkpoint"):
                state, best = spsa.run_spsa(reg, names, cfg, root / "run", allow_training=True,
                                            league_args=league_args,
                                            initial_params={"economy.reserve_calm": 3000,
                                                            "fronts.push_min": 2})
            selection = json.loads((root / "run" / "selection.json").read_text(encoding="utf-8"))
            self.assertEqual(selection["method"], "fixed_panel")
            self.assertTrue(selection["held_out"])
            self.assertEqual(selection["selected"], "start")
            self.assertEqual(best["params"], spsa.project({"economy.reserve_calm": 3000,
                                                           "fronts.push_min": 2}, reg))
            self.assertEqual(selection["candidates"]["start"]["paired_diff"], 2.0)
            self.assertEqual(len(selection["scenarios"]), 4)
            # 2 iterations x (plus + minus), then one game per scenario per candidate (max 2 + 2 + baseline).
            panel = [c for c in calls if "panel" in c[0].parts]
            self.assertEqual(len(panel), 4 * (1 + len(selection["candidates"])))
            # The panel is identical for every candidate: same map, side, seed and swap.
            self.assertEqual(len({c[0].name for c in panel}), len(panel))
            seeds = {c[1][1][4] for c in panel}
            self.assertEqual(seeds, {900, 901, 902, 903})


class ActivityAndScoringTests(unittest.TestCase):
    def test_activity_variants_and_summary(self):
        reg = _make_registry()
        center = spsa.project({"kiting.speed_pct": 20, "kiting.range_pct": 15}, reg)
        center = {**{k: reg.default(k) for k in reg.params}, **center}
        names = ["kiting.speed_pct", "kiting.range_pct", "economy.reserve_calm"]
        variants = spsa.activity_variants(reg, names, center, 0.12)
        # 0.12 of the [1, 50] span is 5.88: 20 +- 5.88 rounds to 26 and 14.
        self.assertEqual(variants["kiting.speed_pct"], (26, 14))
        self.assertEqual(variants["economy.reserve_calm"], (1920, 480))
        # A step too small to change the integer cannot be probed.
        tiny = spsa.activity_variants(reg, names, center, 1e-9)
        self.assertIsNone(tiny["kiting.speed_pct"])

        def probe(name, value):
            return {0} if name == "kiting.speed_pct" and value == 26 else set()

        doc = spsa.summarize_activity(variants, probe, games=2)
        self.assertEqual(doc["active"], ["kiting.speed_pct"])
        self.assertEqual(doc["inactive"], ["kiting.range_pct", "economy.reserve_calm"])
        self.assertEqual(doc["params"]["kiting.speed_pct"]["divergent_games"], 1)
        strict = spsa.summarize_activity(variants, probe, games=2, min_games=2)
        self.assertEqual(strict["active"], [])
        gone = spsa.summarize_activity(tiny, probe, games=2)
        self.assertTrue(gone["params"]["kiting.speed_pct"]["rounded_away"])

    def test_pair_diverges_replays_recorded_inputs_with_the_other_params(self):
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "0000"
            game.mkdir()
            args = ["--atlas", "a.json", "k", "--params", "plus.json", "--planner", "asymmetric"]
            seen = []

            def fake_divergence(binary, replay_args, in_bytes, expected, full, timeout):
                seen.append((list(replay_args), full))
                return {"first_divergence": {"frame": 64} if "minus.json" in replay_args else None}

            with patch.object(spsa.replay, "load", return_value=(Path("bot"), args, b"in", b"out")), \
                    patch.object(spsa.replay, "divergence", side_effect=fake_divergence):
                self.assertTrue(spsa.pair_diverges(game, Path("bot"), "minus.json"))
                self.assertFalse(spsa.pair_diverges(game, Path("bot"), "plus.json"))
            self.assertEqual(seen[0][0], args[:4] + ["minus.json"] + args[5:])
            self.assertEqual(seen[1][0], args)
            self.assertFalse(seen[0][1] or seen[1][1])
            self.assertEqual(spsa._replace_flag(["--x", "1"], "--y", 2), ["--x", "1", "--y", "2"])
            with self.assertRaises(ValueError):
                spsa._replace_flag(["--x"], "--x", 2)

    def test_recorded_params_come_from_the_game_config(self):
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "0000"
            game.mkdir()
            (game / "config.json").write_text(json.dumps({"bots": {"ares": {"args": ["--planner", "x"]}}}),
                                              encoding="utf-8")
            self.assertEqual(spsa._recorded_params(game), {})
            (Path(tmp) / "p.json").write_text(json.dumps({"params": {"economy.reserve_calm": 7}}),
                                              encoding="utf-8")
            (game / "config.json").write_text(json.dumps(
                {"bots": {"ares": {"args": ["--params", str(Path(tmp) / "p.json")]}}}), encoding="utf-8")
            self.assertEqual(spsa._recorded_params(game), {"economy.reserve_calm": 7})

    def test_activity_command_measures_each_parameter_on_the_recordings(self):
        reg = _make_registry()
        with TemporaryDirectory(dir=spsa.ROOT / "runs", prefix="spsa-act-") as tmp:
            root = Path(tmp)
            for i in range(2):
                game = root / f"00{i:02d}"
                game.mkdir()
                (game / "config.json").write_text(json.dumps({"bots": {"ares": {"args": ["--rules", "r.ini"]}}}),
                                                  encoding="utf-8")
            probed = []

            def fake_divergence(binary, args, in_bytes, expected, full, timeout):
                name, value = args[-1].split("=")
                probed.append((name, int(value)))
                # Only a larger speed margin changes orders, and only on the second recording.
                return {"first_divergence": {"frame": 16} if name == "kiting.speed_pct" and
                        int(value) > 10 and b"game-1" in in_bytes else None}

            with patch.object(spsa, "_load_registry", return_value=reg), \
                    patch.object(spsa.replay, "load",
                                 side_effect=lambda g, b: (Path("bot"), ["--rules", "r.ini"],
                                                           f"game-{g.name[-1]}".encode(), b"out")), \
                    patch.object(spsa.replay, "divergence", side_effect=fake_divergence), \
                    contextlib.redirect_stdout(io.StringIO()) as buf:
                rc = spsa.main([
                    "activity", "--layer", "micro", "--tap-game", str(root / "0000"),
                    "--tap-game", str(root / "0001"), "--jobs", "2", "--out", str(root / "activity.json"),
                ])
            self.assertEqual(rc, 0)
            doc = json.loads((root / "activity.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["active"], ["kiting.speed_pct"])
            self.assertEqual(doc["params"]["kiting.speed_pct"]["divergent_games"], 1)
            self.assertEqual(doc["params"]["kiting.range_pct"]["games_tested"], 2)
            self.assertEqual(doc["registry"], reg.digest)
            self.assertEqual(sorted(set(probed)), [("kiting.range_pct", 9), ("kiting.range_pct", 21),
                                                   ("kiting.speed_pct", 4), ("kiting.speed_pct", 16)])
            # A recording made at other parameters is refused instead of measured against the wrong center.
            with patch.object(spsa, "_load_registry", return_value=reg), \
                    self.assertRaises(ValueError):
                spsa.main(["activity", "--layer", "micro", "--tap-game", str(root / "0000"),
                           "--initial-params", str(self._params(root)), "--out", str(root / "x.json")])

    @staticmethod
    def _params(root):
        path = root / "center.json"
        path.write_text(json.dumps({"params": {"kiting.speed_pct": 30}}), encoding="utf-8")
        return path

    def test_timeout_scoring(self):
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "0000"
            game.mkdir()
            self.assertEqual(spsa.row_score({"outcome": "timeout"}, game), 0.0)
            self.assertEqual(spsa.row_score({"outcome": "timeout"}, game, timeout_score="zero"), 0.0)
            self.assertEqual(spsa.row_score({"outcome": "win"}, game, timeout_score="asset"), 1.0)
            # Without snapshots the host must be supplied; an unverifiable timeout is an error.
            with self.assertRaises(ValueError):
                spsa.timeout_reward(game)
            snap = {"players": {"p1": {"stats": {"unitValue": 6000, "buildingValue": 4000}, "objects": []},
                                "p2": {"stats": {"unitValue": 1000, "buildingValue": 4000}, "objects": []}}}
            (game / "positions.jsonl").write_text(json.dumps(snap) + "\n", encoding="utf-8")
            self.assertAlmostEqual(spsa.row_score({"outcome": "timeout"}, game, timeout_score="asset"),
                                   0.2 * (5000 / 14600))


if __name__ == "__main__":
    unittest.main()
