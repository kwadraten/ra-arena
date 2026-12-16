import unittest

from service_economy import (capture, deliveries, espionage, migration, recharge, ride,
                             service_threshold, shield, spy_kind)


class TestServiceEconomy(unittest.TestCase):
    def test_spy_priorities(self):
        r={"General":dict(spymoneystealpercent=".5",spypowerblackout=1000),
           "AI":dict(buildtech="LAB"),"SuperWeaponTypes":{"0":"B"},
           "LAB":dict(spyable="yes",superweapon="B"),
           "PLANT":dict(spyable="yes",power="40",storage="500"),
           "R":dict(spyable="yes",storage="20"),"WAREHOUSE":dict(storage="20")}
        self.assertEqual(spy_kind(r,"LAB"),"tech")
        self.assertEqual(spy_kind(r,"PLANT"),"blackout")
        self.assertEqual(spy_kind(r,"WAREHOUSE"),"no_flag")
        margins=[espionage(r,"R",v,paid=1000,entered=True)["cash_margin"]
                 for v in (999,1000,1002)]
        self.assertEqual(margins,[-2,0,2])
        self.assertEqual(espionage(r,"R",6000,paid=0,entered=False)["received"],0)

    def test_held_assets_are_not_cash(self):
        held=capture(2000,500,held=80,window=80)
        lost=capture(2000,500,held=40,window=80)
        self.assertEqual(held["terminal"],3500)
        self.assertEqual(held["cash_margin"],0)
        self.assertEqual(lost["terminal"],-500)
        self.assertEqual(lost["gross_asset_frames"],160000)
        self.assertEqual(capture(0,500,held=80,window=80,neutral=True,also_earned=1000)["terminal"],500)

    def test_expansion_needs_stock_and_time(self):
        stay=dict(first=10,cycle=20,amount=100,stock=200)
        expand=dict(first=55,cycle=20,amount=120,stock=600)
        def delta(t):
            return migration(end=t,stationary=stay,relocated=expand,cash_paid=150,
                             builder_idle=10,risks=30)["net"]
        self.assertLess(delta(60),0)
        self.assertGreater(delta(180),0)
        self.assertEqual(deliveries(**stay,end=30,interrupted=(10,10,11)),100)
        self.assertEqual(service_threshold(2500,225),12)
        self.assertIsNone(service_threshold(2500,0))

    def test_opportunity_not_double_counted(self):
        case=ride(window=500,saved_frames=60,vehicle_value=700,occupied=150,
                  rider_loss=0,vehicle_loss=0,service_flow=2,alternative_flow=1)
        self.assertEqual(case["asset_time"],210)
        self.assertEqual(case["delta"],-30)

    def test_shield_boundary_and_outage(self):
        g=dict(forceshieldradius="4",forceshieldduration="500",forceshieldblackoutduration="1000")
        test=lambda d: shield(g,d,friendly=True,qualified=True,avoided=800,outage_loss=300)
        self.assertEqual(test(1023)["margin"],500)
        self.assertEqual(test(1024)["margin"],-300)
        self.assertEqual(test(1024)["blackout"],1000)
        self.assertEqual(recharge({"A":dict(rechargetime="5")},"A")["nominal_frames"],4500)
