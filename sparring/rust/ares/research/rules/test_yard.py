"""Synthetic expansion, sale and survival counterexamples."""
import unittest

from yard import alive, crew, margin, opened, ready, refund


class YardTests(unittest.TestCase):
    def test_refund(self):
        self.assertEqual(refund(3000), 1500)
        self.assertEqual(refund(3001), 1500)
        self.assertEqual(refund(3000, False), 3000)
        self.assertEqual(refund(2000, soylent=300, plant=75), 300)
        self.assertRaises(ValueError, refund, -1)

    def test_crew(self):
        self.assertEqual([crew(1500, k) for k in range(4)], [3, 5, 2, 0])
        self.assertEqual([crew(1500, k, captured=True) for k in range(3)], [1, 3, 1])
        self.assertEqual(crew(10, 2), 1)
        self.assertEqual(crew(2000, 0, no_survivor=True), 0)
        self.assertEqual(crew(2000, 0, crewed=False), 0)

    def test_survival(self):
        self.assertFalse(alive(True, 0, 0, 5))
        self.assertTrue(alive(True, 0, 1, 6))
        self.assertTrue(alive(False, 0, 0, 5))
        self.assertTrue(alive(False, 0, 0, 0, 1))
        self.assertRaises(ValueError, alive, True, -1, 0, 5)

    def test_rebuild(self):
        r = {'General': {'prerequisiteproc': 'R1,R2', 'prerequisiteprocalternate': 'M'},
             'Plant': {'prerequisite': 'PROC,Yard'}, 'Vehicle': {'prerequisite': 'Plant,Bay'}}
        self.assertTrue(ready(r, 'Plant', {'R1', 'Yard'}))
        self.assertFalse(ready(r, 'Plant', {'R1'}))
        self.assertTrue(ready(r, 'Plant', {'M', 'Yard'}))
        self.assertTrue(ready(r, 'Vehicle', {'Plant', 'Bay'}))
        self.assertFalse(ready(r, 'Vehicle', {'Plant'}))

    def test_delay(self):
        phases = dict(pack=30, deploy=30, buildup=50, production=200, first_trip=150)
        self.assertEqual(opened('4', 2560, **phases), dict(travel=256, yard_ready=366, first_income=716))
        self.assertEqual(opened('4', 2560, fraction=.5, **phases)['first_income'], 972)
        self.assertIsNone(opened('0', 2560, **phases))
        self.assertIsNone(opened('4', 2560, admitted=False, **phases))
        self.assertRaises(ValueError, opened, '4', -1, **phases)

    def test_delayed_payback(self):
        self.assertEqual(margin(715, 716, 150, 500, 2000, 250), -2250)
        self.assertEqual(margin(1315, 716, 150, 500, 2000, 250), -250)
        self.assertEqual(margin(1316, 716, 150, 500, 2000, 250), 250)
        self.assertEqual(margin(1316, 972, 150, 500, 2000, 250), -750)
        self.assertRaises(ValueError, margin, 5, 3, 0, 100, 5, 0)
