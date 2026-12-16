import unittest
from audit_effects import distance
from phase_effects import (Spin, lift, temporal, window, observed_window, intercept, fragments, parasite_events,
                           psychedelic, radiation)
from matrix_p0 import Model
from test_matrix_p0 import DATA


class PhaseTests(unittest.TestCase):
    def test_native_chop_boundaries(self):
        self.assertEqual(distance((0,0,0),(1793,0,0)),1792)
        self.assertGreater(distance((0,0,0),(1794,0,0)),1792)
        obj=dict(rateup=2,ratedown=1,weaponstages=1,stage1=2**31-1)
        self.assertEqual(Spin(0,2**31-2).update(obj,"fire"),Spin(0,-2**31))
        self.assertEqual(Spin(0,-2**31).update(obj,"idle"),Spin(0,2**31-1))

    def test_attached_clock_uses_victim_visits_and_cull_precedes_damage(self):
        r=dict(SQD=dict(naval="yes",organic="yes",primary="Grip"),
               DRON=dict(primary="Bite"), AudioVisual=dict(conditionred="25%",conditionyellow="50%"),
               Grip=dict(damage=15,rof=99,warhead="A"),Bite=dict(damage=50,rof=60,warhead="B"),
               A=dict(culling="yes"),B={})
        self.assertEqual(parasite_events(r,"SQD",165,600),[(70,"hit",150),(110,"sink",150)])
        self.assertEqual(parasite_events(r,"SQD",300,600,elite=True),[(70,"sink",300)])
        self.assertEqual(parasite_events(r,"DRON",100,100),[(1,"hit",50),(61,"hit",0)])
        self.assertEqual(parasite_events(r,"DRON",100,100,infantry=True),[(1,"hit",0)])

    def test_charging_and_drop_use_old_and_new_values_respectively(self):
        obj=dict(rateup=1,ratedown=50,weaponstages=3,stage1=200,stage2=400,stage3=600)
        s=Spin().update(obj,"rearm",200)
        self.assertEqual(s,Spin(0,200))
        s=s.update(obj,"facing")
        self.assertEqual(s,Spin(1,201))
        self.assertEqual(s.update(obj,"idle"),Spin(0,151))
        self.assertEqual(Spin(2,600).update(obj,"idle",12),Spin(1,0))
        self.assertEqual(Spin(2,600).update(obj,"board"),Spin())
        self.assertEqual(Spin(1,400).update(obj,"rotating"),Spin(2,401))

    def test_continued_vs_lost_progress(self):
        self.assertEqual(temporal(400,[(500,[8])])["done"],500)
        self.assertEqual(temporal(400,[(100,[8]),(200,[8,8])])["done"],300)
        self.assertEqual(temporal(400,[(100,[8]),(2,[]),(200,[8,8])])["remaining"],800)
        self.assertEqual(temporal(400,[(100,[8,8]),(300,[8])])["done"],400)

    def test_coordination(self):
        self.assertEqual(window(10,100,now=17,eta=18,rearm=3,projection=10),40)
        self.assertEqual(window(10,60,now=17,eta=18,rearm=3,projection=10),0)
        data=dict(first=10,through=99,now=17,eta=18,rearm=3,projection=10)
        self.assertEqual(observed_window(**data,channel="warped"),0)
        self.assertEqual(observed_window(**data,channel="temporal_assist"),40)
        with self.assertRaises(ValueError):
            window(10,9,now=1,eta=0)

    def test_clear_cell_not_a_crush_guarantee(self):
        facts=dict(ground=True,kind="VehicleTypes",size=3,strength=4)
        self.assertTrue(lift(**facts))
        for changes in (dict(ground=False),dict(in_factory=True),dict(protected=True),
                        dict(swapping=True),dict(kind="InfantryTypes"),dict(size=4)):
            self.assertFalse(lift(**{**facts,**changes}))

    def test_reaction_at_exact_release_is_not_counted(self):
        self.assertEqual(intercept(3,75,40,20,20),3)
        self.assertEqual(intercept(3,75,40,20,21),2)
        self.assertEqual(intercept(3,75,40,20,61),1)
        self.assertEqual(intercept(3,75,40,20,120,first=110),3)
        self.assertEqual(intercept(3,75,40,20,120),0)

    def test_independent_effect_channels(self):
        m=Model(DATA+b"""
[Radiation]
RadApplicationDelay=16
RadLevelMax=500
RadLevelFactor=.2
RadSiteWarhead=AP
[CAOS]
Primary=Gas
[Gas]
Damage=60
Warhead=Hall
[Hall]
Psychedelic=yes
Verses=1,1,1,1,1,50%,0,0,0,1,1
[Low]
ShrapnelWeapon=AA
ShrapnelCount=3
""")
        self.assertEqual(fragments(m,"Gun")[0]["max_children"],3)
        self.assertEqual(psychedelic(m,"Armor")["center_timer"],30)
        self.assertEqual(psychedelic(m,"Armor",allied=True)["state"],"refused")
        self.assertEqual(psychedelic(m,"Armor",available_partners=5)["guaranteed_crossfire"],0)
        self.assertEqual(psychedelic(m,"Tower")["state"],"refused")
        self.assertEqual(radiation(m,"Armor",32,700),100)
        self.assertEqual(radiation(m,"Armor",33,700),0)
        self.assertEqual(radiation(m,"Tower",32,700),0)
        self.assertEqual(radiation(m,"Armor",32,700,frozen=True),0)
