import unittest
from engine_check import classify


class TestEvidence(unittest.TestCase):
    def test_no_empty_success(self):
        self.assertEqual(classify(0,"test result: ok. 1 passed;"), "pass")
        self.assertEqual(classify(0,"0 passed;"), "unchecked")
        self.assertEqual(classify(0,"SKIPPED: fixture missing. 1 passed;"), "unchecked")
        self.assertEqual(classify(101,"assertion failed"), "fail")
        self.assertEqual(classify(101,"cannot read data"), "inspect_fixture")
