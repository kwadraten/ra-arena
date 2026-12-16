"""Synthetic branch filters, never gameplay commands. See BRUTAL.md."""
from dataclasses import dataclass, replace
import unittest


@dataclass(frozen=True)
class Snapshot:
    threats: tuple[str, ...] = ()
    windows_without_progress: int = 0
    mobile_escorts: int = 0
    home_safe: bool = False
    corridor: bool = False
    funds: int = 0  # spendable after survival reserve
    spare_power: int = 0
    offers: tuple[str, ...] = ()
    urgent_deadline: int = 0
    delivery: int = 0


def branch(s):
    if min(s.mobile_escorts, s.windows_without_progress, s.funds,
           s.urgent_deadline, s.delivery) < 0:
        raise ValueError("bad observation")
    if not s.home_safe:
        return "local-intercept" if set(s.threats) & {"ENGINEER", "GGI", "E1"} else "home"
    if not s.corridor or s.mobile_escorts < 2:
        return "regroup"
    if "SREF" not in s.threats and s.windows_without_progress < 2:
        return "observe"
    if s.delivery >= s.urgent_deadline:
        return "hold-line"
    for option, price, power in [("TELE", 1000, 0), ("V3", 800, 0), ("SREF", 1200, 0),
                                 ("GATECH", 2000, 100), ("YATECH", 2000, 100),
                                 ("NATECH", 2000, 100)]:
        if option in s.offers:
            if s.spare_power < power:
                return "power-first"
            return option if s.funds >= price else "reserve"
    return "missing-prerequisite"


def transport(*, board, unload, loaded, safe, target, arrived):
    if not safe or not target:
        return "abort"
    if not loaded:
        return "board" if board else "walk-or-wait"
    if not arrived:
        return "transit"
    return "unload" if unload else "alternate-site"


def flank(direct, side, deadline, escort_absent, eligible):
    if deadline < 0 or any(n is not None and n < 0 for n in (direct, side)):
        raise ValueError("negative travel")
    if not eligible or not escort_absent:
        return "defer"
    if side is not None and side < deadline:
        return "side"
    return "direct" if direct is not None and direct < deadline else "defer"


class Brutal(unittest.TestCase):
    def test_B01_B02_contact_does_not_equal_push(self):
        for threats, decision in [((), "home"), (("ENGINEER",), "local-intercept"),
                                  (("GGI",), "local-intercept"), (("MTNK",), "home")]:
            with self.subTest(threats=threats):
                self.assertEqual(branch(Snapshot(threats)), decision)

    def test_B03_B04_B05_transition(self):
        base = Snapshot(("SREF",), 0, 2, True, True, 1000, 65, ("TELE",), 90, 80)
        for change, expected in [
                ({"mobile_escorts": 1}, "regroup"), ({"corridor": False}, "regroup"),
                ({"funds": 999}, "reserve"), ({"delivery": 90}, "hold-line"),
                ({"offers": ()}, "missing-prerequisite"), ({"threats": ()}, "observe"),
                ({"threats": (), "windows_without_progress": 2}, "TELE"),
                ({"offers": ("GATECH",), "funds": 2000}, "power-first"),
                ({"offers": ("GATECH",), "funds": 2000, "spare_power": 100}, "GATECH"),
                ({"offers": ("V3",)}, "V3"), ({"offers": ("SREF",), "funds": 1200}, "SREF"),
                ({}, "TELE")]:
            with self.subTest(change=change):
                self.assertEqual(branch(replace(base, **change)), expected)
        with self.assertRaises(ValueError):
            branch(replace(base, funds=-1))

    def test_B06_flank(self):
        for args, result in [((4, 8, 9, True, True), "side"), ((4, 9, 9, True, True), "direct"),
                             ((None, 9, 9, True, True), "defer"), ((4, 8, 9, False, True), "defer"),
                             ((4, 8, 9, True, False), "defer")]:
            with self.subTest(args=args):
                self.assertEqual(flank(*args), result)
        with self.assertRaises(ValueError):
            flank(-1, 3, 4, True, True)

    def test_B07_transport(self):
        args = dict(board=True, unload=True, loaded=True, safe=True, target=True, arrived=True)
        for change, result in [({"loaded": False}, "board"),
                               ({"loaded": False, "board": False}, "walk-or-wait"),
                               ({"arrived": False}, "transit"), ({"unload": False}, "alternate-site"),
                               ({"target": False}, "abort"), ({"safe": False}, "abort"), ({}, "unload")]:
            with self.subTest(change=change):
                self.assertEqual(transport(**(args | change)), result)


if __name__ == "__main__":
    unittest.main()
