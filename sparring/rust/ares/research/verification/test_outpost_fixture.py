import unittest

from check_outpost import compare, crossed, parse
from fixtures import replace_section
from outpost_fixture import OUTPOSTS, DISARM, prepare_outpost


class OutpostTests(unittest.TestCase):
    def test_transfers_and_isolation_scope(self):
        m = dict(Waypoints={"0":"81056","1":"54082"})
        for kind, enemies in OUTPOSTS.items():
            result = parse(prepare_outpost(b"", m, kind, replace_section))[0]
            self.assertEqual(len(result["Infantry"]), len(enemies))
            self.assertEqual(len(result["Actions"]), len(enemies)+1)
            self.assertEqual(len(result["Units"]), 1)
            self.assertIn(",4475,", result["Actions"]["f1dd0011"])
            if kind.startswith("outpost-unarmed"):
                self.assertTrue(all(set(result[k].values()) == {"none"} for k in DISARM))
            else:
                self.assertNotIn("HARV",result)
        for change in [dict(Triggers={"f1dd0011":"x"}), dict(HARV={"primary":"x"}),
                       dict(Units={"1":"x"}), dict(Waypoints={})]:
            with self.assertRaises(ValueError):
                prepare_outpost(b"",{**m,**change},"outpost-one",replace_section)

    def test_arrival_does_not_imply_a_loss(self):
        move = ["HARV", 34,72, "E1",36,72]
        rows = [dict(harvest=[["HARV",x,72,100,0,2]], guards=[["E1",36,72,100]])
                for x in [34,35,36,36,36]]
        enemy = [dict(units={"E1":2}) for _ in rows]
        rows[-1]["guards"].clear()
        x = crossed(rows,enemy,0,move)
        self.assertEqual(x["arrival"],32)
        self.assertIsNone(x["paired_loss"])
        enemy[-1]["units"]["E1"] = 1
        y = crossed(rows,enemy,0,move)
        self.assertEqual((y["paired_loss"],y["previous_hp"]),(64,100))
        rows[0]["guards"].clear()
        with self.assertRaises(ValueError):
            crossed(rows,enemy,0,move)

    def test_reject_unmatched_control(self):
        a = dict(ablate=[],sha256={"fixture":"a"})
        b = dict(a,ablate=["outpost"])
        logs = [dict(last=256)]
        self.assertEqual(len(compare((a,logs),(b,logs))),1)
        with self.assertRaises(ValueError):
            compare((a,logs),(b,[dict(last=128)]))
        with self.assertRaises(ValueError):
            compare((a,logs),(dict(b,ablate=["expansion"]),logs))


if __name__=="__main__":
    unittest.main()
