"""Synthetic tests for the offline carrier model. No local assets required."""
import json
from pathlib import Path
import tempfile
import unittest

from carrier import attached, award, board_gate, compare, drone, fatal, progression, radio, recipient


class CarrierTests(unittest.TestCase):
    def test_receiver(self):
        for label, sizes, size, limit, expected in [
            ('equal', [1, 2], 1, 2, 1), ('full', [2, 2], 1, 2, 10),
            ('individual', [], 3, 2, 10), ('fraction', [1.75, 1.75], 2, 2, 1),
            ('no_truncate_sender', [2, 1], 1.1, 2, 10),
            ('zero_sizes', [0] * 4, 1, 1, 1)]:
            with self.subTest(case=label):
                self.assertEqual(radio(4, sizes, size, limit), expected)
        for key in ('warped', 'building', 'parasite', 'controlled', 'controlling', 'other_house'):
            with self.subTest(key=key):
                self.assertEqual(radio(4, [], 1, 1, **{key: True}), 0)
        self.assertEqual(radio(0, [], 1, 1), 0)
        self.assertEqual(radio(4, [], 1, 1, other_house=True, allied=True), 1)
        self.assertRaises(ValueError, radio, 4, [2**32], 1, 1)

    def test_board_after_stop(self):
        for gate in (dict(own=False), dict(moving=True), dict(hover_infantry=True), dict(ready=False)):
            self.assertFalse(board_gate(1, **gate), gate)
        self.assertTrue(board_gate(1))
        self.assertFalse(board_gate(10))

    def test_suppressed_exit(self):
        self.assertEqual(drone('damage', damage=5), ('attached', 0))
        self.assertEqual(drone('damage', damage=6), ('attached', 7))
        self.assertEqual(drone('damage', damage=6, remaining=90), ('attached', 7))
        self.assertEqual(drone('damage', damage=6, own_bite=True), ('attached', 0))
        self.assertEqual(drone('expired', remaining=1), ('removed', 0))
        self.assertEqual(drone('expired', remaining=1, protected=True), ('exit', 0))
        self.assertEqual(drone('expired', remaining=0), ('exit', 0))
        for event in ('teleport', 'sonic'):
            self.assertEqual(drone(event), ('exit', 0))
            self.assertEqual(drone(event, remaining=1), ('removed', 0))
        self.assertRaises(ValueError, drone, 'unknown')

    def test_repair(self):
        self.assertEqual(drone('repair', funds=False), ('attached', 0))
        self.assertEqual(drone('repair', full=True), ('attached', 0))
        self.assertEqual(drone('self_heal'), ('attached', 0))
        self.assertEqual(drone('damage', damage=-1), ('removed', 0))
        for event in ('repair', 'iron_curtain', 'grinder'):
            self.assertEqual(drone(event), ('removed', 0), event)

    def test_timer(self):
        self.assertEqual(attached(99, 99), 'wait')
        self.assertEqual(attached(100, 99, limbo=True), 'wait')
        self.assertEqual(attached(102, 99), 'trigger')
        self.assertEqual(attached(54, 99, fatal_hit=True), 'trigger')
        self.assertEqual(attached(54, 99, fatal_hit=True, limbo=True), 'silent')
        self.assertEqual(attached(102, 99, removed=True), 'silent')

    def test_fatal(self):
        data = {'V': dict(gunner='yes', weapon1='A', weapon3='B', deathweapon='C'),
                'R': dict(ifvmode='2'), 'A': {}, 'B': dict(suicide='yes', damage='90'),
                'C': dict(damage='12'), 'P': dict(primary='D', explodes='yes'),
                'D': dict(warhead='W', damage='6'), 'W': dict(ivanbomb='yes'),
                'CombatDamage': dict(ivandamage='11')}
        self.assertIsNone(fatal(data, 'V')['death'])
        self.assertEqual(fatal(data, 'V', 'R')['effect'], 12)
        self.assertEqual(fatal(data, 'P')['effect'], 11)
        self.assertRaises(KeyError, fatal, data, 'V', 'unknown')

    def test_chopped_rank(self):
        self.assertEqual(award(0, 900, 900, 3, 2), 0x3EAAAAAA)
        self.assertEqual(award(0, 0, 1, 3, 2), 0x40000000)
        self.assertEqual(award(0x3F000000, 900, -700, 3, 2), 0x3F000000)
        self.assertEqual(award(0x3F000000, 900, -700, 3, 2, native_add=True), 1047954621)
        self.assertRaises(ValueError, award, 0, 1, 2, 0, 2)
        ranks = progression(600, [(600, 0, False)] * 7)
        self.assertEqual([rank for _, rank in ranks], [0, 0, 0, 1, 1, 1, 3])
        self.assertEqual(progression(600, [(600, 3, True), (600, 3, False)]), [(0, 0), (1, 1)])

    def test_kill_credit(self):
        can = {'carrier': True, 'rider': True, 'untrained': False}
        self.assertEqual(recipient('carrier', can), 'carrier')
        self.assertEqual(recipient('rider', can, 'carrier'), 'carrier')
        self.assertEqual(recipient('rider', can, 'untrained'), 'rider')
        self.assertIsNone(recipient('untrained', can))

    def test_oracle_mismatch_is_preserved(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            inp = dict(capacity=1, cargo_sizes=[], passenger_size=1, size_limit=1)
            (path / 'unit_transport_can_enter.json').write_text(json.dumps(
                dict(rows=[dict(input=inp, reply=10)])))
            hist = dict(start_bits=0, cost=1, points=3, ratio=3, cap=2)
            (path / 'veterancy_add.json').write_text(json.dumps(
                [dict(input=hist, result_bits='3f800000')]))
            result = compare(path)
            self.assertEqual(result['unit_transport_can_enter']['errors'][0]['inputs'], inp)
            self.assertEqual(result['veterancy_add']['match'], 1)
