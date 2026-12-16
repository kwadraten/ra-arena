import unittest
from spatial import adjacent, cursor_origin, footprint, line_walk, plain_site, route_cost


class SpatialTests(unittest.TestCase):
    def test_even_center_and_signed_wrap(self):
        self.assertEqual(cursor_origin((10, 20), "4x4"), [9, 19])
        self.assertEqual(cursor_origin((0, 0), "4x3"), [-1, -1])
        self.assertEqual(cursor_origin((65535, 65535), "4x3"), [-2, -2])
        with self.assertRaises(ValueError):
            footprint("5x4")

    def test_sparse_and_bib_masks(self):
        full, block = footprint("3x3Refinery", (3, 4), True)
        self.assertEqual((len(full), len(block)), (8, 5))
        self.assertNotIn((5, 5), full)
        self.assertNotIn((4, 5), block)
        self.assertIn((4, 6), block)
        self.assertEqual(footprint("0x0"), (set(), set()))

    def test_build_uses_full_footprint(self):
        occupy, block = footprint("5x3", (2, 2), True)
        self.assertEqual((len(occupy), len(block)), (15, 12))
        self.assertTrue(plain_site((2, 2), "5x3", occupy, set()))
        self.assertFalse(plain_site((2, 2), "5x3", occupy, {(6, 3)}))
        self.assertFalse(plain_site((2, 2), "5x3", block, set()))

    def test_adjacency_uses_rect_ring_and_actual_providers(self):
        for cell, answer in [((7, 7), True), ((6, 7), False), ((14, 14), True),
                             ((14, 15), False), ((10, 10), False)]:
            with self.subTest(cell=cell):
                self.assertEqual(adjacent((10, 10), "2x2", 2, {cell}), answer)
        self.assertFalse(adjacent((10, 10), "2x2", -1, {(9, 10)}))

    def test_route_reopens_and_depends_on_terrain(self):
        tiles = {(1, 1): "a", (2, 1): "b", (3, 1): "a"}
        def path(factor, occupied):
            return route_cost((1, 1), (3, 1), tiles, {"a": 1, "b": factor}, occupied)
        self.assertIsNone(path(0, set()))
        self.assertIsNone(path(1, {(2, 1)}))
        self.assertEqual(path(.5, set()), 3)

    def test_stock_building_is_not_a_wall(self):
        src, dst = (128, 128, 0), (1152, 128, 0)
        cells = {(1, 0): {"building": True}, (2, 0): {"wall": True}}
        self.assertIsNone(line_walk(src, dst, cells, True)[1])
        self.assertEqual(line_walk(src, dst, cells, walls=True)[1], (2, 0))
        self.assertIsNone(line_walk(src, (640, 128, 0), cells, walls=True)[1])
        cells[(1, 0)]["level"] = 4
        self.assertEqual(line_walk(src, dst, cells, True)[1], (1, 0))
        cells[(1, 0)]["level"] = 3
        self.assertIsNone(line_walk(src, dst, cells, True)[1])
