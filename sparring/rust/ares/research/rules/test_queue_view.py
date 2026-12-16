import unittest
from queue_view import stage, remaining, due_window


class QueueTest(unittest.TestCase):
    def test_inverse(self):
        for i in range(55):
            self.assertEqual(i, stage(i*100//54))
        for bad in (-1,2,99,101):
            with self.assertRaises(ValueError):
                stage(bad)

    def test_cash(self):
        for price in (0,1,53,54,200,900,2500):
            debt=price
            for step in range(54):
                self.assertEqual(debt,remaining(price,step))
                debt-=debt//max(1,53-step)
            self.assertEqual(remaining(price,54),0)
        self.assertEqual(due_window(900,0,13,14),(16,33))
        self.assertEqual(due_window(900,98,13,100),(0,0))
        with self.assertRaises(ValueError):
            due_window(900,0,0,1)
