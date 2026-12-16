import unittest

from check_reserve import interval, online, ring, slack, survives


class Reserve(unittest.TestCase):
    def test_ring_is_rectangular_and_excludes_foundation(self):
        footprint = (20, 20, 2, 3)
        self.assertTrue(ring(footprint, (26, 27), 4))
        self.assertFalse(ring(footprint, (27, 27), 4))
        self.assertFalse(ring(footprint, (21, 22), 4))
        self.assertFalse(ring(footprint, (26, 27), 2))

    def test_operational_gate(self):
        self.assertTrue(online({"Powered": "yes", "Power": "0"}, True))
        self.assertFalse(online({"Powered": "yes", "Power": "-50"}, True))
        self.assertTrue(online({"Powered": "no", "Power": "-50"}, True))
        self.assertTrue(online({"Powered": "yes", "Power": "-50"}, False))

    def test_counted_only(self):
        self.assertFalse(survives(True, 0, 0, 3))
        self.assertTrue(survives(False, 0, 0, 3))
        self.assertTrue(survives(True, 1, 0, 0))
        self.assertTrue(survives(True, 0, 1, 0))

    def test_simultaneous_volleys(self):
        hit = dict(hit_bounds=[17, 18], reload=65)
        self.assertEqual(interval(hit, 1), [1040, 1105])
        self.assertEqual(interval(hit, 2), [520, 520])
        self.assertEqual(interval(hit, 3), [325, 325])
        with self.assertRaises(ValueError):
            interval(hit, 0)

    def test_zero_output_drops_plant_and_hidden_bonus(self):
        old = dict(output=650, assets=[["p", 1, 2, 100, 150]])
        now = dict(output=0, assets=[["p", 1, 2, 50, 150]], drain=180)
        self.assertEqual(slack(old, now), -109)
        now["assets"].append(["q", 1, 5, 100, 200])
        self.assertEqual(slack(old, now), 86)
        now["assets"].pop(0)
        self.assertIsNone(slack(old, now))
