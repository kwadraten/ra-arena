"""Synthetic unit tests for belief_audit.py. No real game data or binaries used."""
import contextlib
import gzip
import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import belief_audit

RULES = "\n".join([
    "; synthetic rules",
    "[AMCV]",
    "Cost=3000",
    "[SMCV]",
    "Cost=3000",
    "[HTNK]",
    "cost=900 ; lowercase key with trailing comment",
    "[E1]",
    "Cost=200",
    "[NAWEAP]",
    "Cost=2000",
    "[NAPOWR]",
    "Cost=800",
    "[BROKEN]",
    "Cost=abc",
    "",
])

COSTS = {"AMCV": 3000, "SMCV": 3000, "HTNK": 900, "E1": 200, "NAWEAP": 2000, "NAPOWR": 800}


def _player(objects, unit_value, credits, spent, produced, building_value=0):
    return {
        "credits": credits,
        "objects": objects,
        "stats": {
            "unitValue": unit_value,
            "buildingValue": building_value,
            "spent": spent,
            "producedByType": produced,
        },
    }


def _snapshot(frame, p1, p2):
    return {"frame": frame, "players": {"p1": p1, "p2": p2}}


def _snapshot_set():
    """Five snapshots over 1800 frames.

    p2 holdings: AMCV at 0; HTNK(hp50)+E1+NAWEAP at 450; E1+HTNK at 900;
    two HTNK+E1 at 1350; HTNK+E1 at 1800.
    producedByType diffs over a 900-frame window are priced with full rules Cost.
    """
    own = lambda: _player([["SMCV", 56, 81, 100, 0, "vehicle"]], 3000, 0, 0, {})
    return [
        _snapshot(0, own(), _player([["AMCV", 82, 54, 100, 0, "vehicle"]], 3000, 10000, 0, {})),
        _snapshot(
            450,
            own(),
            _player(
                [
                    ["HTNK", 70, 70, 50, 0, "vehicle"],
                    ["E1", 71, 71, 100, 0, "infantry"],
                    ["NAWEAP", 80, 70, 100, 0, "building"],
                ],
                1100,
                500,
                1000,
                {"E1": 1, "HTNK": 1, "NAWEAP": 1},
                building_value=2000,
            ),
        ),
        _snapshot(
            900,
            own(),
            _player(
                [
                    ["HTNK", 70, 70, 100, 0, "vehicle"],
                    ["E1", 71, 71, 100, 0, "infantry"],
                ],
                1100,
                700,
                1500,
                {"E1": 1, "HTNK": 1, "NAWEAP": 1},
            ),
        ),
        _snapshot(
            1350,
            own(),
            _player(
                [
                    ["HTNK", 70, 70, 100, 0, "vehicle"],
                    ["HTNK", 72, 72, 100, 0, "vehicle"],
                    ["E1", 71, 71, 100, 0, "infantry"],
                ],
                2000,
                900,
                2000,
                {"E1": 2, "HTNK": 2, "NAWEAP": 1, "NAPOWR": 1},
            ),
        ),
        _snapshot(
            1800,
            own(),
            _player(
                [
                    ["HTNK", 70, 70, 100, 0, "vehicle"],
                    ["E1", 71, 71, 100, 0, "infantry"],
                ],
                1100,
                1200,
                2600,
                {"E1": 3, "HTNK": 2, "NAWEAP": 1, "NAPOWR": 1},
            ),
        ),
    ]


def _belief(hidden, cash, capacity, income, tier, posture="EarlyRush"):
    return {
        "expected_hidden_army": hidden,
        "p90_hidden_army": hidden,
        "expected_cash": cash,
        "expected_capacity900": capacity,
        "expected_income900": income,
        "dominant_tier": tier,
        "dominant_posture": posture,
    }


def _learn_steps():
    return [
        {"frame": 0, "predictions": {"belief": _belief(3000, 8000, 500, 1000, 0)}},
        {"frame": 16, "predictions": {"belief": _belief(0, 0, 0, 0, 0)}},
        {"frame": 448, "predictions": {"belief": _belief(0, 200, 1000, 1200, 0)}},
        {"frame": 464, "predictions": {"belief": _belief(0, 0, 0, 0, 0)}},
        {"frame": 880, "predictions": {"belief": _belief(100, 300, 2500, 1500, 2)}},
        {"frame": 1344, "predictions": {"belief": _belief(2000, 800, 0, 0, 1)}},
    ]


def _observation(frame, enemies):
    return {"tick": frame // 16, "frame": frame, "units": [], "enemies": enemies}


def _observations():
    return [
        _observation(0, []),
        _observation(16, []),
        _observation(448, [
            {"type": "HTNK", "category": "vehicle", "health": 50, "owner": "p2"},
            {"type": "NAWEAP", "category": "building", "health": 100, "owner": "p2"},
            {"type": "GHOST", "category": "vehicle", "health": 100, "owner": "Neutral"},
        ]),
        _observation(464, []),
        _observation(880, [
            {"type": "HTNK", "category": "vehicle", "health": 100, "owner": "p2"},
            {"type": "E1", "category": "infantry", "health": 100, "owner": "p2"},
        ]),
        _observation(1344, [
            {"type": "HTNK", "category": "vehicle", "health": 100, "owner": "p2"},
        ]),
    ]


def _write_game(root, snapshots=None, learn=None, observations=None, rules=RULES):
    root = Path(root)
    root.mkdir(parents=True, exist_ok=True)
    (root / "rulesmd.ini").write_text(rules, encoding="utf-8")
    with (root / "positions.jsonl").open("w", encoding="utf-8", newline="\n") as stream:
        for snap in _snapshot_set() if snapshots is None else snapshots:
            stream.write(json.dumps(snap, separators=(",", ":")) + "\n")
    with gzip.open(root / "ares.learn.jsonl.gz", "wt", encoding="utf-8", newline="\n") as stream:
        for row in _learn_steps() if learn is None else learn:
            stream.write(json.dumps(row, separators=(",", ":")) + "\n")
    with gzip.open(root / "ares.tap.in.gz", "wt", encoding="utf-8", newline="\n") as stream:
        stream.write("BOOT\n")
        for frame in _observations() if observations is None else observations:
            stream.write(json.dumps(frame, separators=(",", ":")) + "\n")
    return root


class RulesCostTests(unittest.TestCase):
    def test_load_costs_is_case_insensitive_and_skips_bad_values(self):
        with TemporaryDirectory() as tmp:
            path = _write_game(tmp) / "rulesmd.ini"
            self.assertEqual(belief_audit.load_costs(path), COSTS)

    def test_referee_unit_value_ignores_damage_and_buildings(self):
        objects = [
            ["HTNK", 70, 70, 50, 0, "vehicle"],
            ["E1", 71, 71, 100, 0, "infantry"],
            ["NAWEAP", 80, 70, 100, 0, "building"],
        ]
        self.assertEqual(belief_audit.unit_value(belief_audit.unit_objects(objects), COSTS), 1100)

    def test_unknown_unit_type_counts_zero_like_the_referee(self):
        objects = [["PDPLANE", 70, 70, 100, 0, "aircraft"]]
        self.assertEqual(belief_audit.unit_value(objects, COSTS), 0)

    def test_visible_unit_value_drops_buildings_and_neutral_owner(self):
        observation = _observations()[2]
        self.assertEqual(belief_audit.visible_unit_value(observation, COSTS), 900)


class AlignmentTests(unittest.TestCase):
    def test_align_steps_matches_first_snapshot_at_or_after_within_tolerance(self):
        snap_frames = [0, 450, 900, 1350, 1800]
        rows = _learn_steps()
        aligned = belief_audit.align_steps(rows, snap_frames, tolerance=64)
        self.assertEqual([int(row["frame"]) for row, _ in aligned], [0, 448, 880, 1344])
        self.assertEqual([snap_frames[idx] for _, idx in aligned], [0, 450, 900, 1350])

    def test_step_beyond_tolerance_is_unpaired(self):
        snap_frames = [0, 450, 900]
        rows = [{"frame": 16}, {"frame": 464}, {"frame": 1350}]
        self.assertEqual(belief_audit.align_steps(rows, snap_frames, tolerance=64), [])


class PricingCheckTests(unittest.TestCase):
    def test_all_snapshots_match_referee_unit_value(self):
        result = belief_audit.pricing_check(_snapshot_set(), COSTS)
        self.assertEqual(result["checked"], 10)
        self.assertEqual(result["matched"], 10)
        self.assertEqual(result["mismatches"], [])
        self.assertEqual(result["unknown_types"], [])

    def test_mismatch_and_unknown_type_are_reported(self):
        snaps = _snapshot_set()
        snaps[1]["players"]["p2"]["stats"]["unitValue"] = 999
        snaps[1]["players"]["p2"]["objects"].append(["SPYP", 72, 72, 100, 0, "infantry"])
        result = belief_audit.pricing_check(snaps, COSTS)
        self.assertEqual(result["checked"], 10)
        self.assertEqual(result["matched"], 9)
        self.assertEqual(result["unknown_types"], ["SPYP"])
        self.assertEqual(result["mismatches"][0]["frame"], 450)
        self.assertEqual(result["mismatches"][0]["seat"], "p2")


class AuditGameTests(unittest.TestCase):
    def _audit(self, **overrides):
        with TemporaryDirectory() as tmp:
            game = _write_game(Path(tmp) / "0000", **overrides)
            costs = belief_audit.load_costs(game / "rulesmd.ini")
            return belief_audit.audit_game(game, costs)

    def test_hidden_army_compares_referee_units_with_visible_observation(self):
        hidden = self._audit()["hidden_now"]
        self.assertEqual(hidden["steps"], 4)
        self.assertEqual(hidden["true_mean"], 1075)
        self.assertEqual(hidden["pred_mean"], 1275)
        self.assertEqual(hidden["bias"], 200)
        self.assertEqual(hidden["pred_zero_while_true_positive"], 1)

    def test_never_seen_unit_types_price_the_unseen_remainder(self):
        self.assertEqual(self._audit()["hidden_never"], {"steps": 4, "true_mean": 800})

    def test_window_labels_use_produced_by_type_and_cash_flow(self):
        result = self._audit()
        self.assertEqual(result["capacity900"], {"steps": 3, "true_mean": 2367, "pred_mean": 1333, "bias": -1033})
        self.assertEqual(result["income900"], {"steps": 3, "true_mean": 1000, "pred_mean": 1233, "bias": 233})

    def test_cash_and_tier_track_referee_balance_and_hypothesis_tier(self):
        result = self._audit()
        self.assertEqual(result["cash"], {"steps": 4, "true_mean": 3025, "pred_mean": 2325})
        self.assertEqual(result["tier"], {"first": 0, "last": 1, "observed": [0, 1, 2]})

    def test_missing_snapshot_costs_no_fake_window_label(self):
        snaps = _snapshot_set()[:4]
        result = self._audit(snapshots=snaps)
        self.assertEqual(result["capacity900"]["steps"], 2)
        self.assertEqual(result["income900"]["steps"], 2)


class CliTests(unittest.TestCase):
    def test_audit_writes_json_and_refuses_to_overwrite(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            game = _write_game(root / "run" / "0000")
            out = root / "audit.json"
            with contextlib.redirect_stdout(io.StringIO()):
                belief_audit.main(["audit", str(root / "run"), "--rules", str(game / "rulesmd.ini"), "--out", str(out)])
            payload = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(len(payload["games"]), 1)
            self.assertEqual(payload["games"][0]["steps"], 4)
            with self.assertRaises(ValueError):
                with contextlib.redirect_stdout(io.StringIO()):
                    belief_audit.main(["audit", str(root / "run"), "--rules", str(game / "rulesmd.ini"), "--out", str(out)])


if __name__ == "__main__":
    unittest.main()
