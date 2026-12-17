import tempfile
import unittest
from collections import Counter
from dataclasses import replace
from pathlib import Path

import evolution as ev
import offline


def simulated(arms, cases, left="loss", right="win"):
    for c in cases:
        for s in (True, False):
            for a in arms:
                outcome = left if a == ev.BASE else right
                yield dict(arm=a.name, seed=c.seed, swap=s, outcome=outcome,
                           score=ev.reward(outcome, []))


class TestEvolution(unittest.TestCase):
    def setUp(self):
        self.arms = ev.population(27, 0, 1)
        self.cases = ev.scenarios(42, 0, 6, 16384)

    def test_block_design_varies_starts_countries_shroud_and_opponent(self):
        for name, layouts in ev.TRAIN.items():
            rows = [c for c in self.cases if c.map == name]
            self.assertEqual(set(range(10)), {c.own for c in rows})
            self.assertEqual(set(layouts), {c.seats for c in rows})
            self.assertEqual({True, False}, {c.shroud for c in rows})
            self.assertEqual(3, len({c.opponent for c in rows}))
        test = ev.scenarios(42, 0, 3, 16384, True)
        self.assertEqual(30, len({(c.map, c.own) for c in test}))
        self.assertFalse({c.seed for c in test} & {c.seed for c in self.cases})
        self.assertFalse(set(ev.TRAIN) & set(ev.UNSEEN))
        self.assertEqual(set(ev.UNSEEN), {c.map for c in test})
        self.assertEqual(Counter(c.opponent for c in test), {"uniform":10,"pgs":10,"native-brutal":10})

    def test_mutation_is_repeatable_bounded_and_cannot_inherit_ablations(self):
        for seed in range(8):
            parents = ev.population(seed, 0, 7)[1:]
            kids = ev.population(seed, 1, 5, parents, 2)
            self.assertEqual(kids, ev.population(seed, 1, 5, parents, 2))
            self.assertEqual(kids[:3], [ev.BASE, *parents[:2]])
            self.assertEqual(6, len({a.name for a in kids}))
            for child in kids:
                self.assertEqual(child, ev.policy(ev.genome(child)))
                self.assertEqual((96, 4, ()), (child.nodes, child.free, child.ablate))
        with self.assertRaises(ValueError):
            ev.population(42, 3, 4, [replace(self.arms[1], ablate=("fronts",))])
        with self.assertRaises(ValueError):
            ev.policy(dict(ev.DEFAULT, **{"economy.reserve_calm": 7000}))

    def test_local_contact_genes_reach_binary_without_zero_margins(self):
        changes = {"kiting.speed_margin_pct": 10, "kiting.range_margin_pct": 15,
                   "armor_line.pack_count": 6, "armor_line.pack_radius": 5,
                   "armor_line.support_radius": 20, "posture.rad_return_pct": 25}
        arm = ev.policy(dict(ev.DEFAULT, **changes))
        for name, value in changes.items():
            self.assertIn(f"{name}={value}", arm.flags())
            with self.assertRaises(ValueError):
                ev.policy(dict(ev.DEFAULT, **{name: 0}))
        self.assertEqual(ev.genome(arm), dict(ev.DEFAULT, **changes))

    def test_no_partial_pair_invalid_or_duplicate_can_be_selected(self):
        cases = self.cases[:1]
        rows = list(simulated(self.arms, cases))
        for broken in (rows[1:], rows + [rows[0]],
                       [dict(rows[0], outcome="invalid"), *rows[1:]],
                       [dict(rows[0], score=1.), *rows[1:]],
                       [dict(rows[0], outcome="timeout", score=.9), *rows[1:]],
                       [dict(rows[0], swap=1), *rows[1:]]):
            with self.assertRaises(ValueError):
                ev.select(self.arms, cases, broken)
        ranks, report = ev.select(self.arms, cases, rows)
        self.assertEqual(ranks[0], self.arms[1])
        self.assertEqual(report[ranks[0].name]["win_delta"], 1.)
        ties = list(simulated(self.arms, cases, "draw", "draw"))
        self.assertEqual(ev.select(self.arms, cases, ties)[0][0], ev.BASE)

    def test_only_test_can_see_blind_maps_and_test_cannot_reselect(self):
        test = ev.scenarios(42, 0, 3, 16384, True)
        rows = list(simulated(self.arms, test))
        with self.assertRaises(ValueError):
            ev.select(self.arms, test, rows)
        with self.assertRaises(ValueError):
            ev.holdout(self.arms, self.cases, rows)
        report = ev.holdout(self.arms, test, rows)
        self.assertTrue(report["recommend_retest"])
        self.assertEqual([1., 1.], report["scenario_win_interval"])
        self.assertEqual(60, report["games_per_arm"])
        self.assertEqual(40, report["unseen_planners"]["games_per_arm"])
        mixed = list(simulated(self.arms, test, "draw", "draw"))
        self.assertFalse(ev.holdout(self.arms, test, mixed)["recommend_retest"])

    def test_timeout_score_is_bounded_and_spending_is_not_a_win(self):
        def player(size):
            return {"credits":1_000_000, "stats":{"unitValue":size, "buildingValue":0,
                    "spent":1_000_000}, "objects":[]}
        rich, poor = player(94500), player(200)
        ahead = {"players":{"p1":rich,"p2":poor}}
        behind = {"players":{"p2":rich,"p1":poor}}
        score = ev.reward("timeout", [ahead])
        self.assertTrue(0 < score < .2)
        self.assertEqual(-score, ev.reward("timeout", [ahead]+[behind]*5))
        self.assertEqual(0., ev.reward("timeout", [ahead,behind]))
        self.assertEqual(-1., ev.reward("loss", [ahead]))
        with self.assertRaises(ValueError):
            ev.reward("invalid", [ahead])
        with self.assertRaises(ValueError):
            ev.reward("timeout", [])

    def test_frozen_finalist_precedes_test_and_no_outcome_is_backpropagated(self):
        from types import SimpleNamespace
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            class Fake(offline.Run):
                def block(self, name, arms, cases):
                    stage = root / name
                    stage.mkdir()
                    frozen = root / "frozen.json"
                    if name == "test":
                        assert frozen.is_file()
                        assert offline.read(frozen)["arm"]["name"] == arms[1].name
                        assert len(arms) == 2
                        return list(simulated(arms, cases, "win", "loss"))
                    assert not frozen.exists()
                    return list(simulated(arms, cases))
            a = SimpleNamespace(out=root, seed=86, size="standard", minutes=1)
            result = Fake(a, {}, "frozen").train()
            self.assertEqual((result["training_games"], result["holdout_games"]), (680,120))
            self.assertTrue(result["challenger"]["selected"])
            self.assertFalse(result["recommended"])
            self.assertEqual(-1., result["evaluation"]["delta"])

    def test_immutable_records_and_explicit_opt_in(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "freeze.json"
            offline.seal(p, dict(code="same", params=(1,2)))
            offline.seal(p, dict(params=[1,2], code="same"))
            with self.assertRaises(ValueError):
                offline.seal(p, dict(code="changed"))
        with self.assertRaises(ValueError):
            offline.parse(["run", "--pack", "."])
        self.assertEqual(800, offline.schedule("standard")["games"])
        self.assertEqual(1440, offline.schedule("large")["games"])


if __name__ == "__main__":
    unittest.main()
