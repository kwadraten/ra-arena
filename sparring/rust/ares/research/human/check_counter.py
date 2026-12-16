"""Synthetic host-boundary counterexamples and optional YR INI checks for COUNTER.md."""
from argparse import ArgumentParser
from dataclasses import dataclass, replace
from pathlib import Path
import sys
import unittest

from check_hypotheses import read


def ground_gate(dx, dy, *, visible=True, combat=True, temporal=False, attack=True):
    return 0 < max(abs(dx), abs(dy)) <= 5 and visible and combat and not temporal and attack


@dataclass(frozen=True)
class Trace:
    age: int
    ttl: int
    legal_sighting: bool = True
    ground_visible: bool = True
    contact_now: bool = False
    attack_offered: bool = False
    engaged_vehicle: bool = False
    order_offered: bool = False
    safe: bool = False
    spent: bool = False
    already_in_range: bool = False


def mirage(t):
    if t.ttl < 1 or t.age < 0:
        raise ValueError("invalid time")
    if t.contact_now:
        return "score-attack" if t.attack_offered else "avoid"
    if not t.legal_sighting or t.age >= t.ttl:
        return "unknown"
    if not t.ground_visible:
        return "uncertain-route"
    if (t.engaged_vehicle and t.order_offered and t.already_in_range
            and t.safe and not t.spent):
        return "score-once"
    return "avoid"


def rear(*, visible_thief, compatible, responder, eta, entry, doorway):
    if not (visible_thief and compatible):
        return "hold"
    if responder and eta < entry:
        return "intercept"
    return "cover-exit" if doorway else "alert"


def shift(*, alt, legal_move, goal, crossing, blocked):
    if alt or not legal_move or not goal or not crossing or blocked:
        return "decline"
    return "try-move"


class CounterTests(unittest.TestCase):
    def test_ground(self):
        self.assertTrue(ground_gate(-5, 5))
        for x, y in [(0, 0), (6, 0), (7, 0), (9, 0)]:
            self.assertFalse(ground_gate(x, y))
        for override in [dict(combat=False), dict(visible=False), dict(temporal=True), dict(attack=False)]:
            self.assertFalse(ground_gate(1, 2, **override))

    def test_no_tree_or_probe(self):
        t = Trace(1, 3)
        self.assertEqual(mirage(t), "avoid")
        self.assertEqual(mirage(replace(t, legal_sighting=False)), "unknown")
        self.assertEqual(mirage(replace(t, ground_visible=False)), "uncertain-route")
        self.assertEqual(mirage(replace(t, age=3)), "unknown")
        self.assertEqual(mirage(replace(t, contact_now=True, attack_offered=True)), "score-attack")
        with self.assertRaises(ValueError):
            mirage(replace(t, age=-1))

    def test_no_repeat(self):
        t = Trace(1, 3, engaged_vehicle=True, safe=True, order_offered=True, already_in_range=True)
        self.assertEqual(mirage(t), "score-once")
        for key in ("engaged_vehicle", "safe", "order_offered", "already_in_range"):
            self.assertEqual(mirage(replace(t, **{key: False})), "avoid")
        self.assertEqual(mirage(replace(t, spent=True)), "avoid")

    def test_rear(self):
        state = dict(visible_thief=True, compatible=True, responder=True, eta=4, entry=5, doorway=True)
        self.assertEqual(rear(**state), "intercept")
        self.assertEqual(rear(**(state | dict(eta=5))), "cover-exit")
        self.assertEqual(rear(**(state | dict(compatible=False))), "hold")
        self.assertEqual(rear(**(state | dict(visible_thief=False))), "hold")

    def test_alt_unsupported(self):
        state = dict(alt=False, legal_move=True, goal=True, crossing=True, blocked=False)
        self.assertEqual(shift(**state), "try-move")
        for key, value in state.items():
            self.assertEqual(shift(**(state | {key: not value})), "decline")


def audit(path):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
    import atlas
    rules = atlas.parse(read(path))[0]
    detectors = {k: int(v.get("detectdisguiserange", 0)) for k, v in rules.items()
                 if v.get("detectdisguise", "").lower() == "yes"}
    def attr(codes, field):
        return [rules[k].get(field, "").lower() for k in codes.split()]
    facts = [
        attr("MGTK", "disguisewhenstill") == ["yes"],
        attr("MirageGun MirageGunE", "range") == ["7", "9"],
        attr("MirageGun MirageGunE", "revealonfire") == ["no", "no"],
        attr("MirageWH", "infdeath") == ["4"],
        attr("HTNK MTNK LTNK HTK HARV CMIN", "crusher") == ["yes"] * 6,
        attr("FV TELE DRON YTNK", "crusher") == ["no"] * 4,
        attr("TANY BORIS YURIPR BRUTE DESO", "crushable") == ["no"] * 5,
        not any(v.get("vehiclethief", "").lower() == "yes" for v in rules.values()),
        detectors.get("DOG") == detectors.get("ADOG") == 0,
        detectors.get("NAPSIS") == 15,
    ]
    print("detectors", detectors, "checks", facts)
    if not all(facts):
        raise ValueError("INI differs from documented assumptions")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--rules", type=Path)
    args = parser.parse_args()
    if args.rules:
        audit(args.rules)
    else:
        print("SKIP optional INI checks without --rules")
    unittest.main(argv=[sys.argv[0]])
