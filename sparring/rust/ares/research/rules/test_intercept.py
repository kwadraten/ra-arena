import unittest
from intercept import (Shooter,approach,catch_time,completion,diversion,finish_contact,
                       intercept_window,retaliate)


class InterceptTests(unittest.TestCase):
    def test_distance_and_layer(self):
        facts = dict(same_cell=True,same_layer=True)
        self.assertTrue(finish_contact(True,127,0,**facts))
        self.assertFalse(finish_contact(True,128,0,**facts))
        self.assertFalse(finish_contact(True,100,100,**facts))
        self.assertFalse(finish_contact(True,0,0,same_cell=True,same_layer=False))
        self.assertFalse(finish_contact(True,0,0,falling=True,**facts))

    def test_computer_only_regular_arm(self):
        facts = dict(controlled_by_human=True,nav_com=False,crusher=True,crush=460,flags=7,
                     omni=False,is_human=True,passive=False,has_target=True,no_move=False,
                     crushable=True,ability=False,difficulty=0,iq=5,iq_auto_crush=2,disguised=False)
        self.assertFalse(approach(facts,200))
        self.assertTrue(approach(facts|dict(omni=True),200))
        facts.update(controlled_by_human=False,is_human=False)
        self.assertFalse(approach(facts,460))
        self.assertTrue(retaliate(facts,460))
        self.assertFalse(retaliate(facts|dict(difficulty=2),460))

    def test_intercept_disappears_if_slow(self):
        self.assertEqual(catch_time(512,17,10),76)
        self.assertIsNone(catch_time(512,17,10,fraction=.5))
        self.assertEqual(catch_time(512,17,10,turn_frames=12),105)
        self.assertIsNone(intercept_window([],0))
        rows = [("a",25,None),("b",31,16),("c",32,16)]
        self.assertEqual(intercept_window(rows,0,reserve=16),("c",32))
        self.assertIsNone(intercept_window(rows,20,reserve=16))

    def test_threshold_and_deadline(self):
        group = [Shooter(0,60,50)]*5
        def value(hp,deadline):
            return diversion(group,hp,0,75,deadline=deadline,prize=200,
                             loss=45,delay_price=2,base_risk=15,success=.7)
        self.assertAlmostEqual(value(200,120)["net"],80)
        self.assertAlmostEqual(value(201,120)["net"],-40)
        self.assertIsNone(value(201,50))
        self.assertEqual(completion([Shooter(0,60,50),Shooter(20,60,100)],100),20)
        self.assertRaises(ValueError,completion,[Shooter(0,0,1)],1)
