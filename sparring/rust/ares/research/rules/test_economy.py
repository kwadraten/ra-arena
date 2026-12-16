import unittest
from economy import (Queue, curve, deposit, duration, infiltration, oil_income,
                     protected, step_rate, transfer)


class EconomyTests(unittest.TestCase):
    def test_charging_53_and_completion_54(self):
        for price in (0, 1, 53, 700, 1234):
            with self.subTest(price=price):
                view = curve(price, [Queue(price, 1)], [], 54)
                self.assertEqual(view["attempts"][52], [53, 53, False, 0, 0])
                self.assertEqual(view["finished"], [[54]])
                self.assertEqual(view["spent"], price)

    def test_deposit_changes_first_completion_only_when_constrained(self):
        q = Queue(700, 12)
        for initial, late, early, loss in ((100, 912, 816, 1044), (5000, 648, 648, 648)):
            def when(deposits):
                return curve(initial, [q], deposits, 1800)["finished"][0][0]
            with self.subTest(initial=initial):
                self.assertEqual(when([(360, 500), (720, 500)]), late)
                self.assertEqual(when([(120, 250), (360, 250), (720, 500)]), early)
                self.assertEqual(when([(120, 250), (720, 500)]), loss)

    def test_parallel_categories_contend_and_recover(self):
        r = curve(1, [Queue(53, 1)] * 2, [(2, 105)], 55)
        self.assertEqual(r["finished"], [[54], [55]])
        self.assertEqual(r["stalls"], 1)
        self.assertEqual(r["spent"], 106)
        self.assertEqual(r["balance"], 0)

    def test_power_and_capacity(self):
        def time(output, count):
            return duration(1000, 1, 1, 1, output, 100, 1, .5, .75, count, .5)
        self.assertEqual([time(100, 1), time(99, 1), time(0, 1), time(0, 2)],
                         [900, 1200, 1800, 900])
        self.assertEqual([step_rate(v) for v in (0, 107, 108, 30000)], [1, 1, 2, 255])

    def test_mining_rounds_total(self):
        self.assertEqual(deposit(-100, 10, 25, scale=.25), -37)
        self.assertEqual(deposit(0, 40, 25, income=.9), 899)

    def test_spy_debit_limit_and_nonconservation(self):
        self.assertEqual(infiltration(0, 999, .5), (499, 500, 499))
        self.assertEqual(infiltration(0, 1000, 2), (2000, 0, 1000))

    def test_neutral_and_repeated_capture(self):
        r = {"CAOILD": {"producecashstartup": "1000", "producecashamount": "20",
                        "producecashdelay": "100"}}
        self.assertEqual(oil_income(r, 98), [(0, 1000)])
        self.assertEqual(oil_income(r, 99), [(0, 1000), (99, 20)])
        self.assertEqual(oil_income(r, 198, missed=(99,)), [(0, 1000), (198, 20)])
        self.assertEqual(oil_income(r, 198, skipped=(99,)), [(0, 1000)])
        self.assertEqual(oil_income(r, 102, False, first_due=3), [(3, 20), (102, 20)])
        with self.assertRaises(ValueError):
            oil_income(r, 200, False)
        self.assertEqual(transfer(2000, 60, 60, actor_loss=500)[0].net, 3500)
        self.assertEqual(transfer(2000, 60, 60, neutral=True, actor_loss=500)[0].net, 1500)

    def test_temporary_and_protection(self):
        outcome, exposure = transfer(700, 300, 1000, actor_loss=800)
        self.assertEqual((outcome.net, exposure), (-800, 420000))
        self.assertEqual(protected(1400, .75, .25, 200).net, 500)
        self.assertEqual(protected(1400, .25, .25, 200).net, -200)
        with self.assertRaises(ValueError):
            protected(1400, 1.5, 0, 10)
        with self.assertRaises(ValueError):
            curve(100, [Queue(1, 0)], [], 100)
