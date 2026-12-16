import unittest
from unittest.mock import patch
from check_curve import check


class ObservationBoundary(unittest.TestCase):
    def test_sample_before_debit_at_exact_tick(self):
        rows = [dict(frame=16*i, credits=200-min(53,max(0,i-1))-max(0,i-56),
                     order={0:"produce",55:"place",56:"produce",111:"place"}.get(i,""),
                     product="A") for i in range(112)]
        # 53 payments and one final step. The second object's price is fully paid by 110.
        for i in range(56,112):
            rows[i]["credits"] = 147-min(53,max(0,i-57))
        with patch("check_curve.stock_rate",return_value=16):
            a,b=check(rows,{"A":{"cost":"53"}})
            for item in (a,b):
                self.assertEqual(item["strict_errors"],[])
                self.assertEqual(len(item["inclusive_errors"]),53)
                self.assertEqual(item["expected_place"],880)
            rows[5]["credits"] -= 1
            self.assertEqual(check(rows,{"A":{"cost":"53"}})[0]["strict_errors"],[[80,196,195]])

    def test_missing_rows_cannot_be_a_pass(self):
        for rows in ([],[dict(frame=16)], [dict(frame=0,order="place")]):
            with self.assertRaises(ValueError):
                check(rows,{})
