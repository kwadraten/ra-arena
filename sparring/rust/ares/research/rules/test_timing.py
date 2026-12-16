"""Synthetic firing, facing and cashout checks."""
import unittest

from timing import (assignment, cooldown, deposit_history, first_shot, foundation,
                    load_interval, observed_bale, profile, schedule, turn)


class TimingTests(unittest.TestCase):
    def test_hidden_dock_contact(self):
        from timing import stock_dock_click
        for contact,ok in ((None,True),(10,True),(20,False)):
            self.assertEqual(stock_dock_click(actor=10,contact=contact),ok,contact)
        for field in ("online","constructing","selling","target_warped","capability","own_visible"):
            value = field in ("constructing","selling","target_warped")
            self.assertFalse(stock_dock_click(actor=10,contact=None,**{field:value}),field)

    def test_cashout_candidate(self):
        from timing import cashout_candidate
        view = dict(elapsed=16,observed_cycle=True,sole_miner=True,capability=True,
                    stable_visible_dock=True,outstanding=False)
        for patch in [dict(elapsed=32),dict(observed_cycle=False),dict(sole_miner=False),
                      dict(capability=False),dict(stable_visible_dock=False),dict(outstanding=True)]:
            self.assertFalse(cashout_candidate(9,10,20,**(view|patch)),patch)
        for last,current in [(None,10),(9,None),(8,8),(19,20),(9,0)]:
            self.assertFalse(cashout_candidate(last,current,20,**view),(last,current))
        self.assertTrue(cashout_candidate(9,10,20,**view))

    def test_rotation(self):
        self.assertEqual([turn(0, a, 5) for a in (0, 8192, 16384, 32768)], [0, 6, 12, 25])
        self.assertEqual(turn(65535, 1, 5), 0)
        self.assertEqual(turn(65535, 10000, 0), 0)
        self.assertRaises(ValueError, turn, 1, 2, -1)

    def test_first(self):
        self.assertEqual(first_shot(16, 0, 0, 0), 17)
        self.assertEqual(first_shot(16, 28, 12, 24), 29)
        self.assertEqual(first_shot(16, 65, 12, 24), 65)
        self.assertRaises(ValueError, first_shot, 10, -1, 3, 4)

    def test_burst(self):
        self.assertEqual(schedule(80, 2, 3), [[0, 0], [3, 5], [83, 87]])
        self.assertEqual(schedule(60, 1, 2, start=8), [[8, 8], [68, 70]])
        self.assertEqual(cooldown(50, 2, 0, delays=[9]), (9, 9))
        self.assertEqual(cooldown(50, 2, 1, veteran=.6), (29, 31))
        self.assertRaises(ValueError, schedule, 10, 2, 0)
        self.assertRaises(ValueError, cooldown, 10, 2, 2)

    def test_assign(self):
        for new, expected in [(1, 1), (2, 1), (0, 0)]:
            self.assertEqual(assignment(1, 1, new), expected, new)
        self.assertEqual(assignment(1, 0, 0), 1)
        self.assertEqual(assignment(1, 1, 0, True), 1)

    def test_rank(self):
        data = {'V': dict(Primary='A', ElitePrimary='B', ROT='5', VeteranAbilities='ROF'),
                'General': dict(VeteranROF='.5'), 'A': dict(ROF='40'), 'B': dict(ROF='20')}
        result = profile(data, 'V')
        self.assertEqual([result[i]['windows'][1] for i in (0, 1, 3)],
                         [[40, 42], [20, 21], [10, 11]])

    def test_range(self):
        self.assertEqual(foundation(0, 1, 3, 2, 1280, True), (384, 512, 1280))
        self.assertEqual(foundation(0, 1, 3, 2, 1280, False), (384, 512, 1600))
        self.assertRaises(ValueError, foundation, 0, 0, 1, 0, 1280, True)

    def test_miner(self):
        self.assertEqual(load_interval(2), 19)
        self.assertEqual(observed_bale(16, 32), (36, 51))
        self.assertRaises(ValueError, observed_bale, 32, 32)
        self.assertRaises(ValueError, load_interval, 0)
        ticks = [dict(frame=f, balance=b, unloading=u)
                 for f, b, u in [(0, 0, 0), (1, 0, 1), (17, 0, 0)]]
        row = dict(input=dict(name='lost'), before=ticks[0], after=ticks[-1],
                   steps=[dict(input=dict(op='tick'), before=a, after=b)
                          for a, b in zip(ticks, ticks[1:])])
        self.assertIsNone(deposit_history(row)['paid'])
        ticks[-1]['balance'] = 500
        self.assertEqual(deposit_history(row)['paid'], 17)
