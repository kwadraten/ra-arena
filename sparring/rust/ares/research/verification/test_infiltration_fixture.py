import json
import unittest

from check_infiltration import audit, compare
from fixtures import replace_section
from infiltration_fixture import INFILTRATION, prepare_infiltration


def scene():
    return dict(Waypoints={"0": "81056", "1": "54082"},
                Structures={"0": "Neutral,CAOILD,256,56,67,0,None"})


def sample(name="spy-cash", issued=True, x=62, missing=True, gain=900):
    rows, diags = [], []
    for i in range(3):
        frame = 16 * i
        cash = 5000 if i != 2 else 5000 + gain
        kinds = ["disguise-", "infiltrate-" if issued else "", ""][i]
        intents = [["infiltrate", INFILTRATION[name], 62, 81, "SPY", 100]] if i == 1 and issued else []
        spies = [] if missing and i == 2 else [["SPY", x if i else 60, 82, 100, "", False]]
        l = dict(schema=1, balance=cash, runners=spies, intents=intents,
                 units={"SPY": len(spies), "E1": 0 if name == "spy-solo" else 2})
        rows.append(f"{frame}\t{cash}\t\t\t{kinds}\t1\t1\t10\t\t0")
        diags.append(json.dumps(dict(frame=frame, ledger=l, skills=["cell_cash_coincidence"])))
    return rows, diags


class Infiltration(unittest.TestCase):
    def test_authored_squad_and_second_owner(self):
        for fixture in INFILTRATION:
            m = scene()
            result = prepare_infiltration(b"", m, fixture, replace_section)
            self.assertIn(b"1,14,0,4476,", result)
            self.assertIn(b"<human player>,SPY,256,60,82", result)
            self.assertEqual(result.count(b"<human player>,E1,"), 0 if fixture == "spy-solo" else 2)
            self.assertEqual(b"Computer,DOG," in result, fixture == "spy-dog")
            self.assertNotIn(b"[SPY]", result)
            self.assertEqual(m, scene())

    def test_reject_conflicting_map(self):
        for change in [dict(Waypoints={}), dict(Infantry={"0": "x"}), dict(SPY={"Cost": "0"}),
                       dict(Actions={"f1cc0001": "x"}), dict(Structures={"0": "Neutral,F,0,62,81,0,None"})]:
            with self.assertRaises(ValueError):
                prepare_infiltration(b"", dict(scene(), **change), "spy-cash", replace_section)

    def test_order_and_net_change_both_required(self):
        for kw, outcome in [({}, "cash_coincidence"), (dict(issued=False), "missing"),
                            (dict(missing=False), "ordered"), (dict(gain=0), "near_exit"),
                            (dict(x=48), "missing")]:
            self.assertEqual(audit("spy-cash", *sample(**kw), 3)["evidence"], outcome)

    def test_no_credit_for_tech_or_power(self):
        for fixture in ("spy-tech", "spy-power"):
            r = audit(fixture, *sample(fixture), 3)
            self.assertEqual(r["evidence"], "near_exit")

    def test_ignore_false_claims_and_reject_partial(self):
        with self.assertRaises(ValueError):
            audit("spy-dog", *sample(), 4)
        with self.assertRaises(ValueError):
            audit("spy-solo", *sample(), 3)
        rows, diags = sample()
        rows[1] = rows[1].replace("infiltrate-", "")
        with self.assertRaises(ValueError):
            audit("spy-cash", rows, diags, 3)

    def test_pair_gate(self):
        a, b = dict(ablated=False), dict(ablated=True)
        self.assertEqual(compare(1, b, 1, a), [a, b])
        for key, other in [(None, b), (2, b), (1, a)]:
            with self.assertRaises(ValueError):
                compare(1, a, key, other)
