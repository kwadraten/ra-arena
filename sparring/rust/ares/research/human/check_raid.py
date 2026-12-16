"""Reproduce RAID.md toy windows. No command generation or engine emulation."""
from dataclasses import dataclass, replace
import unittest


@dataclass(frozen=True)
class Window:
    arrival: int
    action: int
    exit: int
    closes: int
    value: int
    cost: int
    seen: bool = True
    clear: bool = True

    def profitable(self):
        if min(self.arrival, self.action, self.exit, self.closes, self.value, self.cost) < 0:
            raise ValueError("negative interval or credit")
        return (self.seen and self.clear and self.value > self.cost and
                self.arrival + self.action + self.exit < self.closes)


def split(pool, locked, keep, need, window, *, divergent):
    """pool is for one front, all actors interchangeable and already screened."""
    if keep < 0 or need <= 0:
        raise ValueError("invalid count")
    free = sorted(set(pool) - set(locked))
    if not divergent or not window.profitable() or len(free) - need < keep:
        return ()
    return tuple(free[:need])


def respond(fronts, pool, locked, keep):
    """Process distinct emergencies once, avoid assigning the same defender twice."""
    chosen = {}
    for name, demand, window in sorted(fronts, key=lambda f: (f[2].closes, -f[2].value, f[0])):
        if name in chosen:
            raise ValueError("duplicate front")
        group = split(pool, locked, keep, demand, window, divergent=True)
        chosen[name] = group
        locked = set(locked).union(group)
    return chosen


def peel(attackers, locked, window, hp, hit, volleys, *, ordinary, grounded,
         crushable, layer_match, exit_observed):
    if min(hp, hit, volleys) <= 0:
        raise ValueError("invalid focus budget")
    if not all([ordinary, grounded, crushable, layer_match, exit_observed]):
        return ()
    keep = (hp + hit * volleys - 1) // (hit * volleys)
    return split(attackers, locked, keep, 1, window, divergent=True)


class RaidTest(unittest.TestCase):
    def setUp(self):
        self.gap = Window(6, 3, 5, 15, 300, 200)
        self.pool = [5, 3, 1, 6, 3, 2, 4]

    def test_split(self):
        self.assertEqual(split(self.pool, [1], 2, 3, self.gap, divergent=True), (2, 3, 4))
        self.assertFalse(split(self.pool, [1], 3, 3, self.gap, divergent=True))
        self.assertFalse(split(self.pool, [], 2, 3, self.gap, divergent=False))

    def test_break_off(self):
        for change in (dict(seen=False), dict(clear=False), dict(value=200), dict(closes=14)):
            self.assertFalse(replace(self.gap, **change).profitable())
        with self.assertRaises(ValueError):
            replace(self.gap, cost=-1).profitable()

    def test_defend(self):
        fronts = [("outer", 3, self.gap), ("inner", 2, replace(self.gap, action=1, closes=13))]
        self.assertEqual(respond(fronts, self.pool, [1], 1), {"inner": (2, 3), "outer": ()})
        self.assertEqual(respond(fronts, self.pool, [], 1), {"inner": (1, 2), "outer": (3, 4, 5)})

    def test_one_only(self):
        flags = dict(ordinary=True, grounded=True, crushable=True, layer_match=True, exit_observed=True)
        self.assertEqual(peel([8, 9, 7, 8], [], self.gap, 180, 30, 3, **flags), (7,))
        self.assertFalse(peel([8, 9, 7], [], self.gap, 181, 30, 3, **flags))
        for key in flags:
            self.assertFalse(peel([8, 9, 7], [], self.gap, 180, 30, 3, **{**flags, key: False}))


if __name__ == "__main__":
    unittest.main()
