import unittest
from garrison import admits, refuge_delta, rotation, vehicle_type_gate, weapon


class GarrisonTests(unittest.TestCase):
    def test_health_capacity_and_control(self):
        facts = dict(occupier=True,own_or_passive=True,hp=26,strength=100,count=4,capacity=5)
        for patch in [dict(hp=25),dict(count=5),dict(controlled=True),dict(occupier=False),
                      dict(stable=False),dict(own_or_passive=False)]:
            self.assertFalse(admits(**(facts|patch)),patch)
        self.assertTrue(admits(**facts))

    def test_vehicle_refusals(self):
        base = dict(bunkerable=True,turret=True,weapon=True,speed_type=1,parasite=False)
        self.assertTrue(vehicle_type_gate(**base))
        for patch in [dict(turret=False),dict(bunkerable=False),dict(speed_type=3),
                      dict(weapon=False),dict(parasite=True)]:
            self.assertFalse(vehicle_type_gate(**(base|patch)),patch)

    def test_next_gun_supplies_the_clock(self):
        r = {"A":dict(occupier="yes",occupyweapon="X"),"B":dict(occupier="yes",occupyweapon="Y"),
             "CombatDamage":dict(occupydamagemultiplier="1.2",occupyrofmultiplier="1.2"),
             "X":dict(damage="30",rof="15"),"Y":dict(damage="20",rof="20")}
        crew = [("A",False),("B",False)]
        self.assertRaises(ValueError,rotation,r,crew,1)
        self.assertEqual(rotation(r,crew,2),[("X",36,(8,9)),("Y",24,(5,6))])
        self.assertEqual(weapon(dict(occupy_weapon="X",primary="P"),True),"P")

    def test_temporary_cover_may_not_pay(self):
        self.assertGreater(refuge_delta(1000,.5,.1,50,100),0)
        self.assertLess(refuge_delta(1000,.5,.1,350,100),0)
        self.assertRaises(ValueError,refuge_delta,1000,2,.1,10,10)
