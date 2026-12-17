"""Synthetic unit tests for calibrate.py. No real game data or binaries used."""
import contextlib
import io
import json
from pathlib import Path
import random
import sys
from tempfile import TemporaryDirectory
import unittest

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import calibrate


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
        self.assertLess(ov["isotonic"]["brier"], ov["raw"]["brier"])
        self.assertLess(ov["isotonic"]["ece"], ov["raw"]["ece"])
        self.assertLess(ov["platt"]["brier"], ov["raw"]["brier"])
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
                "true_spend900": None if i % 10 == 9 else (1.2 * pred_inc - 50.0 + rng.gauss(0.0, 15.0)),
            })
        rep = calibrate.calibrate_belief(rows)
        ha = rep["overall"]["hidden_army"]
        self.assertAlmostEqual(ha["slope"], 1.5, delta=0.05)
        self.assertAlmostEqual(ha["intercept"], 300.0, delta=60.0)
        self.assertLess(ha["cal_rmse"], ha["raw_rmse"])
        self.assertGreater(ha["cal_r2"], 0.99)
        inc = rep["overall"]["income900"]
        self.assertEqual(inc["n"], 108)  # 12 rows had None true_spend900
        self.assertAlmostEqual(inc["slope"], 1.2, delta=0.05)

    def test_cli_belief_and_lanchester(self):
        with TemporaryDirectory() as tmp:
            p = Path(tmp)
            bel_path = p / "belief.jsonl"
            bel_path.write_text(
                "\n".join(json.dumps({
                    "side": 6, "opponent": "script",
                    "pred_hidden_army": 100 * i, "true_hidden_army": 200 * i,
                    "pred_cash": 50 * i, "true_cash": 50 * i,
                    "pred_income900": 1000, "true_spend900": 1100,
                }) for i in range(1, 10)) + "\n",
                encoding="utf-8",
            )
            out_b = p / "bel_rep.json"
            with contextlib.redirect_stdout(io.StringIO()):
                calibrate.main(["belief", str(bel_path), "--out", str(out_b)])
            rep_b = json.loads(out_b.read_text(encoding="utf-8"))
            self.assertAlmostEqual(rep_b["overall"]["hidden_army"]["slope"], 2.0, places=6)


if __name__ == "__main__":
    unittest.main()
