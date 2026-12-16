"""Synthetic tests of partial same-seat observations."""
from unittest import TestCase

from relay_review import engineer, progress


class RelayReviewTests(TestCase):
    def test_stationary_injury(self):
        self.assertEqual(progress([[32,4,6,90],[48,4,6,80],[64,4,6,30],[80,5,6,30]]),32)
        self.assertEqual(progress([[0,4,5,100],[16,3,5,100],[32,4,5,100]]),0)

    def test_unknown(self):
        with self.assertRaises(ValueError):
            progress([[0,4,5,100],[32,4,5,100]])
        self.assertIsNone(engineer({"runners":[["SPY",4,5,100]]}))

    def test_ambiguous(self):
        actor=["SENGINEER",4,5,90,"",False]
        self.assertEqual(engineer({"runners":[actor]}),[4,5,90])
        with self.assertRaises(ValueError):
            engineer({"runners":[actor,actor]})


if __name__=="__main__":
    import unittest
    unittest.main()
