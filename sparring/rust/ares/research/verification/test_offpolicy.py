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

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import offpolicy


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
                offpolicy.main(["eval", str(dir_path), "--params", "director.attack_odds_n60=60", "--out", str(ev_out)])
                offpolicy.main(["optimize", str(dir_path), "--eval-tau", "200", "--out", str(opt_out)])
            self.assertTrue(ev_out.is_file())
            self.assertTrue(opt_out.is_file())


if __name__ == "__main__":
    unittest.main()
