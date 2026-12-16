"""Hand-computed examples for the public opening checks. No assets required."""
import json
import unittest

from check_prism import analyze, profile, read_sections


def trace(length, edit):
    metrics, diag = [], []
    for n in range(length):
        row = dict(frame=n*16, requests=[], combat=[], skills=[], visible=[])
        cash, own = edit(n, row)
        metrics.append(f"{n*16}\t{cash}\t{own}\t\t\t0\t0\t0\t\t0")
        diag.append(json.dumps(row))
    return analyze(metrics, diag)


def known(n, row):
    row["ledger"] = dict(balance=500, assets=[["P", 1, 2, 100, 100]],
                         output=100, drain=30, units={})
    return row["ledger"]


class PrismTests(unittest.TestCase):
    def test_numbered_turret_is_not_the_commented_primary(self):
        data = read_sections("""
[A]
;Primary=FAKE
TurretCount=3
Weapon1=W
[W]
Damage=9
Range=4.5
ROF=60
Warhead=H
[H]
Verses=1,1,1,50%
[B]
Armor=light
Strength=10
""")
        rule = profile(data, "A", "B")
        self.assertEqual(rule["nominal"], "9/2")
        self.assertEqual(rule["hit_bounds"], [2, 3])
        data["H"]["IsLocomotor"] = "yes"
        with self.assertRaisesRegex(ValueError, "non-damage"):
            profile(data, "A", "B")

    def test_neutral_not_counted_enemy_and_shots_do_not_prove_hits(self):
        def edit(i, x):
            x["visible"] = [["GAWEAP", n, 1, 100, True] for n in range(2 + int(i >= 16))]
            x["visible"].append(["GAWEAP", 4, 1, 20, False])
            if i == 32:
                x["visible"].append(["SREF", 9, 1, 100, True])
            if i == 1:
                x["combat"] = ["MTNK:attack:GAWEAP", "MTNK:attack:GAWEAP"]
            return 15, ""
        result = trace(33, edit)
        self.assertEqual(result["lead"], {2: 512, 3: 256})
        self.assertEqual(result["early_gaweap_min_hp"], 100)
        self.assertEqual(result["early_gaweap_attacks"], 2)
        self.assertIsNone(result["zero_output"])
        self.assertIsNone(result["oil_observations"])

    def test_before_factories_is_a_counterexample(self):
        def edit(n, x):
            if n == 0:
                x["visible"] = [["SREF", 1, 2, 100, True]]
            else:
                x["visible"] = [["GAWEAP", i, 3, 100, True] for i in (1, 2)]
            return 5000, ""
        result = trace(17, edit)
        self.assertEqual(result["lead"], {2: -256, 3: None})
        self.assertNotIn("oil", result["first"])

    def test_power_failure_excludes_destroyed_generators_and_marks_shield(self):
        def edit(i, x):
            l = known(i, x)
            if i in (1, 2, 3, 5):
                l["output"] = 0
            if i == 3:
                l["assets"] = []
            if i == 4:
                x["requests"] = ["r:4:superweapon:ForceShieldSpecial:1:1"]
            if i == 5:
                l["units"] = {"DOG": 1}
            return 500, "P"
        result = trace(7, edit)
        self.assertEqual(result["zero_output"], [
            dict(start=16, sources=1, dogs=0, shield=False, duration=None),
            dict(start=80, sources=1, dogs=1, shield=True, duration=16)])

    def test_claims_and_captures_are_distinct_and_net_is_not_startup(self):
        def edit(i, x):
            l = known(i, x)
            if i == 0:
                x["skills"] = ["engineer_claim"]
                x["visible"] = [["CAOILD", 10, 8, 100, True]]
            if i == 1:
                l["assets"].append(["CAOILD", 10, 8, 100, 0])
                l["balance"] = 468
                return 468, "CAOILD"
            return 500, ""
        report = trace(2, edit)
        self.assertEqual(report["pre_oil_claims"], 1)
        self.assertEqual(report["first"]["oil"], 16)
        self.assertEqual(report["oil_observations"],
                         [dict(frame=16, prior="enemy", net_change=-32)])

    def test_old_owner_snapshot_expires_and_partial_ledger_rejected(self):
        def edit(i, x):
            l = known(i, x)
            if i == 0:
                x["visible"] = [["CAOILD", 2, 8, 100, False]]
            if i == 17:
                l["assets"].append(["CAOILD", 2, 8, 100, 0])
            if i == 18:
                x.pop("ledger")
            return 500, ""
        self.assertIsNone(trace(18, edit)["oil_observations"][0]["prior"])
        with self.assertRaisesRegex(ValueError, "partial ledger"):
            trace(19, edit)


if __name__ == "__main__":
    unittest.main()
