import unittest

import v3_exchange as model


DATA=b"""
[General]
BuildSpeed=.7
V3RocketType=TestChild
V3RocketPauseFrames=3
V3RocketTiltFrames=57
V3RocketDamage=100
V3RocketEliteDamage=150
[Countries]
0=Demo
[InfantryTypes]
0=TestPawn
[TestPawn]
Armor=flak
Strength=40
[VehicleTypes]
0=HTNK
1=V3
[AircraftTypes]
0=TestChild
1=Absent
[BuildingTypes]
0=Depot
1=UnknownCost
2=Shield
[V3]
Armor=light
Strength=150
Cost=800
Primary=Spawner
Spawns=TestChild
SpawnsNumber=1
SpawnRegenRate=400
[Spawner]
Spawner=yes
Damage=1
ROF=150
Range=12
MinimumRange=4
[TestChild]
MissileSpawn=true
Armor=special_2
Strength=50
[V3WH]
Verses=1,1,1,1,1,50%,1,1,0,1,1
CellSpread=1
PercentAtMax=.25
[V3EWH]
Verses=1,1,1,1,1,.5,1,1,0,1,1
CellSpread=2
PercentAtMax=.5
[HTNK]
Armor=heavy
Cost=900
Speed=6
Strength=400
Primary=TestSlot
[TestSlot]
Damage=25
ROF=60
Range=4
Projectile=A
Warhead=B
[A]
AA=yes
[B]
Verses=1,1,1,1,1,1,1,1,1,1,1
[Depot]
Armor=wood
Strength=180
Cost=1000
[UnknownCost]
Armor=concrete
Strength=50
[Shield]
Immune=yes
Armor=steel
Strength=200
"""


def seat(frame,hit=None,order=False):
    site=["Depot",2,3,hit]
    return dict(frame=frame,ledger=dict(sites=[] if hit is None else [site],
                attacks=[["V3",3,14,*site]] if order else []))


class TestV3(unittest.TestCase):
    def setUp(self):
        self.data=model.build(DATA)
        self.rows=self.data["targets"]

    def test_covered_not_all_identified(self):
        self.assertEqual(sum(self.data["summary"].values()),8)
        self.assertEqual(self.rows["Absent"]["mode"],"unknown")
        self.assertEqual(self.rows["Shield"]["mode"],"unsupported")
        self.assertNotIn("normal",self.rows["TestChild"])
        self.assertEqual(self.rows["TestChild"]["mode"],"air_conditional")
        self.assertIsNone(self.rows["UnknownCost"]["normal"]["center_shots"])
        self.assertIsNone(self.rows["UnknownCost"]["comparison"])

    def test_payload_is_not_trigger(self):
        self.assertEqual(self.rows["HTNK"]["normal"]["center"],50)
        self.assertEqual(self.rows["HTNK"]["elite"]["center"],75)
        self.assertTrue(self.rows["HTNK"]["normal"]["early_continuous_escape"])
        self.assertFalse(self.rows["Depot"]["normal"]["early_continuous_escape"])
        self.assertEqual(self.rows["HTNK"]["aa_slots"]["primary"]["cycles"],2)
        self.assertEqual(self.data["normal"]["nominal"],460)
        self.assertEqual(model.opportunities(459,460,30),0)
        self.assertEqual(model.opportunities(490,460,30),2)

    def test_costs_and_fractions(self):
        self.assertEqual(self.data["portfolios"]["V3"]["vehicles"],9)
        self.assertEqual(self.data["portfolios"]["HTNK"]["vehicles"],8)
        self.assertEqual(model.damage_score(100,30,400),30)
        line=self.rows["Depot"]["comparison"]["normal"]
        self.assertEqual(line["isolated_target_cap"],1000)
        thresholds=line["required_effective_fraction"]
        self.assertEqual(thresholds[0]["equal_loss"],0)
        self.assertGreater(thresholds[0]["one_more_launcher_lost"],0)
        self.assertGreater(thresholds[2]["equal_loss"],thresholds[1]["equal_loss"])
        self.assertEqual(model.defended(50,.5,.4,1),10)
        with self.assertRaises(ValueError):
            model.defended(1,1,1,2)

    def test_custom_pool_and_invalid_channel_fail(self):
        for data in (DATA.replace(b"Number=1",b"Number=2"),
                     DATA.replace(b"50%",b"NaN%"),DATA.replace(b"1,50%",b"50%")):
            with self.assertRaises(ValueError):
                model.build(data)

    def test_response_uses_only_incremental_opportunity(self):
        r=model.parse(DATA)[0]
        r["TestTower"]=dict(cost="1000",power="-50",buildcat="Combat")
        r["TestGrid"]=dict(cost="600",power="150")
        def commitment(spare,existing=False):
            return model.incremental_commitment(r,"TestTower","TestGrid",spare,existing=existing)
        old,new,grid=commitment(0,True),commitment(50),commitment(49)
        self.assertEqual([old["base_cash"],old["power_cash"],old["line_frames"]],[0,0,0])
        self.assertEqual(new["power_cash"],0)
        self.assertEqual(grid["power_cash"],600)
        self.assertGreater(grid["power_line_frames"],0)
        self.assertEqual(new["line"],"defense")
        with self.assertRaises(ValueError):
            commitment(-1)
        dedicated=model.marginal(new,400,0,585,shared=0,grid_shared=1)
        self.assertAlmostEqual(dedicated["tie_at"],185/600)
        self.assertEqual(dedicated["empirical_induction_credit"],0)
        reused=model.marginal(grid,400,0,585,shared=.75,grid_shared=1)
        self.assertIsNone(reused["tie_at"])
        self.assertLess(reused["slope"],0)
        self.assertEqual(reused["if_induced"],-335)
        expensive=model.marginal(new,400,0,585,shared=0,grid_shared=1,price_gap=1000)
        self.assertLess(expensive["if_induced"],0)

    def test_order_timing_and_loss_of_vision(self):
        observed=model.view([seat(0,100),seat(16,80,True),seat(32,75),
                             seat(48),seat(64,70),seat(80,60)])
        self.assertEqual(observed["orders"][0]["through"],32)
        self.assertEqual(observed["drops_on_previously_ordered_site"],[[32,"Depot",2,3,80,75]])
        self.assertFalse(model.view([seat(0,100,True)])["drops_on_previously_ordered_site"])
        with self.assertRaises(ValueError):
            model.view([seat(0,100),seat(32,40)])

    def test_trace_distinguishes_shorter_cycle(self):
        def sample(z=0):
            return dict(speed=38,frames=10,impact=[(10,[0,0,z],100,"V3WH")])
        f={"v3_east":sample(),"v3_second_move_to_is_ignored":sample(),
           "v3_dead_on_the_rail":sample(3),"v3_shot_down_in_cruise":sample(12)}
        data=dict(flights=f,launch=[10,500],refill=[470,930])
        checks=model.validate_oracle(data,self.data["normal"],self.data["elite"])
        self.assertTrue(checks["scripted_cycle"] and checks["interrupted"])
        self.assertFalse(checks["censored"])
        self.assertTrue(checks["same_destination"])
        self.assertTrue(checks["cruise_air_event"])
