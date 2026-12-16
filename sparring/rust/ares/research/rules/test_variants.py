"""Synthetic gates and map layer tests, independent of local game files."""
import unittest

from variants import fire, flag, layer, passive, probe


class VariantTests(unittest.TestCase):
    def test_layers_and_case(self):
        root = layer(b'[V]\nPrimary=W\n[W]\nDamage=20\n')
        self.assertEqual(probe([root], 'V')['moving_gate'], 0)
        wrong = layer(b'[v]\nMobileFire=no\n[V]\nmobilefire=no\nOpportunityFire=yes\n')
        self.assertEqual(probe([root, wrong], 'V')['moving_gate'], 0)
        self.assertTrue(probe([root, wrong], 'V')['passive'])
        exact = layer(b'[V]\nMobileFire=no\n')
        self.assertEqual(probe([root, wrong, exact], 'V')['moving_gate'], 7)
        reset = layer(b'[V]\nMobileFire=T\nCanPassiveAquire=no\n')
        self.assertEqual(probe([root, wrong, exact, reset], 'V')['moving_gate'], 0)
        self.assertFalse(probe([root, wrong, exact, reset], 'V')['passive'])
        self.assertFalse(flag({'Flag': 'Never'}, 'Flag', True))

    def test_slots(self):
        base = layer(b'[V]\nPrimary=A\nWeapon1=B\n[A]\nROF=2\n[B]\nFireWhileMoving=no\n')
        numbered = layer(b'[V]\nTurretCount=1\nWeaponCount=2\nWeapon1=B\nEliteWeapon1=A\nWeapon2=A\n')
        self.assertEqual(probe([base], 'V', elite=True)['slot'], 'A')
        self.assertEqual(probe([base, numbered], 'V')['moving_gate'], 7)
        self.assertEqual(probe([base, numbered], 'V', elite=True)['slot'], 'A')
        self.assertEqual(probe([base, numbered], 'V', 1, True)['slot'], 'A')
        reset = layer(b'[V]\nClearAllWeapons=yes\n')
        self.assertIsNone(probe([base, numbered, reset], 'V')['slot'])
        self.assertRaises(ValueError, probe, [base], 'V', 18)

    def test_separate_scan(self):
        route = {'class': 'unit', 'nav_com': 'other', 'balloon_hover': False}
        self.assertFalse(passive(route))
        self.assertTrue(passive(dict(route, opportunity_fire=True)))
        self.assertTrue(passive(dict(route, mission='guard')))
        self.assertFalse(passive(dict(route, mission='attack')))
        self.assertTrue(passive(dict(route, nav_com='own', simple_deployer=True)))
        self.assertFalse(passive(dict(route, nav_com='own', simple_deployer=True, token=2)))

    def test_nav_and_orientation(self):
        a = {'class': 'unit', 'firer': {'navcom': True, 'primary_facing': 2048}}
        self.assertEqual(fire(a), 0)
        self.assertEqual(fire(dict(a, firer_type={'mobile_fire': False})), 7)
        self.assertEqual(fire(dict(a, firer={'primary_facing': 2049})), 2)
        self.assertEqual(fire(dict(a, firer={'primary_facing': 65535})), 0)
        self.assertEqual(fire(dict(a, firer={'turret_rotation_latch': True},
                                   weapons=[{'omni_fire': True}])), 4)
        self.assertEqual(fire(dict(a, firer_type={'balloon_hover': True},
                                   weapons=[{'fire_while_moving': False}])), 0)
        self.assertRaises(ValueError, fire, {'class': 'aircraft'})

    def test_infantry(self):
        a = {'class': 'infantry', 'firer': dict(speed_fraction=.1, navcom=True)}
        self.assertEqual(fire(dict(a, weapons=[dict(use_spark_particles=True)])), 0)
        self.assertEqual(fire(dict(a, weapons=[dict(use_fire_particles=True)])), 7)
        self.assertEqual(fire(dict(a, firer=dict(speed_fraction=.10001))), 7)
