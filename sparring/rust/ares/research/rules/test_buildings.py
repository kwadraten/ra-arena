import unittest
from fractions import Fraction

from buildings import compare, full_orders, generation, heal, sale, tech
from check_buildings import scenarios
from rules_model import exchange, index_rules
from test_rules_model import DATA


class Buildings(unittest.TestCase):
    def test_sale_chain_and_branches(self):
        g = dict(alliedsurvivordivisor="500", sovietsurvivordivisor="250", thirdsurvivordivisor="750")
        yard = dict(crewed="yes", factory="BuildingType")
        for side, n, odds, reduced in [(0, 3, Fraction(37, 64), 1),
                                        (1, 5, Fraction(781, 1024), 3),
                                        (2, 2, Fraction(7, 16), 1)]:
            with self.subTest(side=side):
                self.assertEqual(sale(g, yard, side, 1500, captured=False), (n, odds))
                self.assertEqual(sale(g, yard, side, 1500, captured=True), (reduced, 0))
        self.assertEqual(sale(g, dict(crewed="yes"), 1, 10, captured=False), (1, 0))
        self.assertEqual(sale(g, yard, 0, 10, captured=False, no_survivor=True), (0, 0))
        self.assertEqual(sale(g, yard, 3, 10, captured=False), (0, 0))
        with self.assertRaises(ValueError):
            sale(g, dict(unsellable="yes"), 0, 0, captured=True)

    def test_immunities_distinct(self):
        for channel, attr in (("Radiation", "Radiation"), ("Poison", "Poison"),
                              ("PsychicDamage", "PsionicWeapons")):
            data = DATA + f"{channel}=yes\n".encode()
            for key, expected in [(attr, "immune_" + channel.lower()), ("Psionics", "nominal")]:
                idx = index_rules(data.replace(b"[B]", f"[B]\nImmuneTo{key}=yes".encode()))
                row = exchange(idx, "ALPHA", "B")
                self.assertEqual(row["a_status"], expected, (key, channel))
                if key == attr:
                    self.assertEqual(row["a_first_credits"], 0)
                    self.assertIsNone(row["b_over_a_hp"])
            self.assertEqual(exchange(idx, "ALPHA", "Passive")["a_status"],
                             "immune_psychicdamage" if channel == "PsychicDamage" else "nominal")
        with self.assertRaises(ValueError):
            index_rules(DATA.replace(b"[B]", b"[B]\nImmuneToRadiation=maybe"))

    def test_heal_clock_ownership_and_cap(self):
        for hp, gain, begin, end, expected in [(10, 1, 1, 49, 0), (10, 1, 49, 50, 20),
                                               (10, 0, 50, 100, 0), (10, 2, 100, 150, 40),
                                               (90, 1, 0, 50, 10), (0, 1, 0, 50, 0)]:
            self.assertEqual(heal(hp, 100, gain, 20, 50, begin, end), expected)
        with self.assertRaises(ValueError):
            heal(1, 10, 1, 1, 0, 1, 3)

    def test_payload_mismatch(self):
        with self.assertRaises(ValueError):
            tech({"A": dict(superweapon="S"), "S": dict(type="Paradrop", rechargetime="4"),
                  "General": dict(allyparadropinf="X,Y", allyparadropnum="1")}, "A")

    def test_power_recovery_when_load_destroyed(self):
        r = {"P": dict(strength="100", power="100"), "W": dict(strength="40", power="-90")}
        base, (out,) = compare(r, dict(p="P", w="W"), [[("p", 1), ("w", None)]], {},
                               supply=0, drain=0, hits=dict(p=40, w=40), interval=5, horizon=10)
        self.assertEqual(base["low_frames"], 0)
        self.assertEqual(out["low_frames"], 5)
        # Chop53 represents 3/5 just below 0.6. Truncating after *100 gives 59.
        self.assertEqual(out["power"], [(0, 59, 90), (5, 59, 0)])
        self.assertEqual(generation(100, 1, 3), 33)
        with self.assertRaises(ValueError):
            full_orders("ABCDEF")

    def test_order_reversal(self):
        # Synthetic fixture with stock-like durations, no game data required.
        r = dict(General=dict(buildspeed=".8", lowpowerpenaltymodifier="1",
                              minlowpowerproductionspeed=".5", maxlowpowerproductionspeed=".9",
                              multiplefactory=".8"),
                 GAPOWR=dict(strength="750", power="200"), GAWEAP=dict(strength="1000", power="-25"),
                 GAPILE=dict(strength="500", power="-10"), MTNK=dict(cost="700", buildtimemultiplier="1.3"),
                 GGI=dict(cost="400", buildtimemultiplier=".85"))
        for c in scenarios(r):
            if c["progress"] == 25 and c["horizon"] == 600:
                p, w = (c["alternatives"][i] for i in (1, 3))
                if c["supply"]:
                    self.assertEqual((p["denied"], w["denied"]), (400, 1100))
                else:
                    self.assertEqual((p["denied"], w["denied"]), (1500, 1100))
