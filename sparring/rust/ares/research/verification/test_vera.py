"""The optional commander comparison must never accept the legacy proof."""
import unittest
from collections import Counter
from dataclasses import replace

from evolution import TRAIN, UNSEEN, vera_cases, scenarios
from league import verdict
from offline import schedule


class CommanderTests(unittest.TestCase):
    def test_panel(self):
        trial = vera_cases(842330, 0, 1, 60000)
        blind = vera_cases(842330, 0, 1, 60000, blind=True)
        self.assertEqual(trial, vera_cases(842330, 0, 1, 60000))
        self.assertEqual({c.map for c in trial}, set(TRAIN))
        self.assertEqual({c.map for c in blind}, set(UNSEEN))
        self.assertEqual(30, len({c.seed for c in trial + blind}))
        for panel in (trial, blind[:10], blind[10:]):
            self.assertEqual(set(range(10)), {c.own for c in panel})
            self.assertEqual(set(range(10)), {c.enemy for c in panel})
            self.assertEqual({True, False}, {c.shroud for c in panel})
            self.assertTrue(all(c.frames % 16 == 0 and c.seats[0] != c.seats[1] for c in panel))
        self.assertTrue(all(c.opponent == "native-vera" for c in trial))
        self.assertEqual(Counter(c.opponent for c in blind), {"native-brutal": 10, "native-vera": 10})
        for a, b in zip(blind[:10], blind[10:]):
            self.assertEqual(a, replace(b, opponent=a.opponent, seed=a.seed))
        self.assertIn("XMP32S8.MAP", {c.map for c in trial})
        self.assertEqual({60000}, {c.frames for c in trial + blind})
        plan = schedule("vera")
        self.assertEqual(6 * len(trial) + 4 * len(blind), plan["games"])
        self.assertEqual(plan["training"][0]["frames"], 60000)
        self.assertEqual(plan["blind_frames"], 60000)
        self.assertNotIn("training_overrides", plan)
        self.assertTrue(plan["diagnostic_only"])
        self.assertNotIn("native-vera", {c.opponent for c in scenarios(1, 0, 3, 512)})

    def test_rejects_fallback_to_team_ai_and_ambiguous_results(self):
        native = "native-vera"
        proof = dict(nonPassiveHouses=2, human=False, difficulty="vera", commandDriven=False)
        base = dict(bots=dict(p1="ares", p2=native), status="finished", winner="p1",
                    nativeBrutalVerified=False, nativeAiProof=proof)
        self.assertEqual("win", verdict(base, native))
        for patch in (dict(difficulty="hard"), dict(human=True), dict(commandDriven=True),
                      dict(nonPassiveHouses=3), dict(difficulty=None)):
            self.assertEqual("unverified", verdict(dict(base, nativeAiProof={**proof, **patch}), native))
        for patch in (dict(nativeBrutalVerified=True), dict(nativeBrutalVerified=None),
                      dict(nativeAiProof=None)):
            self.assertEqual("unverified", verdict({**base, **patch}, native))
        self.assertEqual("invalid", verdict(base, "native-brutal"))
        self.assertEqual("timeout", verdict(dict(base, status="timeout", winner=None), native))
