"""Series scoring uses judge forfeits and separately verified engine endings."""

# SPDX-License-Identifier: GPL-3.0-only
import unittest

from duel import judge_result


class JudgeVerdicts(unittest.TestCase):
    at_limit = dict(status="timeout", frames=[320, 320], stateHash="abc", timingFault=None,
                    faults=None, winner=None)
    over_cpu = dict(at_limit, status="forfeit", frames=[80, 80], stateHash=None,
                    faults={"p1": "cpu_limit"}, winner="p2")

    def test_normal_endings_go_to_replay_check(self):
        for status in ("finished", "timeout", "draw"):
            self.assertEqual(judge_result(dict(self.at_limit, status=status), 320), status)

    def test_forfeit_stays_in_the_series(self):
        self.assertEqual(judge_result(self.over_cpu, 320), "forfeit")
        other = dict(self.over_cpu, faults={"p2": "cpu_limit"}, winner="p1")
        self.assertEqual(judge_result(other, 320), "forfeit")
        both = dict(self.over_cpu, faults={"p1": "cpu_limit", "p2": "cpu_limit"}, winner=None)
        self.assertEqual(judge_result(both, 320), "forfeit")

    def test_invalid_platform_and_incomplete_games_are_not_scored(self):
        for row in (
            dict(self.at_limit, timingFault="match_wall"),
            dict(self.at_limit, stateHash=None),
            dict(self.at_limit, frames=[100, 100]),
            dict(self.at_limit, frames=[320, 319]),
            dict(self.over_cpu, timingFault="platform_stall"),
            dict(self.over_cpu, status="invalid"),
            dict(self.over_cpu, winner="p1"),
            dict(self.over_cpu, faults={"p1": "cpu_limit", "p2": "crashed"}),
        ):
            with self.subTest(row=row), self.assertRaises(ValueError):
                judge_result(row, 320)
