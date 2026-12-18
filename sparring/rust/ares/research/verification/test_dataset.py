"""Synthetic unit tests for dataset.py. No real game data or binaries used."""
import gzip
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import dataset


def _make_step(tick, frame, cash=1000, own_unit_val=3000, vis_enemy_val=1200,
               chosen_idx=0, posture="Attack", win_prob_bps=6200):
    return {
        "schema": 1,
        "tick": tick,
        "frame": frame,
        "state": {
            "cash": cash,
            "power_gen": 200,
            "power_use": 100,
            "own_units": 10,
            "own_buildings": 5,
            "own_harvesters": 2,
            "own_tanks": 8,
            "own_infantry": 0,
            "own_aircraft": 0,
            "own_unit_value": own_unit_val,
            "own_building_value": 4000,
            "own_bases": 1,
            "vis_enemy_units": 4,
            "vis_enemy_buildings": 2,
            "vis_enemy_value": vis_enemy_val,
            "ores_visible": 50,
            "gems_visible": 10,
            "orders_count": 3,
        },
        "modules_mask": [1, 0, 0],
        "director": {
            "posture": posture,
            "chosen_idx": chosen_idx,
            "tau": 200,
            "propensity": 0.45,
            "scores": [1200, 900, 400, 300, -1500, 800, -10000],
            "postures": ["Attack", "Harass", "Expand", "Develop", "Defend", "Wait", "BaseTrade"],
            "input": {
                "can_attack": True,
                "can_harass": True,
                "can_base_trade": False,
                "available_force": own_unit_val,
                "home_threat": 0,
                "home_defense": 500,
                "target_value": 4000,
                "can_expand": False,
                "expand_cost": 0,
                "expand_income_gain": 0,
                "can_develop_tech": False,
                "tech_cost": 0,
                "tech_counter_gain": 0,
                "win_prob_bps": win_prob_bps,
                "outcome": "Win",
                "anti_air_gap": 0,
                "siege_gap": 0,
                "net_growth_delta_900": 200,
                "urgency_bps": 3000,
                "wait_cost_per_900": 100,
                "inferred_expansion_bps": 2000,
                "inferred_aggression_bps": 4000,
                "inferred_tech_bps": 1000,
            },
        },
        "predictions": {
            "belief": {
                "expected_hidden_army": 1500,
                "p90_hidden_army": 2200,
                "expected_income900": 1800,
                "expected_capacity900": 2400,
                "expected_cash": 900,
                "dominant_tier": 2,
                "dominant_posture": "Attack",
                "economy_scale_bps": 10000,
                "entropy_bps": 4000,
            },
            "lanchester": [
                {
                    "context": "main_front",
                    "win_prob_bps": win_prob_bps,
                    "own_rem": 2000,
                    "enemy_rem": 0,
                    "duration_frames": 450,
                    "own_val": own_unit_val,
                    "enemy_val": 2500,
                }
            ],
            "timing": {"net_growth_delta_900": 200, "earliest_close_frame": 1800, "windows": []},
            "field_race": [],
        },
    }


def _make_snap(frame, p1_credits, p1_uv, p1_bv, p1_spent, p2_credits, p2_uv, p2_bv, p2_spent):
    return {
        "frame": frame,
        "hz": 45,
        "players": {
            "p1": {
                "credits": p1_credits,
                "stats": {
                    "units": 10,
                    "unitValue": p1_uv,
                    "buildingValue": p1_bv,
                    "spent": p1_spent,
                    "unitsKilled": 0,
                    "unitsLost": 0,
                    "buildingsKilled": 0,
                    "buildingsLost": 0,
                },
            },
            "p2": {
                "credits": p2_credits,
                "stats": {
                    "units": 10,
                    "unitValue": p2_uv,
                    "buildingValue": p2_bv,
                    "spent": p2_spent,
                    "unitsKilled": 0,
                    "unitsLost": 0,
                    "buildingsKilled": 0,
                    "buildingsLost": 0,
                },
            },
        },
    }


def _write_jsonl(path, objs, gz=False):
    text = "\n".join(json.dumps(o) for o in objs) + "\n"
    if gz:
        with gzip.open(path, "wb") as f:
            f.write(text.encode("utf-8"))
    else:
        path.write_text(text, encoding="utf-8")


def _write_observations(path, observations, gz=False):
    text = "\n".join(["BOOT"] + [json.dumps(o) for o in observations]) + "\n"
    if gz:
        with gzip.open(path, "wb") as f:
            f.write(text.encode("utf-8"))
    else:
        path.write_text(text, encoding="utf-8")


RULES = """
[HTNK]
Cost=900
[E1]
Cost=200
[NAWEAP]
Cost=2000
[GHOST]
Cost=500
"""


class DatasetTests(unittest.TestCase):
    def test_swap_alignment_gz_and_sentinel(self):
        with TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run1"
            g0 = run_dir / "0000"
            g1 = run_dir / "0001"
            g2 = run_dir / "0002"
            g3 = run_dir / "0003"
            g4 = run_dir / "0004"
            for d in (g0, g1, g2, g3, g4):
                d.mkdir(parents=True)

            # Game 0000: swap=False (Ares is p1, foe is p2), plain jsonl + truncated sentinel
            rules = Path(tmp) / "rulesmd.ini"
            rules.write_text(RULES, encoding="ascii")
            steps0 = [
                _make_step(0, 448, cash=1000, own_unit_val=3000, vis_enemy_val=1200),
                _make_step(1, 896, cash=1200, own_unit_val=3400, vis_enemy_val=1000),
                {"schema": 1, "truncated": True},
            ]
            # Snap at 450: p1 (own) assets = 1000+3000+4000=8000, spent=2000;
            #               p2 (foe) credits=750, uv=2800, bv=4000 (assets=7550), spent=1500
            # Snap at 900: p1 uv=2500, bv=4000, spent=2000 -> loss = 3000+4000+0 - 6500 = 500
            #               p2 uv=1000, bv=4000, spent=1500 -> loss = 2800+4000+0 - 5000 = 1800
            # Snap at 1350: p1 credits=1500, uv=4000, bv=4000 (assets=9500), spent=3500
            #                p2 credits=500, uv=1500, bv=3500 (assets=5500), spent=3200
            # Net adv at 450 = 8000 - 7550 = 450; at 1350 = 9500 - 5500 = 4000 -> delta_900 = 3550
            snaps0 = [
                _make_snap(450, 1000, 3000, 4000, 2000, 750, 2800, 4000, 1500),
                _make_snap(900, 1200, 2500, 4000, 2000, 600, 1000, 4000, 1500),
                _make_snap(1350, 1500, 4000, 4000, 3500, 500, 1500, 3500, 3200),
            ]
            _write_jsonl(g0 / "ares.learn.jsonl", steps0, gz=False)
            _write_jsonl(g0 / "positions.jsonl", snaps0, gz=False)
            _write_observations(g0 / "ares.tap.in.gz", [
                {"frame": 448, "enemies": [
                    {"type": "HTNK", "category": "vehicle", "health": 50, "owner": "p2"},
                    {"type": "E1", "category": "infantry", "health": 100, "owner": "p2"},
                    {"type": "NAWEAP", "category": "building", "health": 100, "owner": "p2"},
                    {"type": "GHOST", "category": "vehicle", "health": 100, "owner": "Neutral"},
                ]},
                {"frame": 896, "enemies": [
                    {"type": "HTNK", "category": "vehicle", "health": 25, "owner": "p2"},
                ]},
            ], gz=True)

            # Game 0001: swap=True (Ares is STILL p1, foe is STILL p2; swap only swaps waypoints), .gz for both!
            steps1 = [_make_step(0, 450, cash=500, own_unit_val=2000, vis_enemy_val=500)]
            snaps1 = [
                _make_snap(450, 500, 2000, 3000, 800, 999, 2500, 3000, 1000),
                _make_snap(900, 600, 1900, 3000, 800, 900, 2000, 3000, 1000),
                _make_snap(1350, 700, 3000, 3000, 1800, 800, 2100, 3000, 2200),
            ]
            _write_jsonl(g1 / "ares.learn.jsonl.gz", steps1, gz=True)
            _write_jsonl(g1 / "positions.jsonl.gz", snaps1, gz=True)
            _write_observations(g1 / "ares.tap.in", [
                {"frame": 450, "enemies": [
                    {"type": "HTNK", "category": "vehicle", "health": 100, "owner": "p2"},
                    {"type": "NAWEAP", "category": "building", "health": 100, "owner": "p2"},
                ]},
            ], gz=False)

            # Game 0002: timeout, no positions.jsonl
            _write_jsonl(g2 / "ares.learn.jsonl", [_make_step(0, 16), _make_step(1, 32)], gz=False)

            # Game 0003: error outcome -> skipped
            _write_jsonl(g3 / "ares.learn.jsonl", [_make_step(0, 16)], gz=False)

            # Game 0004: opponent forfeit -> skipped and counted in opponent_forfeits_skipped
            _write_jsonl(g4 / "ares.learn.jsonl", [_make_step(0, 16)], gz=False)

            summary = {
                "rows": [
                    {"id": "0000", "map": "PCOFDUNE.MAP", "side": 6, "enemy_side": 0,
                     "opponent": "native-brutal", "seed": 1, "swap": False, "outcome": "win", "frames": 1500},
                    {"id": "0001", "map": "PCOFDUNE.MAP", "side": 6, "enemy_side": 0,
                     "opponent": "native-brutal", "seed": 2, "swap": True, "outcome": "loss", "frames": 1500},
                    {"id": "0002", "map": "XMP32S8.MAP", "side": 0, "enemy_side": 6,
                     "opponent": "script", "seed": 3, "swap": False, "outcome": "timeout", "frames": 27000},
                    {"id": "0003", "map": "XMP32S8.MAP", "side": 0, "enemy_side": 6,
                     "opponent": "script", "seed": 4, "swap": False, "outcome": "error", "frames": 0},
                    {"id": "0004", "map": "XMP32S8.MAP", "side": 0, "enemy_side": 6,
                     "opponent": "opponent-bot", "seed": 5, "swap": False, "outcome": "invalid",
                     "opponent_forfeit": True, "frames": 120},
                ]
            }
            (run_dir / "summary.json").write_text(json.dumps(summary), encoding="utf-8")

            out_dir = Path(tmp) / "out_ds"
            costs = dataset.load_costs(rules)
            manifest = dataset.build_dataset([run_dir], out_dir, stride=1, costs=costs)
            self.assertEqual(manifest["games_processed"], 3)
            self.assertEqual(manifest["games_skipped"], 2)
            self.assertEqual(manifest["opponent_forfeits_skipped"], 1)
            self.assertEqual(manifest["counts"], {"value": 5, "belief": 3, "lanchester": 3, "director": 5})

            val_rows = dataset.read_jsonl(out_dir / "value.jsonl")
            bel_rows = dataset.read_jsonl(out_dir / "belief.jsonl")
            lan_rows = dataset.read_jsonl(out_dir / "lanchester.jsonl")
            dir_rows = dataset.read_jsonl(out_dir / "director.jsonl")

            # Verify sentinel skipped & y_win labels
            self.assertEqual([r["y_win"] for r in val_rows], [1.0, 1.0, 0.0, None, None])
            # Verify game 0000 step at frame 448 aligned to snap 450 and 1350
            self.assertEqual(val_rows[0]["future_asset_delta_900"], 3550)
            self.assertEqual(val_rows[0]["features"]["snap_foe_credits"], 750)
            # Verify game 0001 swap=True still reads p1 as own (500) and p2 as foe (999)
            self.assertEqual(val_rows[2]["features"]["snap_own_credits"], 500)
            self.assertEqual(val_rows[2]["features"]["snap_foe_credits"], 999)
            self.assertEqual(bel_rows[2]["game_id"], "0001")
            self.assertEqual(bel_rows[2]["true_cash"], 999)
            # Full-price visible units only: HTNK=900, building and neutral excluded.
            self.assertEqual(bel_rows[2]["true_hidden_army"], 2500 - 900)
            self.assertEqual(bel_rows[2]["true_spend900"], 2200 - 1000)

            # Verify game 0000 belief at frame 448: HTNK 900 + E1 200 visible.
            self.assertEqual(bel_rows[0]["true_hidden_army"], 2800 - 1100)
            self.assertEqual(bel_rows[0]["true_cash"], 750)
            # Half-health HTNK still counts at full rules cost, so only 100 is hidden.
            self.assertEqual(bel_rows[1]["true_hidden_army"], 1000 - 900)
            self.assertEqual(bel_rows[0]["true_spend900"], 3200 - 1500)

            # Verify lanchester game 0000 step 0 (450->900): own_loss=500, enemy_loss=1800 -> won_trade=1
            self.assertEqual(lan_rows[0]["actual_own_loss"], 500)
            self.assertEqual(lan_rows[0]["actual_enemy_loss"], 1800)
            self.assertEqual(lan_rows[0]["actual_won_trade"], 1)
            # Game 0000 step 1 (900->1350): own_loss=0, enemy_loss=1700 -> won_trade=1
            self.assertEqual(lan_rows[1]["actual_own_loss"], 0)
            self.assertEqual(lan_rows[1]["actual_enemy_loss"], 1700)
            self.assertEqual(lan_rows[1]["actual_won_trade"], 1)
            # Game 0001 (swap=True): own is STILL p1 (2000->1900, spent 800->800 => loss=100),
            # foe is STILL p2 (2500->2000, spent 1000->1000 => loss=500) => won_trade=1
            self.assertEqual(lan_rows[2]["game_id"], "0001")
            self.assertEqual(lan_rows[2]["actual_own_loss"], 100)
            self.assertEqual(lan_rows[2]["actual_enemy_loss"], 500)
            self.assertEqual(lan_rows[2]["actual_won_trade"], 1)
            self.assertNotIn("0004", {r["game_id"] for r in val_rows + bel_rows + lan_rows + dir_rows})

            # Verify timeout game 0002 has no snap_ features and None reward
            self.assertFalse(any(k.startswith("snap_") for k in val_rows[3]["features"]))
            self.assertIsNone(dir_rows[3]["reward_asset_delta_900"])
            self.assertIsNone(dir_rows[3]["reward_asset_delta_450"])
            self.assertIsNone(dir_rows[3]["y_win"])
            # Game 0000 step 0 (frame 448): snap at 450 (adv=450) and 900 (adv=2100) => delta_450 = 1650
            self.assertEqual(dir_rows[0]["reward_asset_delta_450"], 1650)
            # Game 0000 step 1 (frame 896): snap at 900 (adv=2100) and 1350 (adv=4000) => delta_450 = 1900, delta_900 = None
            self.assertEqual(dir_rows[1]["reward_asset_delta_450"], 1900)
            self.assertIsNone(dir_rows[1]["reward_asset_delta_900"])

    def test_skips_inactive_director_steps(self):
        with TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run"
            g0 = run_dir / "0000"
            g0.mkdir(parents=True)
            inactive = _make_step(0, 0)
            inactive["director"] = {"active": False, "posture": "Wait", "chosen_idx": 5, "tau": 0, "propensity": 1.0}
            active = _make_step(1, 3200)
            _write_jsonl(g0 / "ares.learn.jsonl", [inactive, active])
            (run_dir / "summary.json").write_text(json.dumps({
                "rows": [{"id": "0000", "map": "PCOFDUNE.MAP", "side": 6, "enemy_side": 0,
                          "opponent": "script", "seed": 1, "swap": False, "outcome": "win", "frames": 3300}]
            }), encoding="utf-8")
            out_dir = Path(tmp) / "out"
            m = dataset.build_dataset([run_dir], out_dir)
            self.assertEqual(m["counts"]["value"], 2)
            self.assertEqual(m["counts"]["director"], 1)

    def test_stride_and_exclusive_out(self):
        with TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run"
            g0 = run_dir / "0000"
            g0.mkdir(parents=True)
            _write_jsonl(g0 / "ares.learn.jsonl", [_make_step(i, i * 16) for i in range(5)])
            (run_dir / "summary.json").write_text(json.dumps({
                "rows": [{"id": "0000", "map": "PCOFDUNE.MAP", "side": 6, "enemy_side": 0,
                          "opponent": "script", "seed": 1, "swap": False, "outcome": "win", "frames": 100}]
            }), encoding="utf-8")
            out_dir = Path(tmp) / "out"
            m = dataset.build_dataset([run_dir], out_dir, stride=2)
            self.assertEqual(m["counts"]["value"], 3)
            with self.assertRaises(ValueError):
                dataset.build_dataset([run_dir], out_dir, stride=1)


class HiddenLabelTests(unittest.TestCase):
    """true_hidden_army uses full prices and non-building visible units only."""

    def _build(self, snap_unit_val, enemies, with_tap=True, with_costs=True, obs_frame=448):
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "0000"
            game.mkdir(parents=True)
            _write_jsonl(game / "ares.learn.jsonl", [_make_step(0, 448)])
            _write_jsonl(game / "positions.jsonl", [
                _make_snap(450, 1000, 3000, 4000, 500, 1000, snap_unit_val, 4000, 500),
            ])
            if with_tap:
                _write_observations(game / "ares.tap.in.gz",
                                    [{"frame": obs_frame, "enemies": enemies}], gz=True)
            rules = Path(tmp) / "rulesmd.ini"
            rules.write_text(RULES, encoding="ascii")
            costs = dataset.load_costs(rules) if with_costs else None
            out = dataset.build_game(game, {"id": "0000", "map": "PCOFDUNE.MAP", "side": 6,
                                            "enemy_side": 0, "opponent": "native-brutal",
                                            "seed": 1, "swap": False, "outcome": "loss"},
                                     costs=costs)
            return out["belief_rows"][0]["true_hidden_army"]

    def test_damaged_visible_unit_is_not_hidden(self):
        hidden = self._build(900, [{"type": "HTNK", "category": "vehicle",
                                    "health": 25, "owner": "p2"}])
        self.assertEqual(hidden, 0)

    def test_buildings_defenses_neutral_and_unknown_types_are_not_subtracted(self):
        enemies = [
            {"type": "HTNK", "category": "vehicle", "health": 100, "owner": "p2"},
            {"type": "NAWEAP", "category": "building", "health": 100, "owner": "p2"},
            {"type": "HTNK", "category": "defense", "health": 100, "owner": "p2"},
            {"type": "GHOST", "category": "vehicle", "health": 100, "owner": "Neutral"},
            {"type": "UNKN", "category": "vehicle", "health": 100, "owner": "p2"},
        ]
        self.assertEqual(self._build(1400, enemies), 500)

    def test_missing_tap_or_rules_or_frame_leaves_label_unknown(self):
        enemies = [{"type": "HTNK", "category": "vehicle", "health": 100, "owner": "p2"}]
        self.assertIsNone(self._build(1400, enemies, with_tap=False))
        self.assertIsNone(self._build(1400, enemies, with_costs=False))
        self.assertIsNone(self._build(1400, enemies, obs_frame=432))


class IncomeLabelTests(unittest.TestCase):
    """true_income900 is the cash that arrived over the window, not what the opponent spent."""

    def _belief_rows(self, p2_credits, p2_spent):
        """One step at frame 450 and two snapshots 900 frames apart for the foe (p2)."""
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "0000"
            game.mkdir(parents=True)
            _write_jsonl(game / "ares.learn.jsonl", [_make_step(0, 450)])
            _write_jsonl(game / "positions.jsonl", [
                _make_snap(450, 1000, 3000, 4000, 500, p2_credits[0], 2800, 4000, p2_spent[0]),
                _make_snap(1350, 1000, 3000, 4000, 500, p2_credits[1], 2800, 4000, p2_spent[1]),
            ])
            out = dataset.build_game(game, {"id": "0000", "map": "PCOFDUNE.MAP", "side": 6,
                                            "enemy_side": 0, "opponent": "native-brutal",
                                            "seed": 1, "swap": False, "outcome": "loss"})
            return out["belief_rows"]

    def test_banking_opponent_earns_without_spending(self):
        # Credits 1000 -> 3000, spent unchanged: 2000 arrived and none of it was spent.
        row = self._belief_rows((1000, 3000), (500, 500))[0]
        self.assertEqual(row["true_spend900"], 0)
        self.assertEqual(row["true_income900"], 2000)
        self.assertEqual(row["pred_income900"], 1800)

    def test_spending_opponent_earns_the_same_amount(self):
        # Credits flat, spent 500 -> 2500: the same 2000 arrived and all of it was spent.
        row = self._belief_rows((1000, 1000), (500, 2500))[0]
        self.assertEqual(row["true_spend900"], 2000)
        self.assertEqual(row["true_income900"], 2000)

    def test_drained_credits_are_not_negative_income(self):
        # Credits 1000 -> 0 with no spending: the balance left without being income.
        row = self._belief_rows((1000, 0), (500, 500))[0]
        self.assertEqual(row["true_income900"], 0)

    def test_window_without_a_later_snapshot_has_no_income_label(self):
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "0000"
            game.mkdir(parents=True)
            _write_jsonl(game / "ares.learn.jsonl", [_make_step(0, 450)])
            _write_jsonl(game / "positions.jsonl",
                         [_make_snap(450, 1000, 3000, 4000, 500, 1000, 2800, 4000, 500)])
            out = dataset.build_game(game, {"id": "0000", "map": "PCOFDUNE.MAP", "side": 6,
                                            "enemy_side": 0, "opponent": "native-brutal",
                                            "seed": 1, "swap": False, "outcome": "loss"})
            row = out["belief_rows"][0]
            self.assertIsNone(row["true_income900"])
            self.assertIsNone(row["true_spend900"])


if __name__ == "__main__":
    unittest.main()
