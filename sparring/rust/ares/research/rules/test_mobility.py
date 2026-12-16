import unittest
from mobility import deployment, eta, mcv_status, movement_gate, opportunities, speed


class MobilityTests(unittest.TestCase):
    def test_speed_reader_keeps_previous_for_sentinel(self):
        for raw, expected in ((None, 17), ("-1", 17), ("$FFFFFFFF", 17), ("", 0),
                              ("-2", 0), ("3", 7), ("101", 255), ("7", 17)):
            with self.subTest(raw=raw):
                self.assertEqual(speed(raw, 17), expected)

    def test_ideal_distance_is_in_leptons(self):
        self.assertEqual(eta(2560, speed("7")), 151)
        self.assertEqual(eta(2560, speed("7"), .5), 320)
        self.assertEqual(eta(0, 0), 0)
        self.assertIsNone(eta(16, 0))
        with self.assertRaises(ValueError):
            eta(-1, 1)

    def test_deploy_keys_are_not_equivalent(self):
        cases = [({"deploytime": ".022"}, "not_described"),
                 ({"deployfire": "yes"}, "trigger"),
                 ({"deployfire": "yes", "passengers": "2"}, "not_described"),
                 ({"deployfire": "yes", "issimpledeployer": "yes"}, "simple"),
                 ({"deploysinto": "B"}, "convert")]
        for attrs, answer in cases:
            with self.subTest(attrs=attrs):
                self.assertEqual(deployment("VehicleTypes", attrs), answer)
        self.assertEqual(deployment("BuildingTypes", {"undeploysinto": "V"}), "pack")
        self.assertEqual(deployment("InfantryTypes", {"deployer": "true"}), "infantry")

    def test_limited_mcv_gate_recovers(self):
        self.assertFalse(mcv_status(-1, 1))
        self.assertTrue(mcv_status(-1, 0))
        self.assertFalse(mcv_status(0, 0))

    def test_independent_unit_and_slot_gates(self):
        self.assertEqual(movement_gate(True, False, True, False, True, False, False), "U7")
        self.assertEqual(movement_gate(True, True, False, True, False, False, False), "pass")
        self.assertEqual(movement_gate(False, True, True, True, False, False, False), "U8")
        self.assertEqual(movement_gate(True, False, True, True, True, True, False), "U9")
        self.assertEqual(movement_gate(True, False, True, True, True, False, True), "U10")

    def test_window_keeps_remaining_cooldown(self):
        self.assertEqual(opportunities(150, 60, 0, [(0, 40), (55, 150)]), 3)
        self.assertEqual(opportunities(150, 60, 0, [(0, 40), (100, 150)]), 2)
        self.assertEqual(opportunities(60, 60, 0, [(0, 60)]), 1)
        self.assertEqual(opportunities(60, 60, 60, [(0, 60)]), 0)
        with self.assertRaises(ValueError):
            opportunities(60, 60, 0, [(0, 20), (10, 50)])
