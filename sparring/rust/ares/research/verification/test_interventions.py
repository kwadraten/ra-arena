import copy
import sys
import unittest
from pathlib import Path

from fixtures import replace_section, prepare, REPAIRS, VEHICLES
from interventions import compare, follow, repair, fingerprint

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))


def frame(*, position=None, hp=None, engineer=0, send=False):
    key = ("GACNST", 62, 81)
    sites = {} if hp is None else {key: [*key, hp]}
    if position:
        sites[position] = [*position, 100]
    return dict(sites=sites, vehicles=[], build=[], queues=[], delivered=0,
                units=dict(SENGINEER=engineer),
                intents=[["engineer_repair", *key, "SENGINEER", hp]] if send else [])


def pair():
    inputs = dict(ablate=[], fixture="repair-yard", tasks=[["map", 6, 0, "native-easy", 42]],
                  shroud=True, sha256={"a/fixture.map": "abc"})
    control = dict(inputs, ablate=["emergency"], sha256={"b/fixture.map": "abc"})
    start = frame(engineer=1)
    return ((inputs, [[start, frame(hp=35, engineer=1, send=True), frame(hp=0, engineer=1),
                       frame(hp=100), frame(hp=60)]]),
            (control, [[start, frame(hp=35, engineer=1), frame(hp=0, engineer=1), frame(), frame()]]))


def chain():
    logs = [frame() for _ in range(11)]
    logs[1]["units"]["SMCV"] = 1
    logs[1]["vehicles"] = [["SMCV", 5, 6, "NACNST", 4, 5, True]]
    for row in logs[2:]:
        row["sites"][("NACNST", 4, 5)] = []
    for i, code in [(2, "NAHAND"), (5, "NAWEAP")]:
        logs[i]["build"].append(["produce", code, None, None])
        logs[i+1]["build"].append(["place", code, i, 8])
        for row in logs[i+2:]:
            row["sites"][(code, i, 8)] = []
    logs[7]["build"].append(["produce", "HTNK", None, None])
    logs[8]["queues"].append(["vehicle", "HTNK", 30, "building"])
    logs[10]["units"]["HTNK"] = 1
    logs[10]["delivered"] = 1
    return logs


class Interventions(unittest.TestCase):
    def test_sections_are_unique_and_keep_map_objects(self):
        sample = b"[Waypoints]\r\n0=81056\r\n1=52063\r\n[Structures]\r\n0=Neutral,CAOILD\r\n[Digest]\r\n1=abc"
        for name, target in {**REPAIRS, **VEHICLES}.items():
            data = prepare(sample, b"", "PCOFDUNE.MAP", name)
            self.assertIn(b"0=Neutral,CAOILD", data, name)
            self.assertNotIn(b"[Digest]", data, name)
            if name == "repair-yard":
                self.assertIn(b"<human player>,AMCV", data)
            else:
                self.assertIn(target.encode(), data)
        with self.assertRaises(ValueError):
            replace_section(b"[a]\n0=x\n[A]\n1=y\n", "A", {})
        with self.assertRaises(ValueError):
            prepare(sample, b"", "WRONG.MAP", "crate-soviet")

    def test_zero_percent_is_a_live_bucket(self):
        result = compare(*pair())[0]
        self.assertEqual(result["active"]["recovery"], 48)
        self.assertEqual(result["disabled"]["disappeared"], 48)
        self.assertIs(result["saved_at_end"], True)
        self.assertIsNone(result["hp_delta"])

    def test_replacement_or_missing_engineer_does_not_prove_rescue(self):
        for i, value in [(2, frame()), (3, frame(hp=100, engineer=1)), (3, frame(hp=85)),
                         (1, frame(hp=35, engineer=1))]:
            live, _ = pair()
            rows = live[1][0]
            rows[i] = value
            self.assertIsNone(repair(rows, "repair-yard")["recovery"])
        with self.assertRaises(ValueError):
            repair([frame(engineer=1)], "repair-yard")

    def test_refuses_unpaired_treatments(self):
        for key, value in [("ablate", []), ("shroud", False), ("tasks", [["map", 6, 0, "native-easy", 43]]),
                           ("sha256", {"a/fixture.map": "def"})]:
            live, ctrl = pair()
            ctrl[0][key] = value
            with self.assertRaises(ValueError, msg=key):
                compare(live, ctrl)
        with self.assertRaises(ValueError):
            fingerprint(dict(ablate=[], sha256={"a/x": "1", "b/X": "1"}))

    def test_exact_deploy_and_delivery_chain(self):
        result = follow(chain(), "SMCV")
        self.assertEqual(result["exact_deployments"], [(16, 32, 4, 5)])
        self.assertEqual(result["construction"], [["NAHAND", 32, 48, 64], ["NAWEAP", 80, 96, 112]])
        self.assertEqual(result["delivered"], ["HTNK", 112, 160])

    def test_require_every_step_and_no_earlier_captured_yard(self):
        for k, field in [(1, "vehicles"), (2, "build"), (3, "build"), (5, "build"), (6, "build"),
                         (7, "build"), (8, "queues"), (10, "units"), (10, "delivered")]:
            logs = chain()
            logs[k][field] = type(logs[k][field])()
            self.assertIsNone(follow(logs, "SMCV")["delivered"], (k, field))
        original = chain()
        logs = copy.deepcopy(original)
        logs[1]["sites"][("NACNST", 75, 115)] = []
        self.assertFalse(follow(logs, "SMCV")["initial_yard_linked"])
        logs = copy.deepcopy(original)
        logs[1]["vehicles"][0][4] += 1
        self.assertFalse(follow(logs, "SMCV")["initial_yard_linked"])
        logs[0]["units"]["SMCV"] = 1
        with self.assertRaises(ValueError):
            follow(logs, "SMCV")
