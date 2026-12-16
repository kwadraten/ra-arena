"""python -B -m unittest test_air_fixture"""
import json
import unittest

from air_fixture import AIR_FIXTURES, MIXES, prepare_air
from check_air import audit, compare, review
from fixtures import replace_section


def scene():
    return dict(Waypoints={"0": "81056", "1": "54082"},
                Structures={"0": "Neutral,CAOILD,256,56,67,0,None",
                            "1": "Neutral,CAMORR08,256,64,77,0,None"})


def sample():
    rows, details = [], []
    for i in range(3):
        f = i * 16
        wings = [["BEAG", 60, 79, 100], ["BEAG", 59, 79, 100]]
        if i == 2:
            wings = [["BEAG", 66, 79, 80]]
        assets = [["GAAIRC", 60, 80, 100]]
        threats = [["NASAM", 69, 78, 100, "red"], ["GAPOWR", 68, 82, 90, "red"]]
        sites = [x[:4] for x in threats] + [["GAWEAP", 72, 76, 100]]
        orders = "attack- attack-" if i == 1 else ""
        attacks = [["attack", "GAWEAP", 72, 76, "BEAG", 100],
                   ["attack", "NASAM", 69, 78, "HTNK", 100]] if i == 1 else []
        ledger = dict(schema=1, balance=1000, assets=assets, wings=wings, threats=threats,
                      sites=sites, units={"BEAG": len(wings), "HTNK": 3}, intents=attacks)
        rows.append(f"{f}\t1000\t\t\t{orders}\t1\t3\t10\t\t0")
        details.append(json.dumps(dict(frame=f, ledger=ledger, skills=["wing_protected"])))
    return rows, details


class Air(unittest.TestCase):
    def test_authored_interventions(self):
        for name in AIR_FIXTURES:
            m = scene()
            data = prepare_air(b"", m, name, replace_section)
            self.assertEqual(m, scene())
            self.assertEqual(data.count(b",BEAG,"), 2)
            if name in MIXES:
                self.assertIn(b"Computer,HTNK,256,69,76", data)
                n = {"air-mix": 2, "air-mirage": 3, "air-prism": 0}[name]
                self.assertEqual(data.count(b",MGTK,"), n)
                self.assertEqual(data.count(b",SREF,"), 3 - n)
            else:
                self.assertEqual(data.count(b",HTNK,"), 3)
            self.assertEqual(b",HTK," in data, name == "air-mobile")
            self.assertEqual(b",NASAM," in data, name != "air-clear")
            self.assertEqual(b"[NASAM]" in data, name == "air-passive")
            plants = {"air-redundant": 3, "air-dark": 1}.get(name, 2)
            self.assertEqual(data.count(b",GAPOWR,"), plants)
            self.assertEqual(data.count(b",4475,"), 2)
            self.assertEqual(data.count(b",4476,"), plants + int(name != "air-clear"))

    def test_reject_conflicts(self):
        for delta in (dict(Units={"0": "x"}), dict(Actions={"f1dd0001": "x"}),
                      dict(NASAM={"Power": "0"}), dict(Waypoints={}),
                      dict(Structures={"0": "Neutral,CAMORR08,256,63,77,0,None"})):
            with self.assertRaises(ValueError):
                prepare_air(b"", dict(scene(), **delta), "air-clear", replace_section)

    def test_claims_orders_and_physical_motion_are_distinct(self):
        r = audit("air-powered", *sample(), 3)
        self.assertEqual(r["claims"]["wing_protected"], 3)
        self.assertEqual(r["first"]["BEAG->GAWEAP"], 16)
        self.assertEqual(r["first"]["away_from_pad"], 32)
        self.assertEqual(r["first"]["wing_hurt"], 32)
        self.assertEqual(r["last_wings"], 1)
        self.assertEqual(r["commands"]["ground_vs_public_threat"], 1)
        self.assertEqual(r["commands"]["air_with_sam_visible"], 1)
        self.assertNotIn("deficit", r)

    def test_reject_bad_setup_or_disconnected_attack(self):
        for name in ("air-dark", "air-clear", "air-mobile", "air-redundant"):
            with self.assertRaises(ValueError):
                audit(name, *sample(), 3)
        rows, details = sample()
        rows[1] = rows[1].replace("attack-", "")
        with self.assertRaises(ValueError):
            audit("air-powered", rows, details, 3)
        with self.assertRaises(ValueError):
            audit("air-powered", *sample(), 4)

    def test_offline_supply_is_sampled_even_if_sam_present(self):
        d = dict(p1=dict(objects=[], stats=dict(unitsLost=1)),
                 p2=dict(objects=[["NASAM", 69, 78, 100]], power=[47, 75]))
        rows = [json.dumps(dict(frame=f, players=d)) for f in (0, 480)]
        self.assertTrue(review(rows, 480)[-1]["deficit"])
        for raw in ([], rows[1:], rows[:1], rows * 2):
            with self.assertRaises(ValueError):
                review(raw, 480)

    def test_full_vs_one_ablation(self):
        a, b, c = (dict(disabled=v) for v in ([], ["air-cover"], ["air-priority"]))
        self.assertEqual(compare(1, b, 1, a), [a, b])
        for k, v in ((None, a), (2, a), (1, c)):
            with self.assertRaises(ValueError):
                compare(1, b, k, v)
