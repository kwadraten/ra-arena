import unittest

from check_allied_mix import attack_pair, prices


class Composition(unittest.TestCase):
    def test_static_focus(self):
        p = {"nominal": "50", "reload": 100}
        m = {"nominal": "100", "reload": 70}
        self.assertEqual([x["frame"] for x in attack_pair(m, p, 400, 3)], [200, 100, 70, 70])
        self.assertEqual(attack_pair(m, p, 100, 1)[1]["frame"], 0)
        self.assertEqual(attack_pair(m, p, 100, 0), [])
        for change in ({"reload": 0}, {"nominal": 0}):
            with self.assertRaises(ValueError):
                attack_pair(dict(m, **change), p, 100, 2)
        with self.assertRaises(ValueError):
            attack_pair(m, p, 1000000, 2)

    def test_electric_balance(self):
        s = {"p": {"Power": 100, "Cost": 500}, "r": {"Power": -80, "Cost": 200}}
        self.assertEqual(prices(s, ["p", "r", "r"]), {"cost": 900, "power": -60})
        with self.assertRaises(ValueError):
            prices(s, ["p"] * 100)
