"""Synthetic ablation panels. No external inputs or engine subprocess."""
import unittest
from paired_outcomes import report, summary


def arm(i, status, frames=13501, value=0):
    return dict(index=i, frames=frames, outcome=status, score=0,
                milestones={13500:dict(p1=dict(spent=value), p2=dict(spent=300-value))})


TRIAL = dict(opponent="native-vera", own=9, map="synthetic", shroud=True)


class PairedOutcomes(unittest.TestCase):
    def test_timeout_is_neither_a_win_nor_a_loss_and_snapshots_match(self):
        pairs = [[arm(0,"loss",5000,200), arm(1,"timeout",20000,600)],
                 [arm(2,"timeout",value=50), arm(3,"timeout",value=0)]]
        data = report([(TRIAL,pairs)], True)
        self.assertEqual(data["per_arm"], 2)
        self.assertEqual(data["win_rate_delta"], 0)
        self.assertEqual(data["transition"], {"loss->timeout":1,"timeout->timeout":1})
        self.assertEqual(data["nonwin_frames_delta"], 7500)
        point = data["milestones"][13500]
        self.assertEqual(point["pairs"],1)
        self.assertEqual(point["p1"]["spent"]["median_delta"],-50)
        self.assertEqual(point["p2"]["spent"]["median_delta"],50)
        self.assertEqual(data["strata"]["own"]["9"]["per_arm"], 2)

    def test_finished_at_milestone_is_excluded_and_wins_do_not_mean_longer_survival(self):
        pairs = [[arm(0,"timeout"),arm(1,"win",13500)],
                 [arm(2,"win",10000),arm(3,"win")]]
        data = summary([(TRIAL,pairs)])
        self.assertEqual(data["win_rate_delta"], .5)
        self.assertEqual(data["milestones"], {})
        self.assertIsNone(data["nonwin_frames_delta"])

    def test_no_implicit_replacement_of_missing_sides_and_errors(self):
        self.assertEqual(report([],True)["per_arm"], 0)
        with self.assertRaises(ValueError):
            report([],False)
        pair=[arm(1,"win"),arm(2,"invalid")]
        for incomplete in [[pair],[pair,[]],[pair,pair]]:
            with self.assertRaises(ValueError):
                summary([(TRIAL,incomplete)])
