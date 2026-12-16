import sys
import unittest
from pathlib import Path

from check_field import compare, evaluate
from field import OILS, prepare_field
from fixtures import replace_section

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
from rules_model import parse


def frame(hp=40, mode=False, op=None):
    car = ["FV", 61, 82, 100, "repair" if mode else "", mode]
    tank = ["MTNK", 62, 82, hp, "", False]
    runners = [car, tank]
    if not mode:
        runners.append(["ENGINEER", 60, 82, 100, "", False])
    intents = []
    if op:
        dest = tank if op == "repair_vehicle" else car
        intents.append([op, *dest[:3], "ENGINEER" if op == "board" else "FV", dest[3]])
    return dict(runners=runners, intents=intents, sites={("CAOILD", x, y): [] for x, y in OILS},
                units={r[0]: 1 for r in runners})


def pair():
    live = [frame(op="board"), frame(40, True, "repair_vehicle"), frame(55, True),
            frame(100, True, "unload"), frame(100)]
    inputs = dict(fixture="field-ifv", ablate=[], sha256={"a/f.map": "x"}, seed=42)
    return (inputs, [live]), (dict(inputs, ablate=["field-repair"]), [[frame() for _ in live]])


class FieldTests(unittest.TestCase):
    def test_authoring_and_conflicts(self):
        m = dict(Waypoints={"0": "81056", "1": "54082"},
                 Structures={str(i): f"Neutral,CAOILD,256,{x},{y},0,None,0,0"
                             for i, (x, y) in enumerate(sorted(OILS))})
        result = parse(prepare_field(b"", m, "field-ifv", replace_section))[0]
        self.assertEqual(len(result["Triggers"]), 4)
        self.assertEqual(len(result["Units"]), 2)
        self.assertIn(",MTNK,100,", result["Units"]["1"])
        for diff in [dict(Triggers={"f1bb0011": "other"}), dict(Units={"2": "extra"}),
                     dict(Structures={}), dict(Waypoints={})]:
            with self.assertRaises(ValueError):
                prepare_field(b"", {**m, **diff}, "field-ifv", replace_section)

    def test_complete_observed_chain(self):
        result = compare(*pair())[0]
        self.assertTrue(result["active"]["complete"])
        self.assertFalse(result["disabled"]["complete"])
        self.assertEqual(result["end_hp_delta"], 60)
        self.assertEqual(result["active"]["returned"], 64)

    def test_mismatched_control(self):
        for n in range(3):
            x, y = pair()
            if n == 0:
                y[0]["seed"] = 1
            elif n == 1:
                y[1][0].pop()
            else:
                y[1][0][0] = frame(op="board")
            with self.assertRaises(ValueError):
                compare(x, y)

    def test_command_missing_or_return_ambiguous(self):
        for i in [0, 1, 3, 4]:
            data = pair()[0][1][0]
            if i == 4:
                data[i]["units"]["ENGINEER"] = 2
            else:
                data[i]["intents"].clear()
            self.assertFalse(evaluate(data)["complete"], i)

    def test_no_identity_or_no_oil(self):
        data = pair()[0][1][0]
        data[2]["units"]["MTNK"] = 2
        row = evaluate(data)
        self.assertIsNone(row["end_hp"])
        self.assertEqual(row["ambiguous_or_lost"], 32)
        for d in data:
            d["sites"] = {}
        with self.assertRaises(ValueError):
            evaluate(data)


if __name__ == "__main__":
    unittest.main()
