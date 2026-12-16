import unittest
from production_clock import Clock, quote, rate, slot, sweep


class ProductionTests(unittest.TestCase):
    def test_reprice_does_not_rewrite_an_existing_head(self):
        c = Clock(900,13,0)
        self.assertEqual(c.tick(13,100),16)
        self.assertEqual(c.cancel_delta(quote(900,.75)),-209)
        d = Clock(quote(900,.75),13,0)
        self.assertEqual(d.tick(13,100),12)
        self.assertEqual(d.cancel_delta(900),237)

    def test_payment_order_uses_the_shared_wallet(self):
        a,b = Clock(530,1,0), Clock(265,1,0)
        self.assertEqual(sweep([a,b],1,10),0)
        self.assertEqual((a.stage,b.stage,b.stall),(1,0,True))
        self.assertEqual(sweep([a,b],2,5),0)
        self.assertEqual((a.stage,b.stage,b.stall),(1,1,False))

    def test_refresh_retains_the_old_timer(self):
        c = Clock(530,8,10)
        c.refresh(3)
        self.assertIsNone(c.tick(13,100))
        self.assertEqual(c.tick(18,100),10)
        c.refresh(12)
        self.assertEqual(c.tick(21,100),10)
        self.assertIsNone(c.tick(24,100))
        self.assertEqual(c.tick(33,100),10)
        self.assertRaises(ValueError,c.tick,46,100)

    def test_suspend_cannot_be_cleared_by_a_rate_refresh(self):
        c = Clock(530,2,0)
        self.assertTrue(c.suspend(1,False))
        c.refresh(1)
        self.assertIsNone(c.tick(2,100))
        self.assertFalse(c.resume(3,1,0,True))
        self.assertFalse(c.paused)
        self.assertEqual(c.tick(4,10),10)

    def test_resume_gate_differs_from_payment(self):
        c = Clock(530,1,0)
        c.suspend(0)
        self.assertTrue(c.resume(1,1,9))
        self.assertEqual(c.tick(2,9),0)
        self.assertTrue(c.stall)
        for frame in range(3,56):
            self.assertEqual(c.tick(frame,10),10)
        self.assertEqual((c.stage,c.debt,c.paused),(53,0,False))
        self.assertEqual(c.tick(56,0),0)
        self.assertTrue(c.paused)
        self.assertFalse(c.resume(57,1,9999))

    def test_categories_and_power(self):
        self.assertEqual(slot(dict(factory="UnitType",owner="a")),slot(dict(factory="UnitType",owner="b")))
        self.assertEqual(slot(dict(factory="UnitType",naval="yes")),"ship")
        self.assertEqual(slot(dict(factory="BuildingType")),"building")
        self.assertIsNone(slot(dict(factoryplant="yes")))
        r = {"General":dict(buildspeed=".7",lowpowerpenaltymodifier="1",multiplefactory=".8",
                            minlowpowerproductionspeed=".5",maxlowpowerproductionspeed=".8"),
             "T":dict(cost="700",buildtimemultiplier="1.5")}
        self.assertRaises(ValueError,rate,r,"T",0,100,100)
        self.assertEqual([rate(r,"T",n,100,100) for n in (1,2,3,4)],[12,9,7,6])
        self.assertEqual(rate(r,"T",3,100,100,independent=True),12)
        self.assertEqual([rate(r,"T",1,x,100) for x in (99,70,0)],[15,17,24])
