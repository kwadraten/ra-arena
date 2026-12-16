"""python -B -m unittest test_opponent"""
import json
import unittest

from check_opponent import RULES, Route, TTL, main


class PublicHypotheses(unittest.TestCase):
    def test_every_hypothesis_needs_distinct_support_and_can_be_refuted(self):
        for key, (required, contrary) in RULES.items():
            for opposite in contrary:
                with self.subTest(key=key, opposite=opposite):
                    route=Route()
                    route.observe(0)
                    for n,event in enumerate(required,1):
                        r=route.observe(16*n,[event],True,True)
                        self.assertEqual(key in r["active"],n==len(required))
                    r=route.observe((n+1)*16,[opposite,*required],True,True)
                    self.assertIn(key,r["contradicted"])
                    self.assertNotIn(key,r["active"])
                    self.assertNotIn(key,route.observe((n+2)*16,[required[0]],True,True)["active"])

    def test_same_frame_and_duplicates_do_not_make_a_style(self):
        r=Route()
        self.assertFalse(r.observe(0,["leader_waits","rear_closing"])["active"])
        self.assertFalse(r.observe(16,[])["active"])
        r=Route()
        for f in range(0,400,16):
            self.assertFalse(r.observe(f,["new_wave","new_wave"])["active"])

    def test_coverage_is_not_an_enemy_and_expiry_is_not_a_contradiction(self):
        r=Route()
        r.observe(0,["new_wave"])
        self.assertEqual(r.observe(16,["rear_closing"])["raised"],["O1"])
        for f,covered,long in [(32,False,True),(48,True,False),(96,True,True)]:
            result=r.observe(f,["route_quiet"],covered,long)
            self.assertIn("O1",result["active"])
        self.assertEqual(r.observe(TTL)["expired"],["O1"])

    def test_multiple_explanations_and_competing_expansion(self):
        r=Route()
        r.observe(0,["new_wave","leader_waits"])
        self.assertEqual(r.observe(16,["rear_closing"])["raised"],["O1","O2"])
        r=Route()
        r.observe(0,["outward_build","rebuild_at_exit"])
        result=r.observe(16,["mine_roundtrip","old_site_empty"])
        self.assertFalse(result["active"])
        result=r.observe(32,["old_site_empty"],True,True)
        self.assertEqual(result["raised"],["O10"])
        self.assertIn("O5",result["contradicted"])
        self.assertNotIn("O5",r.observe(48,["both_bases"])["active"])

    def test_separate_routes_and_forbidden_inputs(self):
        row=dict(route=0,frame=0,events=["new_wave"],covered=False,horizon_met=False)
        records=[row,dict(row,frame=16,route=1,events=["rear_closing"])]
        self.assertFalse(list(main(map(json.dumps,records)))[-1]["active"])
        for patch in [dict(route=-1),dict(events=["enemy_cash"]),dict(opponent_file="x"),
                      dict(frame=1),dict(covered=1),dict(frame=True)]:
            with self.assertRaises(ValueError):
                list(main([json.dumps(dict(row,**patch))]))
        with self.assertRaises(ValueError):
            list(main([json.dumps(row)]*2))
