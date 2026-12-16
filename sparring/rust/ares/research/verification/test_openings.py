import tempfile
import unittest
from pathlib import Path
from openings import summarize


class OpeningTests(unittest.TestCase):
    def test_delivery_and_income_are_observations(self):
        with tempfile.TemporaryDirectory() as tmp:
            f=Path(tmp)/"test.tsv"
            f.write_text("0\t5000\t\tAMCV\tdeploy-AMCV\t1\t0\t0\t\t0\n"
                         "16\t4800\tGACNST\t\tproduce-GAPOWR\t1\t0\t0\tGAPOWR-1\t0\n"
                         "32\t4800\tGACNST GAPOWR\t\tcapture-\t1\t1\t1\t\t0\n"
                         "48\t5800\tGACNST GAPOWR CAOILD\t\t\t0\t0\t0\t\t1\n",encoding="utf8")
            first,frames=summarize(f)
            self.assertEqual(frames,[0,16,32,48])
            self.assertEqual(first,dict(yard=16,queue=16,power=32,contact=32,cash_rise=48,capture_observed=48))
