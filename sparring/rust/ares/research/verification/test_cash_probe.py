import unittest
from cash_probe import order, summarize


class ProbeTests(unittest.TestCase):
    def test_no_duplicate_builds_and_exact_delay(self):
        prod = {"kind":"produce", "type":"GAREFN"}
        v = dict(actions=[prod], buildings=[{"type":"GAPOWR"}], frame=544)
        self.assertEqual(order(v,0,480,None),(None,544))
        v["frame"] += 480
        self.assertEqual(order(v,0,480,544),(prod,544))
        v["production"] = [{"category":"building"}]
        self.assertEqual(order(v,0,480,544),(None,544))
        v["actions"] = [{"kind":"place"}]
        self.assertEqual(order(v,0,480,544)[0]["kind"],"place")
        v["buildings"].append({"type":"GAREFN"})
        self.assertIsNone(order(v,0,480,544)[0])

    def test_income_requires_a_positive_observed_delta(self):
        rows = [dict(frame=16*i,credits=c,offer="0",order="produce",product="GAREFN",
                     refinery="5,5" if i else "",miner=i>0) for i,c in enumerate([100,60,60,80])]
        self.assertEqual(summarize(rows,0)["paid"],40)
        self.assertEqual(summarize(rows,0)["income"],[(48,20)])
        with self.assertRaises(ValueError):
            summarize(rows[:3],0)
