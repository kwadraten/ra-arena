"""Synthetic unit tests for offpolicy.py. No real game data or binaries used."""
import contextlib
import io
import json
import math
from pathlib import Path
import random
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest import mock

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import offpolicy


def _wait_only_input():
    """State where the default policy deterministically picks Wait (900) over Defend (-1500)."""
    return {
        "can_attack": False, "can_harass": False, "can_base_trade": False,
        "available_force": 0, "home_threat": 0, "home_defense": 0,
        "target_value": 0, "can_expand": False, "expand_cost": 0, "expand_income_gain": 0,
        "can_develop_tech": False, "tech_cost": 0, "tech_counter_gain": 0,
        "win_prob_bps": 5000, "outcome": "Win",
        "anti_air_gap": 0, "siege_gap": 0, "net_growth_delta_900": 0,
        "urgency_bps": 0, "wait_cost_per_900": 0,
        "inferred_expansion_bps": 0, "inferred_aggression_bps": 0, "inferred_tech_bps": 0,
    }


def _constant_reward_rows(game_specs, with_game_id=True):
    """Rows grouped by game; every row of a game shares one reward and logged Wait with propensity 1.

    game_specs is a list of (game_id, reward, n_rows). The default policy re-picks Wait, so
    every importance weight is 1 and SNIPS is the plain mean reward of the resampled rows.
    """
    rows = []
    for gid, reward, n_rows in game_specs:
        for j in range(n_rows):
            row = {
                "frame": j * 450,
                "chosen_idx": 5,
                "posture": "Wait",
                "propensity": 1.0,
                "input": _wait_only_input(),
                "reward_asset_delta_900": reward,
            }
            if with_game_id:
                row["game_id"] = gid
            rows.append(row)
    return rows


def _quantile(sorted_vals, q):
    pos = q * (len(sorted_vals) - 1)
    lo = int(math.floor(pos))
    hi = int(math.ceil(pos))
    return sorted_vals[lo] + (pos - lo) * (sorted_vals[hi] - sorted_vals[lo])


class OffPolicyTests(unittest.TestCase):
    def test_score_director_parity_truncation_and_ties(self):
        # Hand-computed case exercising negative integer truncation toward zero!
        # Attack: win_prob=4999, pivot=5000, odds_n60=30 => (4999-5000)*30 = -30 -> trunc_div(-30, 60) = 0!
        # (Python // would give -1, Rust / gives 0!)
        # target_value=200, n60=10 -> 2000/60 = 33
        # urgency_bps=70, n60=15 -> 1050/60 = 17
        # wait_cost=-30, n60=30 -> -900/60 = -15
        # home_gap=max(100-50, 0)=50, home_gap_n60=120 -> 6000/60 = 100
        # Attack = 0 + 33 + (17 + (-15)) - 100 = -65
        #
        # Harass: available_force=1500 >= 1000, net_growth=-50 -> max(50,0)*30/60 = 25,
        # inferred_exp=300*10/60 = 50, home_gap=50*60/60 = 50 -> 900 + 25 + 50 - 50 = 925
        #
        # Expand: gain=100*90/60=150, cost=100*20/60=33, urg=70*12/60=14, gap=50*60/60=50 -> 150-33-50-14=53
        #
        # Develop: anti_air_gap=0, siege_gap=10 -> deficit_bonus=2400, gain=100*60/60=100,
        # cost=150*20/60=50, rush=300*10/60=50, gap=50 -> 100+2400-50-50-50=2350
        #
        # Defend: home_gap=50 > 0 -> 2500 + 50*180/60 = 2650
        #
        # Wait: net_growth=-50 < 0 -> 50*60/60 = 50, wait_pen=(-30*60/60) + (70*20/60) = -30 + 23 = -7,
        # loss_bonus=0 (home_gap=50) -> 50 + 0 - (-7) = 57
        #
        # BaseTrade: available_force=1500 < 2500 -> -60000
        inp = {
            "can_attack": True,
            "can_harass": True,
            "can_base_trade": True,
            "available_force": 1500,
            "home_threat": 100,
            "home_defense": 50,
            "target_value": 200,
            "can_expand": True,
            "expand_cost": 100,
            "expand_income_gain": 100,
            "can_develop_tech": True,
            "tech_cost": 150,
            "tech_counter_gain": 100,
            "win_prob_bps": 4999,
            "outcome": "Loss",
            "anti_air_gap": 0,
            "siege_gap": 10,
            "net_growth_delta_900": -50,
            "urgency_bps": 70,
            "wait_cost_per_900": -30,
            "inferred_expansion_bps": 300,
            "inferred_aggression_bps": 300,
            "inferred_tech_bps": 0,
        }
        scores = offpolicy.score_director(inp)
        self.assertEqual(scores, [-65, 925, 53, 2350, 2650, 57, -60000])

        # Also check BaseTrade negative threat truncation and Rust tie-breaking (picks LAST max)
        probs_tie = offpolicy.target_policy_probs([100, 500, 500, 200], eval_tau=0.0)
        self.assertEqual(probs_tie, [0.0, 0.0, 1.0, 0.0])

        # Verify wait loss_bonus triggers when outcome=="Loss" and home_gap == 0
        inp_loss = dict(inp, home_threat=0, home_defense=0, wait_cost_per_900=0, urgency_bps=0, net_growth_delta_900=10)
        scores_loss = offpolicy.score_director(inp_loss)
        # Wait: growth_bonus=900 + loss_bonus=1200 - 0 = 2100
        self.assertEqual(scores_loss[5], 2100)

    def test_offpolicy_ips_snips_dr_and_optimize(self):
        # Generate 2,000 logged decisions from a suboptimal softmax logging policy (tau=600)
        # where Attack (idx 0) yields +500 reward when win_prob_bps > 6000, while Defend (idx 4) yields -200.
        # Under suboptimal weights (attack_odds_n60=0, defend_threat_base=1800), logging mostly picks Defend.
        # Improved weights (attack_odds_n60=120, defend_threat_base=200) prefer Attack when win_prob_bps > 6000.
        rng = random.Random(77)
        bad_weights = {"director.attack_odds_n60": 0, "director.defend_threat_base": 1800}
        good_weights = {"director.attack_odds_n60": 120, "director.defend_threat_base": 200}

        rows = []
        tau = 600.0
        for i in range(2000):
            win_prob = rng.randint(4000, 9000)
            inp = {
                "can_attack": True,
                "can_harass": False,
                "can_base_trade": False,
                "available_force": 3000,
                "home_threat": 200,
                "home_defense": 300,  # home_gap == 0, uses defend_threat_base
                "target_value": 2000,
                "can_expand": False,
                "expand_cost": 0,
                "expand_income_gain": 0,
                "can_develop_tech": False,
                "tech_cost": 0,
                "tech_counter_gain": 0,
                "win_prob_bps": win_prob,
                "outcome": "Win" if win_prob > 5000 else "Loss",
                "anti_air_gap": 0,
                "siege_gap": 0,
                "net_growth_delta_900": 100,
                "urgency_bps": 2000,
                "wait_cost_per_900": 200,
                "inferred_expansion_bps": 0,
                "inferred_aggression_bps": 0,
                "inferred_tech_bps": 0,
            }
            scores = offpolicy.score_director(inp, bad_weights)
            probs = offpolicy.target_policy_probs(scores, eval_tau=tau)
            # Sample action from logging policy
            u = rng.random()
            cum = 0.0
            chosen = len(probs) - 1
            for a, p in enumerate(probs):
                cum += p
                if u <= cum:
                    chosen = a
                    break
            prop = probs[chosen]

            # True reward structure depending on state and action
            noise = rng.gauss(0.0, 25.0)
            if chosen == 0:  # Attack
                r = (500.0 if win_prob > 6000 else -150.0) + noise
            elif chosen == 4:  # Defend
                r = -200.0 + noise
            elif chosen == 5:  # Wait
                r = 0.0 + noise
            else:
                r = -100.0 + noise

            rows.append({
                "game_id": f"g{i // 20:03d}",
                "frame": (i % 20) * 450,
                "chosen_idx": chosen,
                "posture": offpolicy.POSTURES[chosen],
                "tau": tau,
                "propensity": prop,
                "scores": scores,
                "input": inp,
                "reward_asset_delta_900": r,
            })

        res_good = offpolicy.evaluate_offpolicy(
            rows, good_weights, eval_tau=200.0, clip_w=10.0, bootstrap=200, seed=42
        )
        self.assertGreater(res_good["ess_fraction"], 0.15)
        self.assertGreater(res_good["delta_dr"], 100.0)
        self.assertGreater(res_good["delta_dr_ci95"][0], 50.0)
        self.assertGreater(res_good["snips"], res_good["baseline_mean"])
        self.assertGreater(res_good["ips"], res_good["baseline_mean"])
        # Default bootstrap is game-level: 2000 rows from 100 games of 20 rows.
        self.assertEqual(res_good["bootstrap_by"], "game")
        self.assertEqual(res_good["n_games"], 100)

        # Optimize starting from bad_weights over a small subset of bounds
        opt = offpolicy.optimize_weights(
            rows,
            init_weights=bad_weights,
            reg_bounds={
                "director.attack_odds_n60": (0, 240),
                "director.defend_threat_base": (0, 2400),
                "director.wait_growth_bonus": (0, 2700),
            },
            eval_tau=200.0,
            min_ess_frac=0.20,
            seed=42,
        )
        self.assertGreater(opt["candidate"]["dr"], opt["baseline"]["dr"] + 100.0)
        self.assertGreaterEqual(opt["candidate"]["ess_fraction"], 0.20)
        self.assertTrue(opt["params"])
        # optimize_weights forwards the bootstrap unit to both evaluations.
        self.assertEqual(opt["baseline"]["bootstrap_by"], "game")
        self.assertEqual(opt["candidate"]["bootstrap_by"], "game")
        opt_rows = offpolicy.optimize_weights(
            rows[:400],
            init_weights=bad_weights,
            reg_bounds={
                "director.attack_odds_n60": (0, 240),
                "director.defend_threat_base": (0, 2400),
            },
            eval_tau=200.0,
            max_iters=1,
            bootstrap=50,
            seed=42,
            bootstrap_by="row",
        )
        self.assertEqual(opt_rows["baseline"]["bootstrap_by"], "row")
        self.assertEqual(opt_rows["candidate"]["bootstrap_by"], "row")

    def test_game_bootstrap_matches_independent_cluster_recomputation(self):
        # Three games of unequal size (1, 2, 4 rows). Each replicate draws 3 game ids with
        # replacement and takes every row of each drawn game, so SNIPS is the row-count-weighted
        # mean reward of the drawn games. Expected quantiles are recomputed here from that rule.
        sizes = [1, 2, 4]
        values = [100.0, 300.0, -50.0]
        rows = _constant_reward_rows([(f"g{i}", values[i], sizes[i]) for i in range(3)])
        bootstrap = 500
        res = offpolicy.evaluate_offpolicy(rows, {}, bootstrap=bootstrap, seed=9)
        self.assertEqual(res["bootstrap_by"], "game")
        self.assertEqual(res["n_games"], 3)
        rng = random.Random(9)
        replicates = []
        for _ in range(bootstrap):
            drawn = [rng.randrange(3) for _ in range(3)]
            replicates.append(sum(sizes[g] * values[g] for g in drawn) / sum(sizes[g] for g in drawn))
        replicates.sort()
        expected = [_quantile(replicates, 0.025), _quantile(replicates, 0.975)]
        for got, want in zip(res["snips_ci95"], expected):
            self.assertAlmostEqual(got, want, places=9)

    def test_game_bootstrap_draws_one_id_per_game_each_replicate(self):
        specs = [("g0", 100.0, 1), ("g1", 300.0, 2), ("g2", -50.0, 4)]
        rows = _constant_reward_rows(specs)
        stops = []

        class RecordingRandom(random.Random):
            def randrange(self, *args):
                stops.append(args[-1])
                return super().randrange(*args)

        bootstrap = 25
        with mock.patch.object(offpolicy.random, "Random", RecordingRandom):
            offpolicy.evaluate_offpolicy(rows, {}, bootstrap=bootstrap, seed=1)
        # Every replicate draws exactly G = 3 ids over the 3 games, never over the 7 rows.
        self.assertEqual(len(stops), bootstrap * 3)
        self.assertEqual(set(stops), {3})

    def test_game_bootstrap_wider_than_row_bootstrap_on_correlated_rows(self):
        # Rewards are constant within a game, so rows of one game are perfectly correlated and an
        # iid row bootstrap understates the CI width. With G = 3 equal-sized games a game-level
        # replicate is the mean of 3 draws from {100, 300, -50}; all-min and all-max draws each
        # have probability 1/27 > 2.5%, so the game-level 95% CI is exactly [-50, 300].
        specs = [("g0", 100.0, 4), ("g1", 300.0, 4), ("g2", -50.0, 4)]
        rows = _constant_reward_rows(specs)
        scores = offpolicy.score_director(rows[0]["input"])
        self.assertEqual(scores.index(max(scores)), 5)
        mean_all = sum(r["reward_asset_delta_900"] for r in rows) / len(rows)

        game_res = offpolicy.evaluate_offpolicy(rows, {}, bootstrap=4000, seed=42)
        # Regression: the default must be the game-level cluster bootstrap.
        self.assertEqual(game_res["bootstrap_by"], "game")
        self.assertAlmostEqual(game_res["ess_fraction"], 1.0)
        self.assertAlmostEqual(game_res["snips"], mean_all)
        for got, want in zip(game_res["snips_ci95"], (-50.0, 300.0)):
            self.assertAlmostEqual(got, want, places=9)
        # DR equals the logged reward because the policy is deterministic on the logged action.
        for got, want in zip(game_res["dr_ci95"], (-50.0, 300.0)):
            self.assertAlmostEqual(got, want, places=9)
        for got in game_res["delta_dr_ci95"]:
            self.assertAlmostEqual(got, 0.0, places=9)

        row_res = offpolicy.evaluate_offpolicy(rows, {}, bootstrap=4000, seed=42, bootstrap_by="row")
        self.assertEqual(row_res["bootstrap_by"], "row")
        self.assertIsNone(row_res["n_games"])
        self.assertEqual(row_res["snips"], game_res["snips"])
        lo, hi = row_res["snips_ci95"]
        game_width = game_res["snips_ci95"][1] - game_res["snips_ci95"][0]
        # A row replicate averages 12 draws, so its CI is strictly inside [min, max] and narrower.
        self.assertGreater(lo, -50.0 + 20.0)
        self.assertLess(hi, 300.0 - 50.0)
        self.assertLess(hi - lo, game_width / 1.2)

    def test_row_bootstrap_fallback_when_game_id_missing(self):
        specs = [("g0", 100.0, 4), ("g1", 300.0, 4), ("g2", -50.0, 4)]
        bootstrap = 200
        no_key = offpolicy.evaluate_offpolicy(
            _constant_reward_rows(specs, with_game_id=False), {}, bootstrap=bootstrap, seed=42
        )
        self.assertEqual(no_key["bootstrap_by"], "row")
        self.assertIsNone(no_key["n_games"])
        self.assertIn("snips_ci95", no_key)
        # One row without the key is enough to fall back: unknown games could straddle clusters.
        partial = _constant_reward_rows(specs)
        del partial[3]["game_id"]
        partial_res = offpolicy.evaluate_offpolicy(partial, {}, bootstrap=bootstrap, seed=42)
        self.assertEqual(partial_res["bootstrap_by"], "row")
        explicit = offpolicy.evaluate_offpolicy(
            _constant_reward_rows(specs), {}, bootstrap=bootstrap, seed=42, bootstrap_by="row"
        )
        # Same rows, same seed, same resampling unit: the SNIPS interval is identical.
        self.assertEqual(partial_res["snips_ci95"], explicit["snips_ci95"])
        null_key = _constant_reward_rows(specs)
        null_key[3]["game_id"] = None
        self.assertEqual(
            offpolicy.evaluate_offpolicy(null_key, {}, bootstrap=20, seed=42)["bootstrap_by"], "row"
        )
        # The mode is reported even when no bootstrap is requested.
        off = offpolicy.evaluate_offpolicy(_constant_reward_rows(specs), {}, bootstrap=0)
        self.assertEqual(off["bootstrap_by"], "game")
        self.assertIsNone(off["snips_ci95"])
        # Unknown units are rejected; recovery by passing a valid unit.
        rows = _constant_reward_rows(specs)
        with self.assertRaises(ValueError):
            offpolicy.evaluate_offpolicy(rows, {}, bootstrap=10, bootstrap_by="player")
        self.assertEqual(
            offpolicy.evaluate_offpolicy(rows, {}, bootstrap=10, bootstrap_by="game")["bootstrap_by"], "game"
        )

    def test_cli_eval_and_optimize(self):
        rng = random.Random(11)
        rows = []
        for i in range(60):
            inp = {
                "can_attack": True, "can_harass": False, "can_base_trade": False,
                "available_force": 3000, "home_threat": 0, "home_defense": 0,
                "target_value": 2000, "can_expand": False, "expand_cost": 0,
                "expand_income_gain": 0, "can_develop_tech": False, "tech_cost": 0,
                "tech_counter_gain": 0, "win_prob_bps": 7000, "outcome": "Win",
                "anti_air_gap": 0, "siege_gap": 0, "net_growth_delta_900": 0,
                "urgency_bps": 0, "wait_cost_per_900": 0,
                "inferred_expansion_bps": 0, "inferred_aggression_bps": 0, "inferred_tech_bps": 0,
            }
            scores = offpolicy.score_director(inp)
            probs = offpolicy.target_policy_probs(scores, eval_tau=500.0)
            chosen = 0 if i % 2 == 0 else 5
            rows.append({
                "game_id": f"g{i // 10}",
                "chosen_idx": chosen,
                "propensity": probs[chosen],
                "input": inp,
                "reward_asset_delta_900": 400.0 if chosen == 0 else -50.0 + rng.gauss(0, 5),
            })
        with TemporaryDirectory() as tmp:
            p = Path(tmp)
            dir_path = p / "director.jsonl"
            dir_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            ev_out = p / "ev.json"
            opt_out = p / "opt.json"
            with contextlib.redirect_stdout(io.StringIO()):
                offpolicy.main(["eval", str(dir_path), "--params", "director.attack_odds_n60=60",
                                "--bootstrap-by", "row", "--out", str(ev_out)])
                offpolicy.main(["optimize", str(dir_path), "--eval-tau", "200", "--out", str(opt_out)])
            self.assertTrue(ev_out.is_file())
            self.assertTrue(opt_out.is_file())
            ev = json.loads(ev_out.read_text(encoding="utf-8"))
            self.assertEqual(ev["bootstrap_by"], "row")
            self.assertIsNone(ev["n_games"])
            opt = json.loads(opt_out.read_text(encoding="utf-8"))
            self.assertEqual(opt["baseline"]["bootstrap_by"], "game")
            self.assertEqual(opt["candidate"]["n_games"], 6)


if __name__ == "__main__":
    unittest.main()
