import json
import tempfile
import unittest
from collections import Counter
from pathlib import Path

from check_relay import audit, match

POST = ["GAPILE", 20, 20]
NEXT = ["GAPOWR", 24, 21]
ENG = "SENGINEER"
PRODUCE = ["produce", ENG, None, None]
PRIMARY = ["primary_factory", *POST, "", 100]
CAPTURE = ["capture", *POST, ENG, 100]
RELAY = ["capture", *NEXT, ENG, 100]


def row(assets=(), people=(), cars=(), actions=(), build=(), queue=False,
        skills=(), offers=""):
    runners = [[ENG, x, y, 100, "", False] for x, y in people] + list(cars)
    l = dict(schema=1, balance=500, runners=runners, units=Counter(e[0] for e in runners),
             assets=[[*a, 100, 0, "", 0, 0] for a in assets], intents=actions, build=build,
             queues=[["infantry", ENG, 96, "building", 0]] if queue else [])
    return dict(ledger=l, entry="Ride", skills=skills, offers=offers)


def run(rows):
    metrics, diags = [], []
    for i, r in enumerate(rows):
        metrics.append(f"{16*i}\t500\t\t\t{r['offers']}\t0\t0\t0\t\t0")
        diags.append(json.dumps(dict(r, frame=16*i)))
    return audit(metrics, diags)


def chain():
    return [row(people=[(19, 20)], actions=[CAPTURE]),
            row([POST], actions=[PRIMARY], build=[PRODUCE]),
            row([POST], queue=True),
            row([POST], [(21, 21)], actions=[RELAY]),
            row([POST, NEXT])]


class RelayAudit(unittest.TestCase):
    def test_chain_without_skills(self):
        r = run(chain())
        self.assertEqual(r["stage"], "chain_strong")
        self.assertEqual(r["timeline"][-1]["born"], 48)
        self.assertEqual(r["counts"]["door_birth"], 1)

    def test_false_event_never_proves_delivery(self):
        r = run([row(skills=["relay_capture_observed", "relay_local_delivery",
                             "relay_post_lost"])])
        self.assertEqual(r["stage"], "not_triggered")
        self.assertEqual(r["invalidation_claims"], 1)

    def test_earlier_placement_is_not_capture(self):
        rows = chain()
        rows[0]["ledger"]["build"] = [["place", *POST]]
        self.assertNotIn("barracks_owned", run(rows)["counts"])

    def test_post_lost_does_not_cancel_real_runner(self):
        rows = chain()
        rows[-1] = row([NEXT])
        result = run(rows)
        self.assertEqual(result["stage"], "chain_strong")
        self.assertFalse(result["timeline"][-1]["post_retained"])

    def test_no_chain_without_primary_queue_or_nearby_birth(self):
        for index, replace in [(1, row([POST], build=[PRODUCE])),
                               (2, row([POST])),
                               (3, row([POST], [(8, 7)], actions=[RELAY])),
                               (4, row([POST, NEXT], [(22, 20)])),
                               (3, row([POST], [(21, 21)], offers="unload-FV", actions=[RELAY]))]:
            rows = chain()
            rows[index] = replace
            self.assertNotEqual(run(rows)["stage"], "chain_strong")

    def test_board_and_local_drop(self):
        empty = ["FV", 19, 17, 100, "", False]
        full = ["FV", 19, 18, 100, "repair", True]
        rows = [row(people=[(18, 17)], cars=[empty], offers="board-"),
                row(cars=[full]), row(cars=[full], offers="unload-FV"),
                row(people=[(20, 17)], cars=[empty], actions=[CAPTURE])]
        r = run(rows)
        self.assertEqual(r["stage"], "ride_attempt")
        self.assertEqual(r["counts"]["near_unload"], 1)
        rows[-1] = row(people=[(1, 2)], cars=[empty], actions=[CAPTURE])
        self.assertNotIn("near_unload", run(rows)["counts"])
        rows[0] = row(people=[(18, 17), (19, 17)], cars=[empty], offers="board-")
        self.assertIn("board_ambiguous", run(rows)["counts"])

    def test_sale_and_defense_require_later_observation(self):
        defense = ["NALASR", 23, 20]
        rows = chain()[:2] + [row([POST], actions=[["sell", *POST, "", 100]],
                                  build=[["place", *defense]])]
        r = run(rows)
        self.assertNotIn("gone_after_sell", r["counts"])
        self.assertNotIn("defense_observed", r["counts"])
        r = run(rows + [row([defense])])
        self.assertEqual(r["counts"]["gone_after_sell"], 1)
        self.assertEqual(r["counts"]["defense_observed"], 1)

    def test_invalid_unfinished_unusable(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            self.assertEqual(match(p)["stage"], "unfinished")
            (p / "summary.json").write_text('{"outcome":"invalid"}')
            self.assertEqual(match(p)["stage"], "invalid")
            (p / "summary.json").write_text('{"outcome":"timeout","samples":3}')
            self.assertEqual(match(p)["stage"], "unusable")

    def test_truncated_and_invalid(self):
        with self.assertRaises(ValueError):
            run([row(people=[(1, 1)] * 48)])
        with self.assertRaises(ValueError):
            run([row(people=[(-1, 2)])])
        with self.assertRaises(ValueError):
            audit([], ["{}"])

    def test_optional_crossings_and_new_types_do_not_prove_a_kill(self):
        car = ["HTK", 14, 14, 100, "", True]
        sample = row(cars=[car, ["MTNK", 7, 7, 95, "", False], ["SPY", 5, 4, 100, "", False]])
        sample["ledger"]["guards"] = [["GGI", 15, 15, 100]]
        sample["ledger"]["crossings"] = [["HTK", 14, 14, "GGI", 15, 15]]
        r = run([sample, row()])
        self.assertEqual(r["counts"], {"crossing_order": 1})
        self.assertTrue(r["timeline"][0]["seen"])
        self.assertFalse(r["timeline"][0]["ride_inferred"])

    def test_board_confirmation_and_crossing_can_coincide(self):
        def at(x, loaded):
            return ["HTK", x, 10, 100, "", loaded]
        rows = [row(people=[(9, 10)], cars=[at(10, False)], offers="board-"),
                row(cars=[at(10, True)]), row(cars=[at(12, True)])]
        rows[1]["ledger"].update(guards=[["E1", 11, 10, 100]],
                                 crossings=[["HTK", 10, 10, "E1", 11, 10]])
        rows[2]["ledger"]["guards"] = []
        r = run(rows)
        self.assertEqual(r["timeline"][-1]["event"], "crossing_gap")
        self.assertTrue(r["timeline"][-1]["loaded_consistent"])
        rows[2]["ledger"]["guards"] = [["E1", 11, 10, 100]]
        self.assertNotIn("crossing_gap", run(rows)["counts"])
