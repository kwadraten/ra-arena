"""Run python -B -m unittest discover -s sparring/rust/ares/research/human -p test_control.py."""
from dataclasses import replace
import unittest

from check_control import (
    BASE, POWER, BARRACKS, GOAL, BRIDGE, JOBS, allocate, derrick,
    extension, income, relocation, walk,
)


class Control(unittest.TestCase):
    def test_C01_declared_ring(self):
        for x, y, expected in [(3, 3, True), (4, 0, False), (0, 0, False), (-5, 0, True)]:
            with self.subTest(x=x, y=y):
                self.assertEqual(replace(POWER, x=x, y=y).reaches(BASE), expected)
        self.assertFalse(replace(POWER, adjacent=-1).reaches(BASE))

    def test_C02_chain_and_cost(self):
        choices = [POWER, BARRACKS]
        expected = (17, 3100, ("NAPOWR", "NAHAND", "NAREFN"))
        for order in [choices, choices[::-1]]:
            with self.subTest(order=order):
                self.assertEqual(extension(BASE, order, GOAL, cash=3600), (expected, False))
                self.assertEqual(extension(BASE, order, GOAL, cash=3599), (None, False))

    def test_C03_nonprovider_or_shorter(self):
        for p in [replace(POWER, provider=False), replace(POWER, w=2)]:
            with self.subTest(first=p):
                self.assertEqual(extension(BASE, [p, BARRACKS], GOAL), (None, False))

    def test_C04_exit_and_destroyed_provider(self):
        choices = [POWER, BARRACKS]
        for params in [{"exits": [(9, 0)]}, {"blocked": [(13, 1)]}, {"depth": 1}]:
            with self.subTest(params=params):
                self.assertIsNone(extension(BASE, choices, GOAL, **params)[0])
        self.assertIsNone(extension(set(), choices, GOAL)[0])
        self.assertEqual(extension(BASE, choices, GOAL)[0][0], 17)

    def test_C05_budget_marks_incomplete(self):
        self.assertEqual(extension(BASE, [POWER, BARRACKS], GOAL, budget=2), (None, True))
        self.assertEqual(extension(BASE, [POWER, BARRACKS], GOAL, budget=3)[1], False)
        with self.assertRaises(ValueError):
            extension(BASE, [POWER] * 25, GOAL)

    def test_C06_return_requires_deposit(self):
        for tick, expected in [(9, 0), (10, 700), (25, 1400), (999, 7000)]:
            with self.subTest(tick=tick):
                self.assertEqual(income(tick, 0, 1), expected)
        with self.assertRaises(ValueError):
            income(9, 0, -1)

    def test_C07_C08_moves_are_conditional(self):
        args = dict(redeploy=True, mobile=False, destination=True, detour=12, pause=600)
        for change, expected in [
                ({}, 2200), ({"stock": 2}, -600), ({"queue": 20}, -1300),
                ({"destination": False}, None), ({"detour": None}, None),
                ({"redeploy": False}, None), ({"redeploy": False, "mobile": True}, 2200)]:
            with self.subTest(change=change):
                self.assertEqual(relocation(90, 8, **(args | change)), expected)

    def test_C09_C10_no_repeat_bonus(self):
        for old, count, expected in [(True, 0, 500), (False, 24, -20),
                                     (False, 25, 0), (False, 26, 20)]:
            with self.subTest(old=old, payments=count):
                self.assertEqual(derrick(old, count), expected)
        with self.assertRaises(ValueError):
            derrick(False, -1)

    def test_C11_C12_replan_when_bridge_changes(self):
        self.assertEqual(walk(BRIDGE, True), 4)
        self.assertIsNone(walk(BRIDGE, False))
        self.assertEqual(walk(("S.=.G", "....."), False), 6)
        self.assertIsNone(walk(("S.?G",), True))
        self.assertEqual(walk(BRIDGE, True), 4)
        for grid in [(), ("SG", "G."), ("S.", "G"), ("S!G",)]:
            with self.subTest(grid=grid), self.assertRaises(ValueError):
                walk(grid, True)

    def test_C13_split_versus_escort(self):
        self.assertEqual(allocate(JOBS[::-1], 0, set("AB"), set()), (700, ("deny", "protect")))
        self.assertEqual(allocate(JOBS, 1, set("AB"), set()), (600, ("escort",)))
        duplicate = replace(JOBS[2], site="mine")
        self.assertEqual(allocate((*JOBS[:2], duplicate), 0, set("AB"), set()), (600, ("escort",)))

    def test_C14_commitment_expiry_recovery(self):
        for tick, live, reserved, score in [(0, "A", "", 450), (0, "AB", "A", 250),
                                             (5, "AB", "", 0), (0, "AB", "", 700)]:
            with self.subTest(tick=tick, live=live, reserved=reserved):
                self.assertEqual(allocate(JOBS, tick, set(live), set(reserved))[0], score)
        with self.assertRaises(ValueError):
            allocate(JOBS + JOBS, 0, set("AB"), set())


if __name__ == "__main__":
    unittest.main()
