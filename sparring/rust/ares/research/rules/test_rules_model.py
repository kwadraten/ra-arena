import io
import unittest

import rules_model as m


DATA = b"""
[General]
BuildSpeed=.7
[Countries]
0=One
1=Two
[One]
Multiplay=yes
[Two]
Multiplay=true
[InfantryTypes]
0=ALPHA
[VehicleTypes]
0=B
[AircraftTypes]
0=Missing
[BuildingTypes]
0=Passive
1=Passive
[ALPHA]
Owner=One,Two
RequiredHouses=One
TechLevel=2
Cost=99
Cost=100 ; winning key for analysis
Strength=50
Armor=none
Primary=Action
Secondary=Special
ElitePrimary=Action2
[B]
Strength=40
Cost=200
BuildTimeMultiplier=1.5
Armor=plate
Primary=Action2
[Passive]
Strength=50
Armor=none
[Action]
ROF=10
Damage=20
Burst=2
Warhead=Alpha
[Action2]
ROF=20
Damage=15
Warhead=Alpha
[Special]
ROF=1
Damage=1
Warhead=Effect
[Effect]
MindControl=yes
Verses=100%,0%,100%,1,1,1,1,1,1,1,1
[Alpha]
Verses=100%,0%,50%,1,1,1,1,1,1,1,1
"""


class RulesModelTests(unittest.TestCase):
    def setUp(self):
        self.index = m.index_rules(DATA)

    def test_reject_missing_register_or_oversized_input(self):
        for data in (b"[General]", b" " * (m.MAX_BYTES + 1)):
            with self.assertRaises(ValueError):
                m.index_rules(data)

    def test_coverage_and_provenance(self):
        d = self.index
        self.assertEqual(d["summary"]["undefined"], ["Missing"])
        self.assertEqual(d["summary"]["duplicates"], ["Passive"])
        self.assertEqual(d["entities"]["ALPHA"]["cost"], 100)
        self.assertEqual([v for _, k, v in d["attributes"]["ALPHA"] if k == "Cost"],
                         ["99", "100"])
        self.assertIn("Alpha", d["attributes"])
        self.assertEqual(d["entities"]["ALPHA"]["countries"],
                         {"One": "candidate", "Two": "excluded"})
        self.assertEqual(m.country_gate({"forbiddenhouses": "One"}, "One"), "excluded")

    def test_common_horizon_and_queue(self):
        d = m.exchange(self.index, "ALPHA", "B")
        self.assertEqual((d["a_finishes_at"], d["b_finishes_at"]), (10, 60))
        self.assertEqual((d["a_loss_hp"], d["b_loss_hp"]), (15, 40))
        self.assertEqual((d["a_loss_credits"], d["b_loss_credits"]), (30, 200))
        self.assertAlmostEqual(d["b_over_a_queue_minutes"], 10)
        self.assertEqual((d["a_replacement_credits"], d["b_replacement_credits"]),
                         (0, 200))
        self.assertEqual(d["net_for_a_credits"],
                         -m.exchange(self.index, "B", "ALPHA")["net_for_a_credits"])

    def test_equal_event_times(self):
        d = m.exchange(self.index, "ALPHA", "ALPHA")
        self.assertEqual(d["b_over_a_credits"], 1)
        self.assertEqual(d["b_replacement_credits"], d["a_replacement_credits"])
        self.assertEqual(m.exchange(self.index, "ALPHA", "B", "ElitePrimary")["a_cycle"], 7.5)

    def test_unknowns_do_not_become_free(self):
        d = m.exchange(self.index, "ALPHA", "Passive")
        self.assertEqual(d["a_first_hp"], 40)
        self.assertIsNone(d["a_first_credits"])
        self.assertIsNone(d["b_over_a_hp"])
        self.assertEqual(m.exchange(self.index, "ALPHA", "B", "secondary")["a_status"],
                         "mindcontrol")
        self.assertEqual(m.exchange(self.index, "ALPHA", "Missing")["a_status"],
                         "unknown_target")
        self.index["entities"]["B"]["armor"] = "flak"
        self.assertEqual(m.exchange(self.index, "ALPHA", "B")["a_status"], "zero_factor")

    def test_matrix_includes_all_ordered_pairs(self):
        out = io.StringIO()
        self.assertEqual(m.matrix(self.index, out, "primary", "primary")["pairs"], 16)
        self.assertEqual(len(out.getvalue().splitlines()), 17)


if __name__ == "__main__":
    unittest.main()
