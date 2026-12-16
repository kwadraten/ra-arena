import unittest
from dataclasses import replace
from interactions import contact, control, overload, traits


class StateTests(unittest.TestCase):
    def setUp(self):
        sections = {"U":{"crusher":"yes"}, "I":{}, "B":{}, "X":{"primary":"P"},
                    "P":{"warhead":"W", "damage":"1"}, "W":{"mindcontrol":"yes"}}
        self.car = traits(sections,"U","VehicleTypes")
        self.inf = traits(sections,"I","InfantryTypes")
        self.building = traits(sections,"B","BuildingTypes")
        self.mgr = traits(sections,"X","InfantryTypes")

    def test_contact_has_two_independent_branches(self):
        guarded = replace(self.inf, deployed_crushable=False)
        omni = replace(self.car, crusher=False, omni=True)
        self.assertTrue(contact(self.car, guarded))
        self.assertFalse(contact(self.car, guarded, deployed=True))
        self.assertTrue(contact(self.car, self.inf, deployed=True))
        self.assertTrue(contact(omni, guarded, deployed=True))
        self.assertFalse(contact(omni, self.building))
        self.assertFalse(contact(omni, replace(self.car, resistant=True)))
        self.assertTrue(contact(omni, replace(self.inf, resistant=True)))
        for key in ("allied","iron"):
            self.assertFalse(contact(omni,self.inf,**{key:True}), key)

    def test_owner_state_and_control_capacity(self):
        self.assertEqual(control(self.mgr,self.car,count=1), "replace")
        self.assertEqual(control(self.mgr,self.building), "blocked")
        for key in ("same_owner", "installed", "controlled", "transfer", "protected"):
            self.assertEqual(control(self.mgr,self.car,**{key:True}), "blocked", key)
        for mission in ("construction","selling"):
            self.assertEqual(control(self.mgr,self.inf,mission=mission),"blocked")
        tower = replace(self.mgr,capacity=3)
        self.assertEqual(control(tower,self.car,count=3),"full")
        self.assertEqual(control(tower,self.car,count=2),"admit")
        self.assertEqual(control(replace(tower,infinite=True),self.car,count=4),"admit")
        self.assertEqual(control(self.car,self.inf),"unknown_or_no_manager")
        with self.assertRaises(ValueError):
            control(self.mgr,self.car,count=-1)

    def test_countdown_checks_after_zero_and_can_recover(self):
        table = dict(count=[1,2],damage=[0,7],frames=[0,2])
        spec = dict(calls=36,captives=2,captives_at={"33":1,"35":3})
        self.assertEqual(overload(table,spec),[(31,7),(35,7)])
        self.assertEqual(overload(table,dict(spec,infinite=False)),[])
        self.assertEqual(overload(table,dict(spec,calls=30)),[])
        with self.assertRaises(ValueError):
            overload(dict(table,frames=[]),spec)
