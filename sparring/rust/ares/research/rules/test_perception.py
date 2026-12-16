import unittest
from perception import adjacent, contact, move_goal, observed_phases, oracle


class PerceptionTest(unittest.TestCase):
    def test_click(self):
        self.assertEqual(move_goal(), "object")
        self.assertEqual(move_goal(force=True), "object")
        self.assertEqual(move_goal(infantry=True, force=True), "nearby")
        for flag in (dict(no_move=True), dict(mapped=False), dict(reachable=False)):
            self.assertEqual(move_goal(**flag), "nearby")

    def test_disguise(self):
        self.assertFalse(contact(disguised=True, sensed=True))
        self.assertTrue(contact(disguised=True, detected=True))
        self.assertFalse(contact(ground=False, detected=True))
        self.assertFalse(contact(visual=5))
        self.assertFalse(contact(cloaked=True, detected=True))

    def test_patrol(self):
        for f in range(16):
            self.assertTrue(any(adjacent(t, (1, -1), "enemy") for t in (f, f+1)))
            self.assertFalse(adjacent(f, (0, 0), "enemy"))
            self.assertFalse(adjacent(f, (1, 0), "allied_then_enemy"))
        self.assertEqual(observed_phases(20), 16)
        self.assertEqual(observed_phases(6), 6)
        self.assertEqual(observed_phases(0), 0)

    def test_native(self):
        rows=list(oracle())
        self.assertEqual(len(rows), 48)
        self.assertEqual([(k,a,b) for k,a,b in rows if a != b], [])
