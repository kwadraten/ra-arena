"""Synthetic deterministic unit tests for ablation.py."""
import contextlib
import io
import json
import math
import os
from pathlib import Path
import random
import shutil
import sys
from tempfile import TemporaryDirectory
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import ablation
import league

RUNS = ablation.ROOT / "runs"


def _temp_run_dir():
    RUNS.mkdir(exist_ok=True)
    return TemporaryDirectory(dir=RUNS, prefix="ablation-test-")


def _describe_doc(modules):
    return {
        "format": 1,
        "registry": "c" * 64,
        "modules": list(modules),
        "params": [],
        "constraints": [],
        "styles": ["balanced"],
        "planners": ["asymmetric"],
    }


class DesignTests(unittest.TestCase):
    def test_filters_zero_trigger_and_preserves_metadata(self):
        modules = ["alpha", "beta", "gamma", "delta"]
        summary = {
            "schema": 1,
            "games": 4,
            "variants": {
                "alpha": {"games": 4, "diverged": 3, "fraction": 0.75},
                "beta": {"games": 4, "diverged": 0, "fraction": 0.0},
                "gamma": {"games": 4, "diverged": 0, "fraction": 0.0},
                "delta": {"games": 4, "diverged": 1, "fraction": 0.25},
            },
        }
        with _temp_run_dir() as tmp:
            root = Path(tmp)
            desc = root / "describe.json"
            div = root / "diverge_sum.json"
            out = root / "design.json"
            desc.write_text(json.dumps(_describe_doc(modules)), encoding="utf-8")
            div.write_text(json.dumps(summary), encoding="utf-8")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = ablation.main([
                    "design",
                    "--describe-json", str(desc),
                    "--diverge-summary", str(div),
                    "--pairs", "12",
                    "--seed", "7",
                    "--prob", "0.3",
                    "--out", str(out),
                ])
            self.assertEqual(rc, 0)
            doc = json.loads(out.read_text(encoding="utf-8"))
        self.assertEqual(doc["active_modules"], ["alpha", "delta"])
        self.assertEqual(set(doc["skipped_zero_trigger"]), {"beta", "gamma"})
        for skipped in doc["skipped_zero_trigger"].values():
            self.assertEqual(skipped["trigger_rate"], 0.0)
            self.assertEqual(skipped["diverged"], 0)
            self.assertNotIn("useless", json.dumps(skipped).lower())
        for pair in doc["pairs"]:
            self.assertTrue(set(pair["ablate"]).issubset({"alpha", "delta"}))
            self.assertTrue(set(pair["disabled"]).issubset({"alpha", "delta"}))

    def test_dependency_propagation_sets_child_bits(self):
        modules = ["parent", "child", "grandchild", "other"]
        deps = {"parent": ["child"], "child": ["grandchild"]}
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            deps_path = root / "deps.json"
            deps_path.write_text(json.dumps(deps), encoding="utf-8")
            loaded = ablation.load_deps(deps_path, modules)
        design = ablation.build_design(
            modules, 40, seed=11, prob=0.35, deps=loaded,
        )
        saw_parent = False
        for pair in design["pairs"]:
            if "parent" in pair["ablate"]:
                saw_parent = True
                self.assertIn("parent", pair["disabled"])
                self.assertIn("child", pair["disabled"])
                self.assertIn("grandchild", pair["disabled"])
            if "child" in pair["ablate"] and "parent" not in pair["ablate"]:
                self.assertIn("grandchild", pair["disabled"])
                self.assertNotIn("parent", pair["disabled"])
        self.assertTrue(saw_parent)


class AnalyzeTests(unittest.TestCase):
    def test_synthetic_recovery_25_modules(self):
        modules = [f"mod_{i:02d}" for i in range(25)]
        true_beta = {m: 0.0 for m in modules}
        true_beta["mod_02"] = -0.60
        true_beta["mod_07"] = -0.40
        true_beta["mod_13"] = -0.35
        true_beta["mod_19"] = +0.45

        design = ablation.build_design(modules, 120, seed=101, prob=0.15)
        rng = random.Random(202)
        trials = []
        for p in design["pairs"]:
            noise = rng.gauss(0.0, 0.05)
            delta = sum(true_beta[m] for m in p["disabled"]) + noise
            trials.append({
                "pair_id": p["pair_id"],
                "disabled": p["disabled"],
                "delta": delta,
                "valid": True,
            })

        report = ablation.analyze_trials(
            trials, modules=modules, ridge=0.1, bootstrap=200, seed=42,
        )
        self.assertEqual(report["valid_pairs"], 120)
        self.assertEqual(report["excluded"], 0)

        top5 = set(report["ranking"][:5])
        nonzero = {"mod_02", "mod_07", "mod_13", "mod_19"}
        self.assertTrue(nonzero.issubset(top5), f"top5={top5}")

        eff = report["modules"]
        self.assertLess(eff["mod_02"]["beta"], 0.0)
        self.assertLess(eff["mod_07"]["beta"], 0.0)
        self.assertLess(eff["mod_13"]["beta"], 0.0)
        self.assertGreater(eff["mod_19"]["beta"], 0.0)
        self.assertEqual(eff["mod_02"]["flag"], "helpful")
        self.assertEqual(eff["mod_07"]["flag"], "helpful")
        self.assertEqual(eff["mod_13"]["flag"], "helpful")
        self.assertEqual(eff["mod_19"]["flag"], "harmful")

    def test_collinear_rank_deficient_succeeds(self):
        modules = [f"m{i}" for i in range(15)]
        # Only 5 trials for 15 modules, including duplicate masks -> rank-deficient X^T X.
        trials = [
            {"pair_id": 0, "disabled": ["m0", "m1"], "delta": -0.5, "valid": True},
            {"pair_id": 1, "disabled": ["m0", "m1"], "delta": -0.4, "valid": True},
            {"pair_id": 2, "disabled": ["m2", "m3"], "delta": 0.2, "valid": True},
            {"pair_id": 3, "disabled": ["m4"], "delta": 0.0, "valid": True},
            {"pair_id": 4, "disabled": [], "delta": 0.0, "valid": True},
        ]
        report = ablation.analyze_trials(
            trials, modules=modules, ridge=0.1, bootstrap=50, seed=9,
        )
        for mod, row in report["modules"].items():
            for field in ("beta", "se", "ci_low", "ci_high"):
                self.assertTrue(math.isfinite(row[field]), f"{mod}.{field} not finite")

    def test_excludes_invalid_pairs_and_preserves_skipped(self):
        modules = ["a", "b", "c"]
        trials = [
            {"pair_id": 0, "disabled": ["a"], "delta": -0.5, "valid": True},
            {"pair_id": 1, "disabled": ["b"], "delta": 0.4, "valid": True},
            {"pair_id": 2, "disabled": ["a"], "delta": 999.0, "valid": False},
            {"pair_id": 3, "disabled": ["b"], "delta": None, "valid": True},
            {"pair_id": 4, "disabled": ["c"], "delta": float("nan"), "valid": True},
        ]
        skipped = {"z_unused": {"trigger_rate": 0.0, "games": 5, "diverged": 0}}
        report = ablation.analyze_trials(
            trials, modules=modules, skipped_zero_trigger=skipped,
            ridge=0.1, bootstrap=40, seed=5,
        )
        self.assertEqual(report["total_pairs"], 5)
        self.assertEqual(report["valid_pairs"], 2)
        self.assertEqual(report["excluded"], 3)
        self.assertEqual(report["skipped_zero_trigger"], skipped)

    def test_run_design_callback_and_allow_training_gate(self):
        design = ablation.build_design(["a", "b", "c"], 6, seed=3, prob=0.5)
        with TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "run_out"

            def fake_runner(pair):
                if pair["pair_id"] == 2:
                    return {"outcome": "invalid"}, {"outcome": "win"}
                b_out = "win"
                m_out = "loss" if "a" in pair["disabled"] else "win"
                return {"outcome": b_out}, {"outcome": m_out}

            report = ablation.run_design(
                design, out_dir, runner=fake_runner, ridge=0.1, bootstrap=40, seed=3,
            )
            self.assertEqual(report["excluded"], 1)
            self.assertEqual(report["valid_pairs"], 5)
            self.assertTrue((out_dir / "trials.jsonl").is_file())
            self.assertTrue((out_dir / "report.json").is_file())

            design_file = Path(tmp) / "design.json"
            design_file.write_text(json.dumps(design), encoding="utf-8")
            with self.assertRaises(ValueError):
                ablation.main(["run", "--design", str(design_file), "--out", str(out_dir)])

    def test_run_cli_defaults_frames_60000_and_timeout_1200(self):
        design = ablation.build_design(["a", "b"], 2, seed=3, prob=0.5)
        captured = {}
        with _temp_run_dir() as tmp:
            root = Path(tmp)
            design_file = root / "design.json"
            design_file.write_text(json.dumps(design), encoding="utf-8")
            out_dir = root / "run_out"

            def fake_run_design(d, out, **kwargs):
                captured["league_args"] = kwargs["league_args"]
                return {"ok": True}

            buf = io.StringIO()
            with patch.object(ablation, "run_design", side_effect=fake_run_design), \
                    contextlib.redirect_stdout(buf):
                rc = ablation.main([
                    "run", "--design", str(design_file), "--out", str(out_dir), "--allow-training",
                ])
        self.assertEqual(rc, 0)
        self.assertEqual(captured["league_args"].frames, 60000)
        self.assertEqual(captured["league_args"].timeout, 1200)

    def test_analyze_cli_jsonl_and_summaries_dir(self):
        design = ablation.build_design(["alpha", "beta"], 4, seed=5, prob=0.5)
        with _temp_run_dir() as tmp:
            root = Path(tmp)
            design_path = root / "design.json"
            design_path.write_text(json.dumps(design), encoding="utf-8")
            res_dir = root / "pairs"
            for p in design["pairs"]:
                pid = p["pair_id"]
                b_dir = res_dir / f"pair-{pid:04d}" / "base"
                m_dir = res_dir / f"pair-{pid:04d}" / "masked"
                b_dir.mkdir(parents=True)
                m_dir.mkdir(parents=True)
                b_out = "win"
                m_out = "loss" if "alpha" in p["disabled"] else "win"
                (b_dir / "summary.json").write_text(json.dumps({"rows": [{"outcome": b_out}]}), encoding="utf-8")
                (m_dir / "summary.json").write_text(json.dumps({"rows": [{"outcome": m_out}]}), encoding="utf-8")

            report_path = root / "report.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = ablation.main([
                    "analyze", "--design", str(design_path),
                    "--results-dir", str(res_dir), "--bootstrap", "30",
                    "--out", str(report_path),
                ])
            self.assertEqual(rc, 0)
            rep = json.loads(report_path.read_text(encoding="utf-8"))
            self.assertEqual(rep["valid_pairs"], 4)
            self.assertLess(rep["modules"]["alpha"]["beta"], 0.0)

            jsonl_path = root / "trials.jsonl"
            with jsonl_path.open("w", encoding="utf-8") as f:
                for p in design["pairs"]:
                    f.write(json.dumps({
                        "pair_id": p["pair_id"],
                        "disabled": p["disabled"],
                        "delta": -1.0 if "alpha" in p["disabled"] else 0.0,
                        "valid": True,
                    }) + "\n")
            buf2 = io.StringIO()
            with contextlib.redirect_stdout(buf2):
                rc2 = ablation.main(["analyze", "--results", str(jsonl_path), "--bootstrap", "20"])
            self.assertEqual(rc2, 0)
            self.assertLess(json.loads(buf2.getvalue())["modules"]["alpha"]["beta"], 0.0)

    def test_opponent_forfeit_pairs_excluded_and_counted(self):
        design = ablation.build_design(["a", "b", "c"], 6, seed=3, prob=0.5)
        with TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "run_opp"

            def fake_runner(pair):
                if pair["pair_id"] == 1:
                    return {"outcome": "invalid", "opponent_forfeit": True}, {"outcome": "win"}
                if pair["pair_id"] == 4:
                    return {"outcome": "win"}, {"outcome": "invalid", "opponent_forfeit": False}
                b_out = "win"
                m_out = "loss" if "a" in pair["disabled"] else "win"
                return {"outcome": b_out}, {"outcome": m_out}

            report = ablation.run_design(
                design, out_dir, runner=fake_runner, ridge=0.1, bootstrap=30, seed=3,
            )
            self.assertEqual(report["total_pairs"], 6)
            self.assertEqual(report["valid_pairs"], 4)
            self.assertEqual(report["excluded"], 2)
            self.assertEqual(report["opponent_forfeits"], 1)

            trial_rows = [json.loads(line) for line in (out_dir / "trials.jsonl").read_text(encoding="utf-8").splitlines()]
            opp_trial = next(r for r in trial_rows if r["pair_id"] == 1)
            self.assertTrue(opp_trial["opponent_forfeit"])
            self.assertFalse(opp_trial["valid"])
            self.assertIsNone(opp_trial["delta"])
            ares_trial = next(r for r in trial_rows if r["pair_id"] == 4)
            self.assertFalse(ares_trial["opponent_forfeit"])
            self.assertFalse(ares_trial["valid"])
            self.assertIsNone(ares_trial["delta"])

            # Also verify trials_from_summaries marks opponent forfeits explicitly.
            sum_dir = Path(tmp) / "summaries"
            for p in design["pairs"]:
                pid = p["pair_id"]
                b_dir = sum_dir / f"pair-{pid:04d}" / "base"
                m_dir = sum_dir / f"pair-{pid:04d}" / "masked"
                b_dir.mkdir(parents=True)
                m_dir.mkdir(parents=True)
                if pid == 2:
                    b_rows = [{"outcome": "invalid", "opponent_forfeit": True}]
                    m_rows = [{"outcome": "win"}]
                elif pid == 3:
                    b_rows = [{"outcome": "win"}]
                    m_rows = [{"outcome": "error"}]
                else:
                    b_rows = [{"outcome": "win"}]
                    m_rows = [{"outcome": "loss" if "a" in p["disabled"] else "win"}]
                (b_dir / "summary.json").write_text(json.dumps({"rows": b_rows}), encoding="utf-8")
                (m_dir / "summary.json").write_text(json.dumps({"rows": m_rows}), encoding="utf-8")
            trials = ablation.trials_from_summaries(design, sum_dir)
            self.assertTrue(trials[2]["opponent_forfeit"])
            self.assertFalse(trials[2]["valid"])
            self.assertIsNone(trials[2]["delta"])
            self.assertFalse(trials[3]["opponent_forfeit"])
            rep2 = ablation.analyze_trials(trials, modules=design["active_modules"], bootstrap=20)
            self.assertEqual(rep2["excluded"], 2)
            self.assertEqual(rep2["opponent_forfeits"], 1)

    def test_trials_from_summaries_supports_single_row_dict(self):
        design = ablation.build_design(["a", "b"], 2, seed=5, prob=0.5)
        with TemporaryDirectory() as tmp:
            sum_dir = Path(tmp) / "summaries"
            for p in design["pairs"]:
                pid = p["pair_id"]
                b_dir = sum_dir / f"pair-{pid:04d}" / "base"
                m_dir = sum_dir / f"pair-{pid:04d}" / "masked"
                b_dir.mkdir(parents=True)
                m_dir.mkdir(parents=True)
                b_doc = {"index": 0, "outcome": "win", "opponent_forfeit": False}
                m_doc = {"index": 0, "outcome": "loss" if "a" in p["disabled"] else "win", "opponent_forfeit": False}
                (b_dir / "summary.json").write_text(json.dumps(b_doc), encoding="utf-8")
                (m_dir / "summary.json").write_text(json.dumps(m_doc), encoding="utf-8")
            trials = ablation.trials_from_summaries(design, sum_dir)
        self.assertEqual(len(trials), 2)
        self.assertTrue(all(t["valid"] for t in trials))

    def test_jobs_flag_env_default_and_concurrent_order_preservation(self):
        design = ablation.build_design(["a", "b"], 8, seed=11, prob=0.5)
        captured = {}
        with _temp_run_dir() as tmp:
            root = Path(tmp)
            design_file = root / "design.json"
            design_file.write_text(json.dumps(design), encoding="utf-8")
            out_cli = root / "run_cli"
            out_env = root / "run_env"

            def fake_run_design(d, out, **kwargs):
                captured["jobs_kw"] = kwargs.get("jobs")
                captured["league_args"] = kwargs["league_args"]
                return {"ok": True}

            with patch.object(ablation, "run_design", side_effect=fake_run_design), \
                    contextlib.redirect_stdout(io.StringIO()):
                rc = ablation.main([
                    "run", "--design", str(design_file), "--out", str(out_cli),
                    "--jobs", "4", "--allow-training",
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(captured["jobs_kw"], 4)
            self.assertEqual(captured["league_args"].jobs, 4)

            with patch.dict(os.environ, {"ARES_JOBS": "3"}, clear=False), \
                    patch.object(ablation, "run_design", side_effect=fake_run_design), \
                    contextlib.redirect_stdout(io.StringIO()):
                rc2 = ablation.main([
                    "run", "--design", str(design_file), "--out", str(out_env),
                    "--allow-training",
                ])
            self.assertEqual(rc2, 0)
            self.assertEqual(captured["jobs_kw"], 3)
            self.assertEqual(captured["league_args"].jobs, 3)

            with self.assertRaises(ValueError):
                ablation.main([
                    "run", "--design", str(design_file), "--out", str(root / "bad_jobs"),
                    "--jobs", "65", "--allow-training",
                ])

        # Concurrent execution with out-of-order completion preserves pair_id order.
        lock = threading.Lock()
        active = 0
        max_active = 0
        completion_order = []

        def concurrent_runner(pair):
            nonlocal active, max_active
            with lock:
                active += 1
                max_active = max(max_active, active)
            time.sleep(0.01 * (8 - pair["pair_id"]))
            with lock:
                active -= 1
                completion_order.append(pair["pair_id"])
            return {"outcome": "win"}, {"outcome": "loss" if "a" in pair["disabled"] else "win"}

        with TemporaryDirectory() as tmp:
            out_conc = Path(tmp) / "conc"
            ablation.run_design(
                design, out_conc, runner=concurrent_runner, ridge=0.1, bootstrap=20, seed=3, jobs=4,
            )
            rows = [json.loads(l) for l in (out_conc / "trials.jsonl").read_text(encoding="utf-8").splitlines()]
        self.assertGreaterEqual(max_active, 2)
        self.assertNotEqual(completion_order, list(range(8)))
        self.assertEqual([r["pair_id"] for r in rows], list(range(8)))

    def test_build_league_env_includes_design_maps_and_copy2_with_league_exe(self):
        modules = ["a", "b"]
        scenarios = [
            {"map": "PCOFDUNE.MAP", "side": 6, "enemy_side": 0, "opponent": "native-brutal", "seed": 1, "swap": False, "shroud": False},
            {"map": "TOUROFEGYPT.MAP", "side": 6, "enemy_side": 0, "opponent": "native-brutal", "seed": 2, "swap": True, "shroud": False},
            {"map": "XMP32S8.MAP", "side": 6, "enemy_side": 0, "opponent": "native-brutal", "seed": 3, "swap": False, "shroud": True},
        ]
        design = ablation.build_design(modules, 3, seed=7, prob=0.5, scenarios=scenarios)
        rules_dir = str(Path(ablation.__file__).resolve().parents[1] / "rules")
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
            out_dir = root / "run_out"
            out_dir.mkdir()

            args = SimpleNamespace(
                bot=bot, judge=judge, host=host, game=game, rules=rules,
                art=art, terrain=None, maps=["PCOFDUNE.MAP"],
            )
            with patch.object(league, "EXE", ""), \
                    patch.object(atlas, "load_map", return_value=b"mapbytes"), \
                    patch.object(atlas, "build", side_effect=lambda raw, r, wp: {"source": "S", "rules": "R", "wp": list(wp)}), \
                    patch.object(ablation.shutil, "copy2", wraps=shutil.copy2) as spy_copy2:
                env = ablation._build_league_env(out_dir, args, design=design)

            self.assertEqual(env["bot"], out_dir / "ares-bot")
            spy_copy2.assert_called_once_with(bot.resolve(), out_dir / "ares-bot")
            self.assertEqual(env["bot"].stat().st_mode, bot.stat().st_mode)
            self.assertEqual(set(env["maps"]), {"PCOFDUNE.MAP", "TOUROFEGYPT.MAP", "XMP32S8.MAP"})
            for name in ("PCOFDUNE.MAP", "TOUROFEGYPT.MAP", "XMP32S8.MAP"):
                self.assertTrue((out_dir / f"{name}.json").is_file())
            ns = ablation._league_ns(out_dir / "pair-0001" / "base", env, scenarios[1], [], 1000, 60)
            self.assertEqual(ns.atlas_path, out_dir / "TOUROFEGYPT.MAP.json")


if __name__ == "__main__":
    unittest.main()
