"""Survival and adjudication counterexamples, no retail data required."""
import unittest
from survival import evidence,engine_done,extension_defeat,judge,retail_defeat,stock


class Gate(unittest.TestCase):
    def test_sale_and_repack_counters_are_not_cash_or_sight(self):
        self.assertFalse(retail_defeat(dict(buildings=1)))
        self.assertTrue(retail_defeat(dict(buildings=0,active_infantry=4)))
        self.assertFalse(retail_defeat(dict(short_game=False,active_infantry=1)))
        self.assertTrue(retail_defeat(dict(short_game=False,active_infantry=0)))
        # Tracking without active vehicle, e.g. the retained constructor.
        held=dict(base_units={"1":1})
        self.assertFalse(retail_defeat(held))
        self.assertTrue(retail_defeat(held|{"short_game":False}))
        self.assertFalse(retail_defeat(held|{"short_game":False,"active_units":1}))
        self.assertFalse(retail_defeat(dict(frame=0)))
        self.assertFalse(retail_defeat(dict(passive=True)))
        self.assertTrue(retail_defeat(dict(short_game=False,active_units=-1,active_infantry=1)))
        self.assertFalse(retail_defeat(dict(short_game=False,active_units=-1)))

    def test_fourth_slot_does_not_count_in_stock(self):
        self.assertTrue(retail_defeat(dict(base_units={"3":1})))
        self.assertFalse(extension_defeat(dict(base_indices=[1,2,3,4],capacity=5,
            counts={"4":1},keep_alive_count=0,short_game=True)))

    def test_building_like_vehicle_and_tech_structures(self):
        rules={"VehicleTypes":{"0":"BASE","1":"HARV"},"BuildingTypes":
            dict(enumerate(["TINY","YARD","MINE","OIL","WALL","X"])),
            "General":{"baseunit":"BASE,ONE,TWO,OTHER"},"AI":{"buildrefinery":"A,B,MINE"},
            "TINY":{"undeploysinto":"BASE"},"YARD":{"undeploysinto":"BASE"},
            "HARV":{"resourcegatherer":"yes"},"MINE":{"undeploysinto":"HARV"},
            "OIL":{"capturable":"yes","insignificant":"yes"},
            "WALL":{"dontscore":"true"},"X":{"capturable":"yes"}}
        art={k:{"foundation":v} for k,v in [("TINY","1x1"),("YARD","4x4"),("MINE","2x2")]}
        data=stock(rules,art)
        self.assertEqual(data["eligible"],2)
        self.assertEqual(data["base_slots"],["BASE","ONE","TWO"])
        by=data["special"]
        self.assertTrue(by["YARD"]["short"])
        self.assertFalse(by["TINY"]["short"])
        self.assertTrue(by["MINE"]["long"])
        self.assertFalse(by["MINE"]["short"])
        self.assertTrue(retail_defeat(dict(active_yarefn=1)))
        self.assertFalse(retail_defeat(dict(active_yarefn=1,short_game=False)))
        with self.assertRaisesRegex(ValueError,"unknown undeploy"):
            stock(rules,{})

    def test_contacts_do_not_replace_roster(self):
        self.assertEqual(evidence(None,False),"unknown")
        self.assertEqual(evidence(None,True),"observed_support")
        self.assertEqual(evidence("defeated",True),"defeated")
        self.assertEqual(evidence("alive",False),"alive")


class End(unittest.TestCase):
    def test_alliance_is_bidirectional_and_not_transitive(self):
        edges={(1,2),(2,1),(2,3),(3,2)}
        self.assertFalse(engine_done([1,2,3],edges,True))
        self.assertTrue(engine_done([1,2],edges,True))
        self.assertFalse(engine_done([1,2],{(1,2)},True))
        self.assertTrue(engine_done([1,2],set(),False))
        self.assertFalse(engine_done([1,2],set(),False,ai_only=True))

    def test_team_survivors_and_timeout(self):
        teams={0:1,1:1,2:2,3:2}
        self.assertIsNone(judge(teams,{3},set(),set()))
        self.assertEqual(judge(teams,{2,3},set(),{0}),("finished",[0,1]))
        self.assertEqual(judge(teams,{1,2,3},set(),{0,1}),("finished",[0]))
        ffa={k:None for k in teams}
        self.assertEqual(judge(ffa,{2,3},set(),set(),timeout=True),("timeout",[]))
        self.assertEqual(judge(ffa,{2,3},set(),{1},terminal=True),("finished",[1]))
        self.assertEqual(judge(ffa,set(ffa),set(),set(),terminal=True),("finished",[]))


if __name__=="__main__":
    unittest.main()
