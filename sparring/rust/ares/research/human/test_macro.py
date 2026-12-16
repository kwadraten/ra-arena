"""Offline decision edge cases, plus an exhaustive independent production oracle."""
from dataclasses import replace
from itertools import product
from pathlib import Path
import unittest

from check_macro import Middle, Patch, Window, deposits, middle, sell, split
from check_objects import catalog, mismatches, registered


class TestCatalog(unittest.TestCase):
    def test_object_index(self):
        text = Path(__file__).with_name("OBJECTS.md").read_text(encoding="utf-8")
        rows, counts = catalog(text)
        self.assertEqual((len(rows), sum(counts.values())), (140, 140))
        for altered in (text.replace("|CAOILD|", "|CAAIRP|"), text.replace("|Y|", "|x|"),
                        text.replace("https://", "file://"), text.replace(" / ", " ")):
            with self.subTest(first=altered[:32]), self.assertRaises(ValueError):
                catalog(altered)

    def test_rule_override_conflicts(self):
        data = b"[BuildingTypes]\n1=GACNST ; duplicate original registration\n2=A\n[A]\nTechLevel=1\nCost=25"
        self.assertEqual(registered(data), {"GACNST", "A"})
        self.assertIn("A.Cost expected 26, got 25", mismatches({"A": "Cost=26"}, data))
        self.assertIn("A.Cost expected 25, got <missing or conflicting>",
                      mismatches({"A": "Cost=25"}, data + b"\nCost=26"))
        self.assertNotIn("A coverage mismatch", mismatches({"A": "Cost=25"}, data))


class TestMacro(unittest.TestCase):
    def test_M01_service(self):
        p = Patch(6, 2, 20, 500)
        for workers, expected in [(0, []), (1, [8, 16]), (2, [8, 10, 16, 18]),
                                  (4, [8, 10, 12, 14, 16, 18]), (5, [8, 10, 12, 14, 16, 18])]:
            with self.subTest(workers=workers):
                self.assertEqual(list(deposits(p, workers, 18)), expected)

    def test_M02_split_and_shortage(self):
        p, q = Patch(6, 2, 40, 500), Patch(10, 2, 40, 1000)
        for second, expected in [(q, (7500, (1, 5))), (replace(q, ready=18), (4500, (4, 0))),
                                 (replace(q, stock=1), (5500, (4, 1)))]:
            with self.subTest(second=second):
                self.assertEqual(split([p, second], 6, 24), expected)

    def test_M03_bounds_and_reopen(self):
        p = Patch(4, 2, 1, 100)
        for bad in [replace(p, trip=0), replace(p, stock=-1), replace(p, dock=0)]:
            with self.subTest(p=bad), self.assertRaises(ValueError):
                split([bad], 1, 10)
        for n, patches in [(13, [p]), (2, []), (2, [p] * 4)]:
            with self.subTest(n=n, patches=patches), self.assertRaises(ValueError):
                split(patches, n, 10)
        self.assertEqual(split([p], 2, 5), (0, (0,)))
        self.assertEqual(split([p], 2, 6), (100, (1,)))

    def test_M04_to_M06_gates(self):
        m = Middle(1500, 600, 400, 12, 8, 17, 21)
        for change, expected in [({"move": 13}, "late"), ({"support": 21}, "late"),
                                 ({"extra_income": 1000}, "stay"), ({"foundation": False}, "blocked"),
                                 ({"next_site": False}, "blocked"), ({"reachable": False}, "blocked"),
                                 ({"redeploy": False}, "blocked"),
                                 ({"redeploy": False, "mobile": True}, "compare"), ({}, "compare")]:
            with self.subTest(change=change):
                self.assertEqual(middle(replace(m, **change)), expected)
        with self.assertRaises(ValueError):
            middle(replace(m, move=-1))

    def test_M07_to_M09_sell(self):
        w = Window(0, 900, 10, 8, 31, 1500, 2, 1000, 700)
        for change, expected in [({"refund": None}, ("blocked", 0)), ({"legal": False}, ("blocked", 0)),
                                 ({"factory": False}, ("blocked", 0)), ({"retained": False}, ("blocked", 0)),
                                 ({"lost_options": 1000}, ("keep", 1)), ({"cost": 700}, ("compare", 2)),
                                 ({"credit": 1800}, ("no-window", 0)), ({"sale_delay": 13}, ("no-window", 0)),
                                 ({"queue_free": 13}, ("no-window", 0)), ({}, ("compare", 1))]:
            with self.subTest(change=change):
                self.assertEqual(sell(replace(w, **change)), expected)
        with self.assertRaises(ValueError):
            sell(replace(w, cadence=0))

    def test_sale_vs_frame_counter(self):
        def count(w, gain):
            cash, free, done = w.credit, w.queue_free, 0
            for tick in range(w.cutoff):
                if tick == w.sale_delay:
                    cash += gain
                if tick >= free and cash >= w.cost:
                    cash -= w.cost
                    free = tick + w.cadence
                    done += free + w.travel < w.cutoff
            return done

        for cash, delay, queue, deadline in product([0, 600, 900, 1800], [0, 4, 15], [0, 9], range(40)):
            w = Window(cash, 900, 8, 4, deadline, 1500, delay, 1, 0, queue_free=queue)
            with self.subTest(params=w):
                self.assertEqual(sell(w)[1], count(w, 1500) - count(w, 0))


if __name__ == "__main__":
    unittest.main()
