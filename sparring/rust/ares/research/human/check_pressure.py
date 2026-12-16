"""Minimal anti-harassment branches. Optional stock data audit, no matches."""
from argparse import ArgumentParser
from pathlib import Path
import sys
import unittest

from check_hypotheses import read
from check_openings import check_plan

PLANS = {
    "U": "GAPOWR GAPILE ADOG GAREFN GAPILL GAWEAP MTNK FV AMRADR",
    "F": "GAPOWR GAPILE ADOG GAREFN GAPILL GAWEAP MTNK FV GAAIRC",
    "S": "NAPOWR NAHAND DOG NAREFN NALASR NAWEAP HTNK HTK",
    "Y": "YAPOWR YABRCK INIT INIT YAREFN YAWEAP YTNK LTNK",
}


def choose(nation, *, guarded, lines, safety, arrival, cash, due, entry):
    if nation not in PLANS or min(lines, safety, arrival, cash, due) < 0:
        raise ValueError("bad state")
    if entry and not guarded:
        return "cover-door"
    if not lines or arrival >= safety or cash < due:
        return "hold"
    if lines >= 2:
        return "mobile"
    return {"U": "air-command", "F": "test-power", "S": "radar-option", "Y": "sensor-option"}[nation]


class Cases(unittest.TestCase):
    def test_branch(self):
        opts = dict(guarded=True, lines=1, safety=10, arrival=9, cash=600, due=600, entry=True)
        for k in PLANS:
            self.assertEqual(choose(k, **(opts | dict(lines=2))), "mobile")
            self.assertEqual(choose(k, **(opts | dict(guarded=False))), "cover-door")
            self.assertEqual(choose(k, **(opts | dict(arrival=10))), "hold")
            self.assertEqual(choose(k, **(opts | dict(cash=599))), "hold")
        self.assertEqual(choose("F", **opts), "test-power")
        with self.assertRaises(ValueError):
            choose("bad", **opts)


if __name__ == "__main__":
    p = ArgumentParser(description=__doc__)
    p.add_argument("--rules", type=Path)
    a = p.parse_args()
    if a.rules:
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
        import atlas
        rules = atlas.parse(read(a.rules))[0]
        for nation, plan in PLANS.items():
            print(nation, check_plan(rules, nation, plan))
    else:
        print("SKIP optional INI checks without --rules")
    unittest.main(argv=[sys.argv[0]])
