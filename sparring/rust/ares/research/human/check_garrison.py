"""Offline YR occupancy audit and synthetic decisions. See GARRISON.md."""
from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
from pathlib import Path
import struct
import sys
import unittest

from check_hypotheses import read
from check_openings import MAPS


def intervals(rof, occupants, factor):
    """Ordinary completed burst, no rank/house modification, jitter 0..2."""
    if not 1 <= occupants <= 20 or not 1 <= rof <= 1000 or not 0.1 <= factor <= 10:
        raise ValueError("invalid combat parameters")
    f32 = struct.unpack("<f", struct.pack("<f", factor))[0]
    return tuple(int(((rof + j) // occupants) / f32) for j in range(3))


def admit(occupier, side, health, filled, capacity, *, committed, moving_required, safe):
    """Conservative visible percent filter. Does not replace the authoritative entry test."""
    if not 0 <= filled <= capacity <= 100 or not 0 <= health <= 100:
        raise ValueError("bad public state")
    if not occupier or side not in ("own", "neutral") or filled == capacity:
        return "ineligible"
    if health <= 25 or not safe:
        return "hold-outside"
    if committed or moving_required:
        return "reserve"
    return "garrison"


def shelter(transport, *, loaded, eligible, own, entry_offer, exit_offer, need_exit):
    if not own or not eligible or transport not in ("NATBNK", "carrier"):
        return "outside"
    if loaded:
        return "unload" if need_exit and exit_offer else "hold"
    if not entry_offer or need_exit:
        return "outside"
    return "enter" if transport == "NATBNK" else "board"


class Garrison(unittest.TestCase):
    def test_intervals_rounded_like_f32(self):
        for rof, count, expected in [(20, 1, (16, 17, 18)), (20, 5, (3, 3, 3)),
                                     (15, 1, (12, 13, 14)), (15, 5, (2, 2, 2)),
                                     (15, 10, (0, 0, 0)), (20, 3, (4, 5, 5))]:
            with self.subTest(rof=rof, count=count):
                self.assertEqual(intervals(rof, count, 1.2), expected)
        with self.assertRaises(ValueError):
            intervals(10, 0, 1.2)

    def test_entry_gates(self):
        args = dict(occupier=True, side="neutral", health=30, filled=0, capacity=1,
                    committed=False, moving_required=False, safe=True)
        for change, expected in [({"occupier": False}, "ineligible"), ({"filled": 1}, "ineligible"),
                                 ({"side": "enemy"}, "ineligible"), ({"health": 25}, "hold-outside"),
                                 ({"safe": False}, "hold-outside"), ({"committed": True}, "reserve"),
                                 ({"moving_required": True}, "reserve"), ({}, "garrison")]:
            with self.subTest(change=change):
                self.assertEqual(admit(**(args | change)), expected)
        with self.assertRaises(ValueError):
            admit(**(args | {"filled": 2}))

    def test_shelter_is_not_garrison(self):
        args = dict(transport="NATBNK", loaded=False, eligible=True, own=True,
                    entry_offer=True, exit_offer=False, need_exit=False)
        for change, expected in [({}, "enter"), ({"transport": "NABNKR"}, "outside"),
                                 ({"eligible": False}, "outside"), ({"own": False}, "outside"),
                                 ({"entry_offer": False}, "outside"), ({"transport": "carrier"}, "board"),
                                 ({"loaded": True, "need_exit": True}, "hold"),
                                 ({"loaded": True, "need_exit": True, "exit_offer": True}, "unload")]:
            with self.subTest(change=change):
                self.assertEqual(shelter(**(args | change)), expected)


def inspect(retail, ini):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
    import atlas
    rules = atlas.parse(read(ini))[0]
    occupiers = sorted(k for k, v in rules.items() if v.get("occupier", "").lower() == "yes")
    print("occupiers", occupiers, "red", rules["AudioVisual"]["conditionred"])
    for code in occupiers:
        for kind in ("occupyweapon", "eliteoccupyweapon"):
            weapon = rules[rules[code][kind]]
            print(code, kind, weapon["damage"], weapon["rof"],
                  [intervals(int(weapon["rof"]), n, float(rules["CombatDamage"]["occupyrofmultiplier"]))
                   for n in [1, 2, 3, 4, 5, 6, 10]])
    for name, _, _, expected in MAPS.values():
        data = atlas.load_map(retail / "multimd.mix", name + ".MAP")
        if sha256(data).hexdigest() != expected:
            raise ValueError(f"unverified map {name}")
        sections = atlas.parse(data.decode("latin1").encode())[0]
        counts = Counter()
        for row in sections.get("Structures", {}).values():
            owner, kind, *_ = row.split(",")
            obj = rules.get(kind, {})
            if obj.get("canbeoccupied", "").lower() == "yes":
                if kind in sections:
                    raise ValueError(f"unhandled map override {kind}")
                counts[owner, kind, obj.get("maxnumberoccupants"), obj.get("strength")] += 1
        print(name, sum(counts.values()), sorted(counts.items()))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--retail", type=Path)
    parser.add_argument("--rules", type=Path)
    args = parser.parse_args()
    if args.rules and args.retail:
        if not args.rules.is_file() or not (args.retail / "multimd.mix").is_file():
            raise SystemExit("SKIP missing files")
        inspect(args.retail, args.rules)
    else:
        print("SKIP optional stock checks without both --retail and --rules")
    unittest.main(argv=[sys.argv[0]])
