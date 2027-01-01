# SPDX-License-Identifier: GPL-3.0-only
"""Synthetic map geometry, independent of game data and match recordings."""

import unittest

from terrain import BLOCK, BRIDGE, TRACK, WATER, behind_cliff, classify


class CliffTerrain(unittest.TestCase):
    def test_offsets_and_height_threshold(self):
        expected = {(0, -1), (-1, 0), (2, 2), (1, 1), (-1, 1), (1, -1)}
        for x in range(-2, 3):
            for y in range(-2, 3):
                for z in (5, 6, 7):
                    tiles = {(12 + x, 8 + y): ("unused", 0, z)}
                    self.assertEqual(behind_cliff(tiles, 12, 8, 2), z >= 6 and (x, y) in expected)

    def test_ground_water_and_roads(self):
        rules = {k: {"track": "100%", "foot": "100%"} for k in ("Clear", "Beach", "Ice", "Road")}
        rules["Water"] = {"track": "0%", "foot": "0%"}
        for i in (0, 1, 9, 10):
            with self.subTest(i=i):
                self.assertTrue(classify((i, 0), 255, [], rules) & (TRACK | WATER))
                self.assertEqual(classify((i, 0), 255, [], rules, cliff=True), BLOCK)
        self.assertTrue(classify((11, 0), 255, [], rules, cliff=True) & TRACK)

    def test_overlay_override_and_bridge(self):
        names = ["tiles"] * 25
        rules = {"tiles": {"nousetilelandtype": "yes", "land": "Road"}}
        self.assertEqual(classify((11, 0), 0, names, rules, cliff=True), BLOCK)
        self.assertEqual(classify((9, 0), 24, names, rules, cliff=True), WATER | BRIDGE)
