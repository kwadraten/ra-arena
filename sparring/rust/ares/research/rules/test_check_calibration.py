import unittest
from check_calibration import inspect


class CalibrationAudit(unittest.TestCase):
    def test_exclusions_and_overlapping_intervals(self):
        row=inspect([10,1,7,1,3,2,4])
        self.assertEqual(row["no_confirmed_change"],2)
        self.assertEqual(row["incompatible"],3)
        self.assertEqual(row["above_upper"],1)
        for bad in ([1],[0]*6+[-1],[8,1,8,0,0,0,0],[8,0,6,1,3,2,6]):
            with self.assertRaises(ValueError):
                inspect(bad)
