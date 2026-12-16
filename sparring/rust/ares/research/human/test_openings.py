"""Synthetic, independent of the player's retail files."""
import unittest
from check_openings import COUNTRIES, MAPS, PLANS, check_plan, label


class Openings(unittest.TestCase):
    def test_coverage(self):
        self.assertEqual({m + c for m in MAPS for c in COUNTRIES}, set(PLANS))
        self.assertEqual(len(set(v[-1] for v in MAPS.values())), 4)

    def test_label_missing_malformed_and_recovered(self):
        unit = b" LBL\x01\0\0\0\x01\0\0\0X RTS\x01\0\0\0\xbe\xff"
        for data in (b"", b" FSC" + unit * 2, b" FSC" + unit[:-1], b" FSC" + unit.replace(b" RTS", b"WRTS")):
            with self.subTest(data=data), self.assertRaises(ValueError):
                label(data, "x")
        self.assertEqual(label(b" FSC" + unit, "x"), "A")

    def test_double_refinery_before_radar_needs_power(self):
        def mock(power, needs):
            return dict(techlevel="1", owner="Arabs", cost="100", power=str(power), prerequisite=needs)
        rules = {"General": {"prerequisitepower": "P"}, "P": mock(150, "NACNST"),
                 "B": mock(-10, "POWER"), "R": mock(-50, "POWER"), "W": mock(-25, "B,R"),
                 "D": mock(-50, "R")}
        with self.assertRaisesRegex(ValueError, "power deficit at D"):
            check_plan(rules, "S", "P B R W R D")
        self.assertEqual(check_plan(rules, "S", "P B R W R P D"), (700, 115))
        with self.assertRaisesRegex(ValueError, "country"):
            check_plan(rules, "F", "P")
        with self.assertRaisesRegex(ValueError, "requires R"):
            check_plan(rules, "S", "P B W")
        rules["P"]["techlevel"] = "11"
        with self.assertRaisesRegex(ValueError, "level"):
            check_plan(rules, "S", "P")
