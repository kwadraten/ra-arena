import unittest

from technique_checks import charge, chrono, drain, link_alive, recycler, rotate


class TestChecks(unittest.TestCase):
    def test_movement_can_overlap_cooldown_but_missed_range_can_cost_a_shot(self):
        query=lambda ready,back: rotate(ready=ready,return_to_range=back,angle=16384,rot=5)
        self.assertEqual(query(0,0)["delay"],12)
        self.assertEqual(query(60,40)["delay"],0)
        self.assertEqual(query(60,80)["delay"],20)

    def test_low_charge_is_distinct_from_boost(self):
        off=lambda n: charge(n,online=False,sufficient=False)
        self.assertFalse(off(1)["operational"])
        self.assertTrue(off(2)["operational"])
        self.assertFalse(off(2)["boosted"])
        self.assertTrue(off(3)["boosted"])
        self.assertTrue(charge(1,online=True,sufficient=True)["boosted"])
        self.assertFalse(charge(1,online=True,sufficient=False)["boosted"])

    def test_control_held_and_released(self):
        self.assertTrue(link_alive(distance=22))
        self.assertTrue(link_alive(distance=7,limit=7))
        self.assertFalse(link_alive(distance=8,limit=7))
        for key in ("powered_tower_off","displaced"):
            self.assertFalse(link_alive(distance=1,**{key:True}))
        self.assertFalse(link_alive(distance=1,controller_alive=False))

    def test_drain_uses_global_phase_and_visible_budget_cases(self):
        common=dict(drainmoneyframedelay="30",drainmoneyamount="30")
        money=dict(drainable="yes",resourcedestination="yes")
        def run(obj,first=16,left=90,spendable=75,output=0):
            return drain(obj,common,first=first,end=310,spendable=spendable,output=output,left=left)
        self.assertEqual(run(money)["transfer"],[75,75])
        self.assertEqual(run(money)["recheck"],98)
        self.assertEqual(run(money,first=31)["transfer"],[60,60])
        self.assertEqual(run(money,spendable=0)["transfer"],[0,0])
        self.assertEqual(run(dict(resourcedestination="yes"))["transfer"],[0,0])
        tower=run(dict(drainable="yes"),output=100)
        self.assertEqual(tower["transfer"],[0,0])
        self.assertTrue(tower["house_outage"])
        self.assertFalse(tower["sellable_while_linked"])
        # Binary frame 210 is both 2 (mod 16) and 0 (mod 30).
        self.assertEqual(run(money,first=200,left=209)["transfer"],[0,30])

    def test_brute_exception_and_ordinary_refund(self):
        r={"General":dict(refundpercent="50%"),"BRUTE":dict(soylent="225",cost="500"),
           "Test":dict(cost="300")}
        self.assertEqual(recycler(r,"BRUTE")["credits"],0)
        self.assertEqual(recycler(r,"BRUTE",arena=False)["credits"],225)
        self.assertEqual(recycler(r,"Test",cargo=["BRUTE"])["status"],"arena_refused")
        self.assertEqual(recycler(r,"Test",entered=False)["credits"],0)
        self.assertEqual(recycler(r,"Test")["credits"],150)

    def test_warp_delay(self):
        g=dict(chronotrigger="yes",chronominimumdelay=16,chronodistancefactor=48,chronorangeminimum=0)
        self.assertEqual(chrono(g,512),16)
        self.assertEqual(chrono(g,4608),96)
        g["chronotrigger"]="no"
        self.assertEqual(chrono(g,4608),16)
