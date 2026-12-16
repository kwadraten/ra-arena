"""python -B -m unittest test_rear_fixture"""
import json
import unittest

from check_rear import audit, compare, review
from fixtures import replace_section
from rear_fixture import REAR_FIXTURES, prepare_rear


def scene():
    return dict(Waypoints={"0": "81056", "1": "54082"},
                Structures={"0": "Neutral,CAOILD,256,56,67,0,None"})


def sample(owner="red", issue=True, loss=False, late=False, prefix="TANY"):
    rows, details = [], []
    arrival = 8 if late else 2
    for i in range(arrival + 2):
        f = 16 * i
        contacts, intents, orders = [], [], ""
        if i == 1:
            contacts = [["SHAD", 64, 80, 80, "red"]]
        if i == arrival:
            contacts = [[prefix, 63, 78, 95, owner]]
            if issue:
                intents = [["attack", prefix, 63, 78, "DOG", 95]]
                orders = "attack-"
        assets = [["NAWEAP", 62, 81, 100]] if i and not (loss and i > arrival) else []
        ledger = dict(schema=1, balance=1000, assets=assets, watch_contacts=contacts,
                      guards_own=[["DOG", 66, 80, 100], ["FLAKT", 61, 80, 100],
                                  ["FLAKT", 61, 82, 100]], output=150 if i < arrival else 0,
                      drain=50, intents=intents)
        rows.append(f"{f}\t1000\t\t\t{orders}\t1\t1\t10\t\t0")
        details.append(json.dumps(dict(frame=f, ledger=ledger, skills=["rear_possible_drop"])))
    return rows, details, len(rows)


class Rear(unittest.TestCase):
    def test_native_route_and_controls(self):
        for name in REAR_FIXTURES:
            m = scene()
            data = prepare_rear(b"", m, name, replace_section)
            self.assertEqual(m, scene())
            self.assertIn(b"14,0,4475,", data)
            self.assertEqual(data.count(b"80,1,F1EE0010,"), 1)
            self.assertEqual(b"1,SHAD" in data, not name.startswith("rear-walk"))
            self.assertEqual(b"1,TANY" in data, name.startswith("rear-flight"))
            self.assertEqual(b"1,SPY" in data, name != "rear-empty" and not name.startswith("rear-flight"))
            self.assertEqual(b"[SPY]" in data, name.endswith("-open"))
            self.assertEqual(b",NAPSIS," in data, name == "rear-sensor")
            self.assertEqual(b",DOG," in data, name != "rear-unguarded" and not name.endswith("-bare"))

    def test_collision(self):
        for update in [dict(Waypoints={}), dict(Units={"0": "u"}), dict(SPY={"Sight": 1}),
                       dict(Actions={"f1ee0001": ""}), dict(F1EE0020={"x": 2}),
                       dict(Structures={"2": "Neutral,B,256,64,82,0,None"})]:
            with self.assertRaises(ValueError):
                prepare_rear(b"", dict(scene(), **update), "rear-spy", replace_section)

    def test_no_credit_for_event_or_contact_loss(self):
        for kw in ({}, dict(owner="blue"), dict(late=True), dict(issue=False), dict(loss=True)):
            result = audit("rear-flight", *sample(**kw))
            self.assertEqual("possible_drop_TANY" in result["first"],
                             not (kw.get("owner") or kw.get("late")))
            self.assertEqual(bool(result["commands"]), kw.get("issue", True))
            self.assertEqual(result["post_continuous"], not kw.get("loss"))
            self.assertNotIn("kill", result)
            self.assertIn("output_fell_to_zero", result["first"])

    def test_spy_needs_matching_observation_and_order(self):
        rows, details, n = sample(prefix="SPY")
        self.assertEqual(audit("rear-spy", rows, details, n)["commands"], {"DOG->SPY": 1})
        for field in ["watch_contacts", "assets", "orders", "samples", "diagnostics"]:
            raw, dd = rows[:], details[:]
            if field in ("watch_contacts", "assets"):
                i = 2 if field == "watch_contacts" else 1
                row = json.loads(dd[i])
                row["ledger"][field] = []
                dd[i] = json.dumps(row)
            if field == "diagnostics":
                dd.pop()
            if field == "orders":
                raw[2] = raw[2].replace("attack-", "")
            with self.assertRaises(ValueError):
                audit("rear-spy", raw, dd, n + int(field == "samples"))

    def test_review_is_separate_and_requires_terminal_sample(self):
        stats = dict(unitsLost=1, unitsKilled=1, producedByType={"E1": 1})
        owner = dict(power=[150, 10], objects=[["DOG", 65, 80, 100, 0, "infantry"]], stats=stats)
        enemy = dict(objects=[["E1", 79, 51, 100, 1, "infantry"]], stats=stats)
        samples = [json.dumps(dict(frame=i, players=dict(p1=owner, p2=enemy))) for i in [0, 480]]
        report = review(samples, 480)
        self.assertEqual(report["ranked"], {"E1": 1})
        self.assertEqual(report["route"][-1]["local"], [["DOG", 65, 80, 100]])
        for sequence in [[], samples[:1], samples[1:], samples * 2]:
            with self.assertRaises(ValueError):
                review(sequence, 480)

    def test_existing_commando_or_missing_extra_never_confirms_drop(self):
        rows, diags, n = sample()
        row = json.loads(diags[0])
        row["ledger"]["watch_contacts"] = [["TANY", 38, 45, 95, "red"]]
        diags[0] = json.dumps(row)
        self.assertNotIn("possible_drop_TANY", audit("rear-flight", rows, diags, n)["first"])
        for fixture in ("rear-flight-static", "rear-flight-third"):
            with self.assertRaises(ValueError):
                audit(fixture, rows, diags, n)

    def test_pair_requires_same_provenance(self):
        a, b = dict(ablated=False), dict(ablated=True)
        self.assertEqual(compare(1, b, 1, a), [a, b])
        for key, other in [(None, b), (2, b), (1, a)]:
            with self.assertRaises(ValueError):
                compare(1, a, key, other)
