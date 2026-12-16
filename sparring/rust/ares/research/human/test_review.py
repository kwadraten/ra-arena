"""Synthetic, offline tests for review.py."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from review import audit, game, moves


def sample(step, stock='', *, cash=400, enemies=0, orders='', queue='', **extra):
    frame = step * 16
    tsv = f'{frame}\t{cash}\t{stock}\t\t{orders}\t0\t{enemies}\t0\t{queue}\t0'
    trace = dict(frame=frame, publicTimers=0, requests=[], combat=[])
    return tsv, json.dumps({**trace, **extra})


def review(*pairs):
    return audit(*zip(*pairs))


class ReviewTests(unittest.TestCase):
    def test_factory_returns_while_miner_deploys(self):
        data = review(sample(0, 'YAWEAP SMIN'),
                      sample(1, 'YAREFN', queue='YAPOWR-5', cash=230),
                      sample(2, 'YAREFN YAWEAP'))
        self.assertEqual([(x['frame'], x['group'], x['new']) for x in data['stock_changes']],
                         [(16, 'factory', 0), (32, 'factory', 1)])
        self.assertEqual(data['stock_changes'][0]['queues'], ['YAPOWR-5'])
        self.assertIsNone(data['factory_low_hp_samples'])

    def test_paired_records_and_no_implied_success(self):
        data = review(sample(0, orders='produce-NAMISL', publicTimers=1),
                      sample(1, orders='repair-NAWEAP', cash=30,
                             ledger={'assets': [['NAWEAP', 0, 0, 80], ['YAWEAP', 4, 7, 60]],
                                     'balance': 30}),
                      sample(2, combat=['HTNK:attack:SREF', 'ZEP:move']))
        self.assertEqual(data['factory_low_hp_samples'], {'samples': 1, 'gt0': 1})
        self.assertEqual(data['factory_wrench_orders'], [16])
        self.assertEqual(data['first_timer'], 0)
        self.assertEqual(data['openings']['NAMISL'], 0)
        self.assertEqual(data['end']['offensive'], 0)
        self.assertEqual(data['first_target'], {'SREF': 32})

    def test_persistent_route_only_after_contact_and_reset(self):
        def path(i):
            return sample(i, requests=[f'r:{i}:march:a:5:8', f'r:{i}:attack_march:b:6:8'])
        trail = [path(i) for i in range(1, 33)]
        self.assertFalse(review(path(0), *trail)['check_search'])
        self.assertFalse(review(sample(0, enemies=1), *trail[:-1])['check_search'])
        self.assertTrue(review(sample(0, enemies=1), *trail)['check_search'])
        self.assertFalse(review(sample(0, enemies=1), *trail, sample(33, enemies=1))['check_search'])

    def test_windows_are_order_groups_not_distinct_enemy_counts(self):
        data = review(*[
            sample(i, 'GACNST GATECH GAWEAP NAWEAP' if i < 2 else 'GAWEAP',
                   cash=2000 if i else 1999,
                   combat=['MTNK:attack:SREF'] * 2 if i in (0, 16, 33) else [])
            for i in range(34)])
        self.assertEqual(data['lab_yard_samples'], 2)
        self.assertEqual(data['lab_cash_ge_2000'], 1)
        self.assertEqual(data['peak_factories'], 2)
        self.assertEqual(data['siege_order_windows'],
                         [{'first': 0, 'last': 256, 'orders': 4},
                          {'first': 528, 'last': 528, 'orders': 2}])

    def test_many_destinations_and_variable_counts(self):
        data = review(sample(0, enemies=2), *[
            sample(i, requests=[f'r:{i}:march:u:{i}:9']) for i in range(1, 170)])
        self.assertEqual(data['tail_routes'], 150)
        self.assertEqual(data['tail_top4'], 4)
        self.assertFalse(data['check_search'])
        self.assertEqual(list(moves(['r:3:superweapon:foo:8:7'])), [])
        with self.assertRaises(ValueError):
            list(moves(['r:3:march:u:512:0']))

    def test_reject_time_jumps_and_mismatched_streams(self):
        with self.assertRaises(ValueError):
            review(sample(0), sample(2))
        with self.assertRaises(ValueError):
            audit([sample(0)[0]], [])
        with self.assertRaises(ValueError):
            audit([], [])
        with self.assertRaises(ValueError):
            review(sample(0, ledger={'balance': 3}))

    def test_invalid_is_not_a_loss_and_truncated_tail_is_not_accepted(self):
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            info = dict(outcome='invalid', side=0, map='sample', swap=True, seed=1, frames=32)
            (d/'summary.json').write_text(json.dumps(info), encoding='utf-8')
            self.assertEqual(game(d), info)
            info['outcome'] = 'timeout'
            (d/'summary.json').write_text(json.dumps(info), encoding='utf-8')
            tsv, trace = sample(0, cash=-1)
            (d/'ares.tsv').write_text(tsv, encoding='utf-8')
            (d/'ares.jsonl').write_text(trace, encoding='utf-8')
            with self.assertRaisesRegex(ValueError, 'tail'):
                game(d)
            info['frames'] = 16
            (d/'summary.json').write_text(json.dumps(info), encoding='utf-8')
            self.assertEqual(game(d)['low_cash_frames_before_10k'], 0)


if __name__ == '__main__':
    unittest.main()
