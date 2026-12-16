from pathlib import Path
import sys
import unittest

from breach_fixture import BREACHES, DEFENSE, GROUP, prepare_breach
from check_breach import KEYS, compare, report
from fixtures import replace_section

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
from rules_model import parse


def sample():
    attack = [dict(units={"MTNK": 3}, intents=[], contacts=set(KEYS),
                   runners=[["MTNK", x, y, 100] for x,y in GROUP[:3]]) for _ in range(6)]
    defense = [dict(units={"SENGINEER": 1}, intents=[],
                    sites={k:[*k,hp] for k,hp in zip(KEYS,[40,50,100])}) for _ in attack]
    attack[1]["intents"] = [["attack", *KEYS[0], "MTNK",35]]
    defense[2]["intents"] = [["engineer_repair", *KEYS[0], "SENGINEER",40]]
    for row in defense[4:]:
        row["sites"][DEFENSE] = [*DEFENSE, 100]
        row["sites"][KEYS[0]][3] = 100
        row["units"].clear()
    return attack, defense


class BreachTests(unittest.TestCase):
    def test_manifest_and_trigger_collision(self):
        m = dict(Waypoints={"0":"81056", "1":"54082"})
        for key, (n, fort, engineer) in BREACHES.items():
            result = parse(prepare_breach(b"",m,key,replace_section))[0]
            self.assertEqual(len(result["Units"]),n)
            self.assertEqual(len(result["Structures"]),3)
            self.assertEqual(len(result["Triggers"]),3+fort+engineer)
            self.assertEqual("24" in result["Waypoints"],fort)
        for diff in [dict(Waypoints={}),dict(Units={"1":"a"}),dict(Actions={"f1cc0011":"a"})]:
            with self.assertRaises(ValueError):
                prepare_breach(b"",{**m,**diff},"breach-one",replace_section)

    def test_repair_evidence_needs_command_gain_and_engineer_loss(self):
        attack, defense = sample()
        result=report(attack,defense,"breach-both")
        self.assertEqual(result["first_attack"],{"NAWEAP":16})
        self.assertEqual(result["repair_evidence"],[["NAWEAP",32,64]])
        for row in defense:
            row["units"]["SENGINEER"] = 1
        self.assertFalse(report(attack,defense,"breach-both")["repair_evidence"])

    def test_missing_target_and_mismatched_fixture_rejected(self):
        attack, defense = sample()
        with self.assertRaises(ValueError):
            report(attack,defense,"breach-three")
        attack[1]["contacts"].clear()
        with self.assertRaises(ValueError):
            report(attack,defense,"breach-both")

    def test_proposals_and_zero_bucket_are_not_kills_or_deliveries(self):
        attack, defense = sample()
        plan = dict(first=KEYS[0], sites=[[k,100] for k in KEYS], eta=16, actors=[2,3])
        attack[1]["plans"] = [plan]
        attack[1]["attacks"] = [["MTNK",40,76,*KEYS[0],35]]
        attack[1]["front_units"] = [[2,"MTNK",40,76,100,"Rally"]]
        for row in defense[1:4]:
            row["queues"] = [["vehicle","HTNK",11,"building",0]]
        defense[3]["sites"][KEYS[0]][3] = 0
        for row in defense[4:]:
            del row["sites"][KEYS[0]]
        r = report(attack,defense,"breach-both")
        self.assertEqual(r["first_plan"], {"NAWEAP":[16,16,2]})
        self.assertEqual(r["opening_roles"], {"Rally":1})
        self.assertEqual(r["opening_submitted"], {"NAWEAP":1})
        self.assertEqual(r["first_absence"], {"NAWEAP":64})
        self.assertEqual(r["repair_requests"], [["NAWEAP",32]])
        self.assertFalse(r["repair_evidence"])
        steps = {s["frame"]: s for s in r["samples"]}
        self.assertEqual(steps[48]["vehicle"],["HTNK",11,"building"])
        self.assertIsNone(steps[64]["vehicle"])
        self.assertEqual(steps[64]["htnk"],0)

    def test_matched_binary_and_interval_required(self):
        inputs=dict(ablate=[],sha256={"file":"hash"})
        result=dict(frame=944)
        x=(inputs,[result])
        y=(dict(inputs,ablate=["breach"]),[dict(result)])
        self.assertEqual(len(compare(x,y)),1)
        y[1][0]["frame"]=928
        with self.assertRaises(ValueError):
            compare(x,y)
        y[1][0]["frame"]=944
        y[0]["sha256"]={"file":"diff"}
        with self.assertRaises(ValueError):
            compare(x,y)


if __name__ == "__main__":
    unittest.main()
