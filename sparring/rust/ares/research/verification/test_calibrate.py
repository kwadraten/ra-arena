"""Synthetic unit tests for calibrate.py. No real game data or binaries used."""
import contextlib
import io
import json
import math
from pathlib import Path
import random
import runpy
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import calibrate


def _lanchester_rows(n_games, rows_per_game, rng):
    """Overconfident synthetic trades: raw 0.90 really wins 60%, raw 0.20 really wins 15%."""
    rows = []
    for g in range(n_games):
        for j in range(rows_per_game):
            bps = 9000 if j % 2 == 0 else 2000
            p_true = 0.60 if bps == 9000 else 0.15
            rows.append({
                "game_id": f"g{g}",
                "side": 6 if j % 4 else 0,
                "opponent": "native-brutal",
                "win_prob_bps": bps,
                "actual_won_trade": 1 if rng.random() < p_true else 0,
            })
    return rows


def _belief_rows(n_games, rows_per_game, rng):
    """Linear belief targets spanning the full predictor range inside every game; game g2 never
    carries a spend target (true_spend900 is None)."""
    rows = []
    for g in range(n_games):
        for j in range(rows_per_game):
            x = 500.0 + 150.0 * j
            rows.append({
                "game_id": f"g{g}",
                "side": 6,
                "opponent": "script",
                "pred_hidden_army": x,
                "true_hidden_army": 1.5 * x + 300.0 + rng.gauss(0.0, 20.0),
                "pred_cash": x,
                "true_cash": 0.8 * x + 100.0 + rng.gauss(0.0, 10.0),
                "pred_income900": x,
                "true_income900": None if g == 2 else (1.2 * x - 50.0 + rng.gauss(0.0, 15.0)),
                # Spending is deliberately unrelated: it must never be the calibration target.
                "true_spend900": 0.4 * x,
            })
    return rows


def _brier(probs, labels):
    return sum((p - y) ** 2 for p, y in zip(probs, labels)) / len(probs)


def _ece(probs, labels, bins=10):
    """Independent equal-width expected calibration error."""
    total = 0.0
    for b in range(bins):
        members = [(p, y) for p, y in zip(probs, labels) if min(bins - 1, int(p * bins)) == b]
        if members:
            avg_p = sum(p for p, _ in members) / len(members)
            avg_y = sum(y for _, y in members) / len(members)
            total += (len(members) / len(probs)) * abs(avg_y - avg_p)
    return total


def _rmse(preds, targets):
    return math.sqrt(sum((p - y) ** 2 for p, y in zip(preds, targets)) / len(preds))


class CalibrateTests(unittest.TestCase):
    def test_isotonic_pava_monotonic_and_improves_miscalibrated(self):
        rng = random.Random(101)
        scores = []
        labels = []
        # Overconfident predictions: raw=0.90 only wins 60% of the time; raw=0.20 wins 10%;
        # also include a non-monotonic reversal around 0.55 vs 0.65 to trigger PAVA merging
        for _ in range(250):
            r = rng.random()
            if r < 0.35:
                s, p_true = 0.20, 0.10
            elif r < 0.55:
                s, p_true = 0.55, 0.50
            elif r < 0.70:
                s, p_true = 0.65, 0.40  # intentional inversion to exercise PAVA pooling
            else:
                s, p_true = 0.90, 0.60
            scores.append(s)
            labels.append(1 if rng.random() < p_true else 0)

        raw_brier = calibrate.brier_score(scores, labels)
        raw_ece = calibrate.ece_score(scores, labels)

        iso = calibrate.fit_isotonic(scores, labels)
        iso_probs = [b["prob"] for b in iso["bins"]]
        # Exact non-decreasing monotonicity across bins
        for a, b in zip(iso_probs, iso_probs[1:]):
            self.assertLessEqual(a, b + 1e-12)

        cal_iso = [calibrate.apply_isotonic(iso, s) for s in scores]
        self.assertLess(calibrate.brier_score(cal_iso, labels), raw_brier)
        self.assertLess(calibrate.ece_score(cal_iso, labels), raw_ece)
        self.assertLess(calibrate.ece_score(cal_iso, labels), 0.03)

        platt = calibrate.fit_platt(scores, labels)
        cal_platt = [calibrate.apply_platt(platt, s) for s in scores]
        self.assertLess(calibrate.brier_score(cal_platt, labels), raw_brier)
        self.assertLess(calibrate.ece_score(cal_platt, labels), raw_ece)

    def test_calibrate_lanchester_and_stratification(self):
        rng = random.Random(202)
        rows = []
        for i in range(400):
            bps = 9000 if i % 2 == 0 else 2000
            p_true = 0.60 if bps == 9000 else 0.15
            rows.append({
                "game_id": f"g{i // 20}",
                "side": 6 if i % 4 else 0,
                "opponent": "native-brutal",
                "win_prob_bps": bps,
                "actual_won_trade": 1 if rng.random() < p_true else 0,
            })
        rep = calibrate.calibrate_lanchester(rows)
        ov = rep["overall"]
        for side_name in ("train", "val"):
            self.assertLess(ov["isotonic"][side_name]["brier"], ov["raw"][side_name]["brier"])
            self.assertLess(ov["isotonic"][side_name]["ece"], ov["raw"][side_name]["ece"])
            self.assertLess(ov["platt"][side_name]["brier"], ov["raw"][side_name]["brier"])
        self.assertIn("6|native-brutal", rep["stratified"])
        self.assertIn("0|native-brutal", rep["stratified"])

    def test_calibrate_belief_recovers_linear_scale(self):
        rng = random.Random(303)
        rows = []
        for i in range(120):
            pred_h = 500.0 + 20.0 * i
            pred_c = 200.0 + 10.0 * i
            pred_inc = 1000.0 + 5.0 * i
            rows.append({
                "game_id": f"g{i // 10}",
                "side": 6,
                "opponent": "script",
                "pred_hidden_army": pred_h,
                "true_hidden_army": 1.5 * pred_h + 300.0 + rng.gauss(0.0, 20.0),
                "pred_cash": pred_c,
                "true_cash": 0.8 * pred_c + 100.0 + rng.gauss(0.0, 10.0),
                "pred_income900": pred_inc,
                "true_income900": None if i % 10 == 9 else (1.2 * pred_inc - 50.0 + rng.gauss(0.0, 15.0)),
                "true_spend900": 0.4 * pred_inc,
            })
        rep = calibrate.calibrate_belief(rows)
        ha = rep["overall"]["hidden_army"]
        self.assertAlmostEqual(ha["slope"], 1.5, delta=0.05)
        self.assertAlmostEqual(ha["intercept"], 300.0, delta=60.0)
        for side_name in ("train", "val"):
            self.assertLess(ha["cal"][side_name]["rmse"], ha["raw"][side_name]["rmse"])
            self.assertGreater(ha["cal"][side_name]["r2"], 0.99)
        inc = rep["overall"]["income900"]
        self.assertEqual(inc["n"], 108)  # 12 rows had None true_income900
        self.assertAlmostEqual(inc["slope"], 1.2, delta=0.05)

    def test_split_by_game_table(self):
        # Expected validation games derived by hand from the documented rule:
        # k = min(N - 1, max(1, round(N * val_frac))) games at sorted positions N // (2k) + i * (N // k).
        cases = [
            ("two-games", 2, 0.25, ["g1"]),
            ("three-games", 3, 0.25, ["g1"]),
            ("four-games", 4, 0.25, ["g2"]),
            ("five-games", 5, 0.25, ["g2"]),
            ("six-games", 6, 0.25, ["g1", "g4"]),
            ("seven-games", 7, 0.25, ["g1", "g4"]),
            ("eight-games", 8, 0.25, ["g2", "g6"]),
            ("ten-games", 10, 0.25, ["g2", "g7"]),
            ("half", 4, 0.5, ["g1", "g3"]),
            ("all-but-one", 8, 1.0, [f"g{i}" for i in range(7)]),
        ]
        rows = _lanchester_rows(10, 3, random.Random(404))
        for case_id, n_games, val_frac, expected in cases:
            with self.subTest(case=case_id):
                subset = rows[: n_games * 3]
                train_rows, val_rows, info = calibrate.split_by_game(subset, val_frac=val_frac)
                self.assertTrue(info["held_out"], case_id)
                self.assertIsNone(info["reason"], case_id)
                self.assertEqual(info["val_games"], expected, case_id)
                self.assertEqual(
                    sorted(info["train_games"] + info["val_games"]),
                    [f"g{i}" for i in range(n_games)],
                    case_id,
                )
                self.assertGreaterEqual(len(info["train_games"]), 1, case_id)
                self.assertGreaterEqual(len(info["val_games"]), 1, case_id)
                self.assertEqual(len(train_rows) + len(val_rows), n_games * 3, case_id)
                self.assertEqual({r["game_id"] for r in val_rows}, set(expected), case_id)
                self.assertEqual({r["game_id"] for r in train_rows}, set(info["train_games"]), case_id)

    def test_split_is_deterministic_and_keeps_games_whole(self):
        rng = random.Random(505)
        rows = _lanchester_rows(8, 5, rng)
        train_rows, val_rows, info = calibrate.split_by_game(rows)
        self.assertEqual(info["game_key"], "game_id")
        self.assertEqual(info["val_frac"], 0.25)
        self.assertEqual(info["n_games"], 8)
        # A game never straddles the split and every row lands on exactly one side.
        train_games = {r["game_id"] for r in train_rows}
        val_games = {r["game_id"] for r in val_rows}
        self.assertFalse(train_games & val_games)
        self.assertEqual(train_games | val_games, {f"g{i}" for i in range(8)})
        self.assertEqual(sorted(train_games), info["train_games"])
        self.assertEqual(sorted(val_games), info["val_games"])
        self.assertEqual(len(val_rows), 10)
        # Row order does not matter and repeated calls give the identical split.
        shuffled = list(rows)
        random.Random(7).shuffle(shuffled)
        train2, val2, info2 = calibrate.split_by_game(shuffled)
        self.assertEqual(info2, info)
        self.assertEqual({r["game_id"] for r in val2}, val_games)
        self.assertEqual({r["game_id"] for r in train2}, train_games)
        self.assertEqual(calibrate.split_by_game(rows)[2], info)

    def test_calibrate_lanchester_reports_train_and_held_out_metrics(self):
        rng = random.Random(606)
        rows = _lanchester_rows(5, 40, rng)
        rep = calibrate.calibrate_lanchester(rows)
        # Regression: calibration quality must be reported on held-out games, not in-sample only.
        self.assertTrue(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["val_games"], ["g2"])
        self.assertEqual(rep["split"]["train_games"], ["g0", "g1", "g3", "g4"])
        ov = rep["overall"]
        self.assertTrue(ov["held_out"])
        self.assertEqual((ov["n"], ov["n_train"], ov["n_val"]), (200, 160, 40))
        for kind in ("raw", "platt", "isotonic"):
            self.assertIn("train", ov[kind])
            self.assertIn("val", ov[kind])
            self.assertEqual(ov[kind]["val"]["n"], 40)
            self.assertEqual(ov[kind]["train"]["n"], 160)
        self.assertIn("model", ov["platt"])
        self.assertIn("model", ov["isotonic"])
        # Independent recomputation of the raw held-out metrics over game g2.
        val_rows = [r for r in rows if r["game_id"] == "g2"]
        probs = [r["win_prob_bps"] / 10000.0 for r in val_rows]
        labels = [r["actual_won_trade"] for r in val_rows]
        self.assertAlmostEqual(ov["raw"]["val"]["brier"], _brier(probs, labels), places=12)
        self.assertAlmostEqual(ov["raw"]["val"]["ece"], _ece(probs, labels), places=12)
        # A model fitted on the other four games still improves the held-out game.
        self.assertLess(ov["platt"]["val"]["brier"], ov["raw"]["val"]["brier"])
        self.assertLess(ov["isotonic"]["val"]["brier"], ov["raw"]["val"]["brier"])
        all_labels = [r["actual_won_trade"] for r in rows]
        self.assertAlmostEqual(ov["positive_rate"], sum(all_labels) / len(all_labels), places=12)
        # Stratified entries stay in-sample and say so.
        self.assertTrue(rep["stratified"])
        for key, entry in rep["stratified"].items():
            self.assertFalse(entry["held_out"], key)
            self.assertIsNone(entry["raw"]["val"], key)
            self.assertIsNone(entry["platt"]["val"], key)
            self.assertIsNone(entry["isotonic"]["val"], key)
            self.assertEqual(entry["n_val"], 0, key)
        # Same input, same report: the split needs no seed.
        self.assertEqual(json.dumps(rep), json.dumps(calibrate.calibrate_lanchester(list(rows))))

    def test_fewer_than_two_games_falls_back_to_in_sample(self):
        rows = _lanchester_rows(1, 30, random.Random(707))
        rep = calibrate.calibrate_lanchester(rows)
        self.assertFalse(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["reason"], "fewer than 2 games")
        self.assertEqual(rep["split"]["val_games"], [])
        self.assertEqual(rep["split"]["train_games"], ["g0"])
        ov = rep["overall"]
        self.assertFalse(ov["held_out"])
        self.assertEqual((ov["n"], ov["n_train"], ov["n_val"]), (30, 30, 0))
        for kind in ("raw", "platt", "isotonic"):
            self.assertIsNone(ov[kind]["val"])
            self.assertEqual(ov[kind]["train"]["n"], 30)
        probs = [r["win_prob_bps"] / 10000.0 for r in rows]
        labels = [r["actual_won_trade"] for r in rows]
        self.assertAlmostEqual(ov["raw"]["train"]["brier"], _brier(probs, labels), places=12)
        self.assertAlmostEqual(ov["raw"]["train"]["ece"], _ece(probs, labels), places=12)
        for entry in rep["stratified"].values():
            self.assertFalse(entry["held_out"])

    def test_missing_game_key_falls_back_to_in_sample(self):
        rows = _lanchester_rows(6, 10, random.Random(808))
        for r in rows:
            del r["game_id"]
        rep = calibrate.calibrate_lanchester(rows)
        self.assertFalse(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["reason"], "game_id missing on some rows")
        self.assertEqual(rep["split"]["n_games"], 0)
        self.assertEqual(rep["overall"]["n_train"], 60)
        self.assertIsNone(rep["overall"]["isotonic"]["val"])
        # One row without the key is enough: unknown games could straddle the split.
        rows = _lanchester_rows(6, 10, random.Random(808))
        del rows[3]["game_id"]
        rep = calibrate.calibrate_lanchester(rows)
        self.assertFalse(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["reason"], "game_id missing on some rows")
        self.assertEqual(rep["split"]["n_games"], 6)
        self.assertEqual(rep["overall"]["n_val"], 0)
        # A null game_id counts as missing.
        rows = _lanchester_rows(6, 10, random.Random(808))
        rows[3]["game_id"] = None
        self.assertFalse(calibrate.calibrate_lanchester(rows)["split"]["held_out"])

    def test_empty_rows_report_no_split(self):
        train_rows, val_rows, info = calibrate.split_by_game([])
        self.assertEqual((train_rows, val_rows), ([], []))
        self.assertFalse(info["held_out"])
        self.assertEqual(info["reason"], "no rows")
        rep = calibrate.calibrate_lanchester([])
        self.assertIsNone(rep["overall"])
        self.assertEqual(rep["stratified"], {})
        self.assertFalse(rep["split"]["held_out"])
        rep_b = calibrate.calibrate_belief([])
        self.assertEqual(rep_b["overall"], {"hidden_army": None, "cash": None, "income900": None})

    def test_val_frac_bounds_and_failures(self):
        rows = _lanchester_rows(8, 10, random.Random(909))
        # val_frac = 0 disables the held-out split.
        rep = calibrate.calibrate_lanchester(rows, val_frac=0.0)
        self.assertFalse(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["reason"], "in-sample split requested")
        self.assertEqual((rep["overall"]["n_train"], rep["overall"]["n_val"]), (80, 0))
        # val_frac = 1 still keeps one training game.
        rep = calibrate.calibrate_lanchester(rows, val_frac=1.0)
        self.assertTrue(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["train_games"], ["g7"])
        self.assertEqual((rep["overall"]["n_train"], rep["overall"]["n_val"]), (10, 70))
        # Out-of-range fractions are rejected by the API...
        for bad in (1.5, -0.1, float("nan")):
            with self.subTest(val_frac=bad):
                with self.assertRaises(ValueError):
                    calibrate.calibrate_lanchester(rows, val_frac=bad)
                with self.assertRaises(ValueError):
                    calibrate.calibrate_belief(rows, val_frac=bad)
        # ...surface as a CLI failure instead of a traceback...
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "lanchester.jsonl"
            path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            with mock.patch.object(sys, "argv", ["calibrate.py", "lanchester", str(path), "--val-frac", "1.5"]):
                err = io.StringIO()
                with contextlib.redirect_stderr(err):
                    with self.assertRaises(SystemExit) as ctx:
                        runpy.run_path(calibrate.__file__, run_name="__main__")
            self.assertTrue(str(ctx.exception).startswith("calibrate failed: val_frac"), str(ctx.exception))
        # ...and recovery: the same rows evaluate again once a valid fraction is given.
        self.assertTrue(calibrate.calibrate_lanchester(rows, val_frac=0.25)["split"]["held_out"])

    def test_calibrate_belief_reports_held_out_metrics(self):
        rows = _belief_rows(4, 15, random.Random(1010))
        rep = calibrate.calibrate_belief(rows)
        self.assertTrue(rep["split"]["held_out"])
        self.assertEqual(rep["split"]["val_games"], ["g2"])
        ha = rep["overall"]["hidden_army"]
        self.assertTrue(ha["held_out"])
        self.assertEqual((ha["n"], ha["n_train"], ha["n_val"]), (60, 45, 15))
        self.assertAlmostEqual(ha["slope"], 1.5, delta=0.05)
        self.assertAlmostEqual(ha["intercept"], 300.0, delta=60.0)
        # Independent recomputation of the held-out metrics with the fitted line.
        val_rows = [r for r in rows if r["game_id"] == "g2"]
        xs = [r["pred_hidden_army"] for r in val_rows]
        ys = [r["true_hidden_army"] for r in val_rows]
        fitted = [ha["slope"] * x + ha["intercept"] for x in xs]
        self.assertAlmostEqual(ha["raw"]["val"]["rmse"], _rmse(xs, ys), places=9)
        self.assertAlmostEqual(ha["cal"]["val"]["rmse"], _rmse(fitted, ys), places=9)
        self.assertEqual(ha["cal"]["val"]["n"], 15)
        self.assertLess(ha["cal"]["val"]["rmse"], ha["raw"]["val"]["rmse"])
        self.assertGreater(ha["cal"]["val"]["r2"], 0.99)
        self.assertTrue(rep["overall"]["cash"]["held_out"])
        # The held-out game has no spend targets, so that quantity is in-sample only.
        inc = rep["overall"]["income900"]
        self.assertFalse(inc["held_out"])
        self.assertEqual((inc["n"], inc["n_train"], inc["n_val"]), (45, 45, 0))
        self.assertIsNone(inc["raw"]["val"])
        self.assertIsNone(inc["cal"]["val"])
        self.assertAlmostEqual(inc["slope"], 1.2, delta=0.05)
        # Stratified entries stay in-sample and say so.
        for key, entry in rep["stratified"].items():
            for quantity in ("hidden_army", "cash", "income900"):
                self.assertFalse(entry[quantity]["held_out"], key)
                self.assertIsNone(entry[quantity]["cal"]["val"], key)
        # One game only: no held-out set.
        single = calibrate.calibrate_belief(_belief_rows(1, 12, random.Random(1111)))
        self.assertFalse(single["split"]["held_out"])
        self.assertFalse(single["overall"]["hidden_army"]["held_out"])
        self.assertIsNone(single["overall"]["cash"]["raw"]["val"])

    def test_cli_belief_and_lanchester(self):
        with TemporaryDirectory() as tmp:
            p = Path(tmp)
            # No game_id column: the CLI must report in-sample metrics with held_out false.
            bel_path = p / "belief.jsonl"
            bel_path.write_text(
                "\n".join(json.dumps({
                    "side": 6, "opponent": "script",
                    "pred_hidden_army": 100 * i, "true_hidden_army": 200 * i,
                    "pred_cash": 50 * i, "true_cash": 50 * i,
                    "pred_income900": 1000, "true_income900": 1100,
                }) for i in range(1, 10)) + "\n",
                encoding="utf-8",
            )
            out_b = p / "bel_rep.json"
            with contextlib.redirect_stdout(io.StringIO()):
                calibrate.main(["belief", str(bel_path), "--out", str(out_b)])
            rep_b = json.loads(out_b.read_text(encoding="utf-8"))
            self.assertAlmostEqual(rep_b["overall"]["hidden_army"]["slope"], 2.0, places=6)
            self.assertFalse(rep_b["split"]["held_out"])
            self.assertEqual(rep_b["split"]["reason"], "game_id missing on some rows")
            self.assertIsNone(rep_b["overall"]["hidden_army"]["cal"]["val"])
            self.assertAlmostEqual(rep_b["overall"]["hidden_army"]["cal"]["train"]["rmse"], 0.0, places=6)

    def test_cli_val_frac_option(self):
        rng = random.Random(1212)
        lan_rows = _lanchester_rows(4, 20, rng)
        bel_rows = _belief_rows(4, 12, rng)
        with TemporaryDirectory() as tmp:
            p = Path(tmp)
            lan_path = p / "lanchester.jsonl"
            lan_path.write_text("\n".join(json.dumps(r) for r in lan_rows) + "\n", encoding="utf-8")
            bel_path = p / "belief.jsonl"
            bel_path.write_text("\n".join(json.dumps(r) for r in bel_rows) + "\n", encoding="utf-8")
            out_half = p / "half.json"
            out_default = p / "default.json"
            out_off = p / "off.json"
            out_bel = p / "bel.json"
            with contextlib.redirect_stdout(io.StringIO()):
                calibrate.main(["lanchester", str(lan_path), "--val-frac", "0.5", "--out", str(out_half)])
                calibrate.main(["lanchester", str(lan_path), "--out", str(out_default)])
                calibrate.main(["lanchester", str(lan_path), "--val-frac", "0", "--out", str(out_off)])
                calibrate.main(["belief", str(bel_path), "--val-frac", "0.25", "--out", str(out_bel)])
            half = json.loads(out_half.read_text(encoding="utf-8"))
            self.assertEqual(half["split"]["val_games"], ["g1", "g3"])
            self.assertEqual((half["overall"]["n_train"], half["overall"]["n_val"]), (40, 40))
            default = json.loads(out_default.read_text(encoding="utf-8"))
            self.assertEqual(default["split"]["val_frac"], 0.25)
            self.assertEqual(default["split"]["val_games"], ["g2"])
            self.assertEqual(
                json.dumps(default),
                json.dumps(calibrate.calibrate_lanchester(lan_rows)),
            )
            off = json.loads(out_off.read_text(encoding="utf-8"))
            self.assertFalse(off["split"]["held_out"])
            bel = json.loads(out_bel.read_text(encoding="utf-8"))
            self.assertEqual(bel["split"]["val_games"], ["g2"])
            self.assertTrue(bel["overall"]["hidden_army"]["held_out"])


class IncomeTargetTests(unittest.TestCase):
    """predicted income must be scored against the income the opponent really received."""

    def test_banking_opponent_scores_a_perfect_income_prediction(self):
        # The opponent banks every credit: spending is zero, so scoring against spending
        # would call a perfect income prediction wrong.
        rows = [{"game_id": f"g{i // 4}", "side": 6, "opponent": "native-brutal",
                 "pred_income900": 1000.0 + 250.0 * i,
                 "true_income900": 1000.0 + 250.0 * i,
                 "true_spend900": 0.0}
                for i in range(8)]
        rep = calibrate.calibrate_belief(rows)
        inc = rep["overall"]["income900"]
        self.assertEqual(inc["target"], "true_income900")
        self.assertAlmostEqual(inc["slope"], 1.0, places=9)
        self.assertAlmostEqual(inc["intercept"], 0.0, places=9)
        self.assertAlmostEqual(inc["raw"]["train"]["rmse"], 0.0, places=9)
        self.assertAlmostEqual(inc["raw"]["val"]["rmse"], 0.0, places=9)
        self.assertAlmostEqual(inc["cal"]["train"]["rmse"], 0.0, places=9)

    def test_rows_without_actual_income_are_not_scored_against_spending(self):
        # Legacy rows carry only the spend delta: the quantity must be dropped, not silently
        # calibrated against the wrong target.
        rows = [{"game_id": f"g{i // 4}", "side": 6, "opponent": "native-brutal",
                 "pred_income900": 2000.0, "true_spend900": 0.0} for i in range(8)]
        rep = calibrate.calibrate_belief(rows)
        self.assertIsNone(rep["overall"]["income900"])
        self.assertIsNone(rep["stratified"]["6|native-brutal"]["income900"])


if __name__ == "__main__":
    unittest.main()
