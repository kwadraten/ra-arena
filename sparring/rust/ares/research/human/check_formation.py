"""Deterministic synthetic RTS board exercises for FORMATION.md, standard library only."""
from collections import deque
from dataclasses import dataclass
from itertools import product
import unittest


@dataclass(frozen=True)
class Board:
    width: int
    height: int
    blocked: frozenset = frozenset()

    def valid(self, pos):
        x, y = pos
        return 0 <= x < self.width and 0 <= y < self.height and pos not in self.blocked

    def steps(self, start, end):
        if not self.valid(start) or not self.valid(end):
            return None
        queue = deque([(start, 0)])
        seen = {start}
        while queue:
            pos, distance = queue.popleft()
            if pos == end:
                return distance
            x, y = pos
            for p in ((x+1, y), (x-1, y), (x, y+1), (x, y-1)):
                if self.valid(p) and p not in seen:
                    seen.add(p)
                    queue.append((p, distance+1))
        return None

    def place(self, footprint):
        if not footprint or any(not self.valid(p) for p in footprint):
            raise ValueError("empty, occupied or outside")
        return Board(self.width, self.height, self.blocked.union(footprint))


OPEN = Board(13, 9)
NARROW = Board(13, 9, frozenset((6, y) for y in range(9) if y != 4))
EDGE = ((10, 2), (10, 4), (10, 6))
COLUMN = tuple((6-i, 4) for i in range(6))
FRONT = tuple((6, y) for y in range(1, 7))
BOX = tuple((x, y) for x in (5, 6) for y in (2, 4, 6))


def covered(board, slots, objectives, radius=5):
    """Count unique legal game slots with at least one possible interaction."""
    if len(set(slots)) != len(slots) or any(not board.valid(p) for p in slots):
        return None
    return sum(any((x-a)**2+(y-b)**2 <= radius**2 for a, b in objectives)
               for x, y in slots)


def wave(hp, allocation, points=50):
    """Abstract simultaneous HP tokens. Return completions, effective points, excess."""
    if len(hp) != len(allocation) or any(n < 0 for n in (*hp, *allocation)):
        raise ValueError("invalid wave")
    used = [min(h, n*points) for h, n in zip(hp, allocation)]
    return (sum(h > 0 and h == u for h, u in zip(hp, used)),
            sum(used), sum(allocation)*points - sum(used))


def reserve(hp, tokens, points=50):
    assigned = [0] * len(hp)
    for i, h in enumerate(hp):
        assigned[i] = min(tokens, (h + points - 1) // points)
        tokens -= assigned[i]
    return assigned


def modes(scores, margin):
    """Compare a signed decision score with a dead band; count reversals."""
    state, flips = 1, 0
    for score in scores:
        if state * score < -margin:
            flips += 1
            state = -state
    return flips


def timeline(distances, speeds, wait_budget):
    if any(d < 0 for d in distances) or any(v < 1 for v in speeds):
        raise ValueError("invalid travel")
    arrivals = [(d + v - 1)//v for d, v in zip(distances, speeds, strict=True)]
    if not arrivals or wait_budget < 0:
        raise ValueError("missing group or negative wait")
    release = min(max(arrivals), min(arrivals) + wait_budget)
    return release, sum(t <= release for t in arrivals)


def cases():
    return {
        "F01/F04 no wait": timeline([8, 8, 8, 8], [2, 2, 1, 1], 0),
        "F01/F04 bounded wait": timeline([8, 8, 8, 8], [2, 2, 1, 1], 4),
        "F02 board": [covered(OPEN, group, EDGE) for group in (COLUMN, FRONT, BOX)],
        "F03 passage": [covered(NARROW, group, EDGE) for group in (COLUMN, FRONT, BOX)],
        "F05 changes": [modes([1, -1, 2, -2, 1, -5], m) for m in (0, 2)],
        "F07 full focus": wave([60, 100, 140], [6, 0, 0]),
        "F07 even": wave([60, 100, 140], [2, 2, 2]),
        "F07 reserve": wave([60, 100, 140], reserve([60, 100, 140], 6)),
        "F07 counterexample": wave([220, 50, 50], reserve([220, 50, 50], 6)),
        "F07 alternative": wave([220, 50, 50], [4, 1, 1]),
        "F09/F10 route": [b.steps((1, 4), (11, 4)) for b in
                          (OPEN, OPEN.place({(6, 4)}), NARROW.place({(6, 4)}))],
    }


class Formation(unittest.TestCase):
    def test_expected_pairs(self):
        expected = {
            "F01/F04 no wait": (4, 2),
            "F01/F04 bounded wait": (8, 4),
            "F02 board": [2, 6, 6],
            "F03 passage": [2, None, None],
            "F05 changes": [5, 1],
            "F07 full focus": (1, 60, 240),
            "F07 even": (2, 260, 40),
            "F07 reserve": (2, 260, 40),
            "F07 counterexample": (2, 270, 30),
            "F07 alternative": (2, 300, 0),
            "F09/F10 route": [10, 12, None],
        }
        actual = cases()
        self.assertEqual(actual.keys(), expected.keys())
        for name, result in actual.items():
            with self.subTest(scenario=name):
                self.assertEqual(result, expected[name])

    def test_wait_is_bounded(self):
        self.assertEqual(timeline([4, 100], [1, 1], 3), (7, 1))
        self.assertEqual(timeline([4, 4], [1, 1], 3), (4, 2))
        with self.assertRaises(ValueError):
            timeline([], [], 0)
        for distances, speeds in (([1], []), ([-1], [1]), ([2], [0])):
            with self.assertRaises(ValueError):
                timeline(distances, speeds, 2)

    def test_dead_band_allows_large_changes(self):
        self.assertEqual(modes([-3, 3, -3, 3], 2), 4)
        self.assertEqual(modes([2, -2, 2], 2), 0)

    def test_duplicate_or_invalid_slots_rejected(self):
        for group in (((1, 1), (1, 1)), ((-1, 0),), ((6, 5),)):
            self.assertIsNone(covered(NARROW, group, EDGE), group)
        self.assertEqual(covered(OPEN, FRONT, ()), 0)

    def test_horizontal_reflection(self):
        def reflect(group):
            return tuple((12-x, y) for x, y in group)
        for board, group in product((OPEN, NARROW), (COLUMN, FRONT, BOX)):
            self.assertEqual(covered(board, group, EDGE),
                             covered(board, reflect(group), reflect(EDGE)), (board, group))

    def test_budget_and_conservation(self):
        for hp in product((0, 1, 50, 99, 101), repeat=3):
            for count in range(9):
                allocation = reserve(hp, count)
                done, used, excess = wave(hp, allocation)
                self.assertLessEqual(sum(allocation), count, (hp, count))
                self.assertEqual(used+excess, sum(allocation)*50, (hp, count))
                self.assertLessEqual(used, sum(hp), (hp, count))
                self.assertLessEqual(done, sum(h > 0 for h in hp), (hp, count))

    def test_finish_small_hp_first(self):
        self.assertEqual(wave([50, 50, 220], reserve([50, 50, 220], 6)), (2, 300, 0))
        self.assertEqual(wave([300, 300, 300], [6, 0, 0]), (1, 300, 0))
        self.assertEqual(wave([300, 300, 300], [2, 2, 2]), (0, 300, 0))

    def test_exit_blocked_then_recovered(self):
        exit_cell, rally = (1, 4), (11, 4)
        self.assertIsNone(OPEN.place({exit_cell}).steps(exit_cell, rally))
        self.assertIsNone(NARROW.place({(6, 4)}).steps(exit_cell, rally))
        self.assertEqual(NARROW.place({(4, 0)}).steps(exit_cell, rally), 10)
        self.assertEqual(NARROW.steps(exit_cell, rally), 10)
        with self.assertRaises(ValueError):
            NARROW.place({(6, 5)})


if __name__ == "__main__":
    for name, values in cases().items():
        print(name, values)
    unittest.main(verbosity=2)
