"""Synthetic unit tests for value.py. No real game data or binaries used."""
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

import value


def _synthetic_rows(n_games=30, steps_per_game=8, seed=123):
    rng = random.Random(seed)
    rows = []
    for g in range(n_games):
        y = 1.0 if g % 2 == 0 else 0.0
        side = 6 if g % 3 else 0
        opponent = "native-brutal" if g % 4 else "script"
        base_diff = 1500.0 if y == 1.0 else -1500.0
        for t in range(steps_per_game):
            frame = (t + 1) * 450
            diff = base_diff + rng.gauss(0.0, 350.0) + 50.0 * t * (1.0 if y == 1.0 else -1.0)
            cash = 1200 + (400 if y == 1.0 else -400) + rng.randint(-150, 150)
            rows.append({
                "game_id": f"g{g:03d}",
                "side": side,
                "opponent": opponent,
                "frame": frame,
                "y_win": y,
                "features": {
                    "frame": frame,
                    "cash": cash,
                    "own_unit_value": 3000 + diff,
                    "vis_enemy_value": 2000 - 0.5 * diff,
                    "snap_total_value_diff": 99999.0 if y == 1.0 else -99999.0,
                    "constant_feat": 7.0,
                },
            })
    # Add a timeout row that must be ignored during training
    rows.append({
        "game_id": "g_timeout",
        "side": 6,
        "opponent": "script",
        "frame": 27000,
        "y_win": None,
        "features": {"frame": 27000, "cash": 0, "own_unit_value": 0, "vis_enemy_value": 0, "constant_feat": 7.0},
    })
    return rows


class ValueTests(unittest.TestCase):
    def test_train_separable_no_leakage_and_roundtrip(self):
        rows = _synthetic_rows(n_games=30, steps_per_game=8, seed=7)
        model = value.train_value_model(rows, l2=1.0, lr=0.1, steps=400, val_frac=0.2, seed=42, observable_only=True)
        self.assertNotIn("snap_total_value_diff", model["feature_keys"])
        self.assertEqual(model["metrics"]["n_train_games"] + model["metrics"]["n_val_games"], 30)
        self.assertGreater(model["metrics"]["roc_auc"], 0.90)
        self.assertLess(model["metrics"]["brier"], 0.15)
        self.assertGreaterEqual(model["metrics"]["ece"], 0.0)
        self.assertIn("6|native-brutal", model["stratified"])

        # Serialization round-trip
        encoded = json.dumps(model)
        decoded = json.loads(encoded)
        sample_feats = rows[0]["features"]
        self.assertAlmostEqual(
            value.predict_value(model, sample_feats),
            value.predict_value(decoded, sample_feats),
            places=12,
        )

        # Score game at horizon selects latest frame <= horizon
        game0 = [r for r in rows if r["game_id"] == "g000"]
        p_1350 = value.score_game_at_horizon(decoded, game0, 1350)
        self.assertAlmostEqual(p_1350, value.predict_value(decoded, game0[2]["features"]), places=12)

    def test_no_game_id_leakage_split(self):
        # Verify with 10 games that train and val never share any game_id
        rows = _synthetic_rows(n_games=10, steps_per_game=5, seed=9)
        # Test that include-snap works when observable_only=False
        m_full = value.train_value_model(rows, observable_only=False, val_frac=0.3, seed=11)
        self.assertIn("snap_total_value_diff", m_full["feature_keys"])
        self.assertEqual(m_full["metrics"]["n_train_games"], 7)
        self.assertEqual(m_full["metrics"]["n_val_games"], 3)
        self.assertEqual(m_full["metrics"]["n_train"], 35)
        self.assertEqual(m_full["metrics"]["n_val"], 15)

    def test_validate_truncation_exact(self):
        perfect = value.validate_truncation([0.1, 0.2, 0.3, 0.4, 0.5], [10.0, 20.0, 30.0, 40.0, 50.0])
        self.assertAlmostEqual(perfect["spearman"], 1.0, places=12)
        self.assertAlmostEqual(perfect["kendall"], 1.0, places=12)
        self.assertTrue(perfect["passed"])

        reversed_res = value.validate_truncation(
            {"a": 1.0, "b": 2.0, "c": 3.0, "d": 4.0},
            {"a": 4.0, "b": 3.0, "c": 2.0, "d": 1.0},
        )
        self.assertAlmostEqual(reversed_res["spearman"], -1.0, places=12)
        self.assertAlmostEqual(reversed_res["kendall"], -1.0, places=12)
        self.assertFalse(reversed_res["passed"])

    def test_cli_train_eval_and_truncation(self):
        rows = _synthetic_rows(n_games=12, steps_per_game=4, seed=5)
        with TemporaryDirectory() as tmp:
            p = Path(tmp)
            val_path = p / "value.jsonl"
            val_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            model_path = p / "model.json"
            with contextlib.redirect_stdout(io.StringIO()):
                value.main(["train", str(val_path), "--out", str(model_path), "--steps", "200"])
                self.assertTrue(model_path.is_file())
                rep_path = p / "eval.json"
                value.main(["eval", str(model_path), str(val_path), "--out", str(rep_path)])
            rep = json.loads(rep_path.read_text(encoding="utf-8"))
            self.assertGreater(rep["metrics"]["roc_auc"], 0.90)


if __name__ == "__main__":
    unittest.main()
