"""python -B -m unittest test_tower_fixture"""
import json
import unittest

from check_tower import audit, cell_parity, project, validate_ablation, validate_pair
from fixtures import replace_section
from tower_fixture import TOWERS, prepare_tower


def scene():
    return dict(Waypoints={"0": "81056", "1": "54082"},
                Structures={"0": "Neutral,CAOILD,256,56,67,0,None"})


def trial(choice="ENGINEER", hidden=False, offer=True):
    rows, details, wire = [], [], []
    for i in range(2):
        f = i * 16
        wire.extend([f"VR {f} 90", "p\t1000\t200\t75",
                     "e\t102\t65\t81\tvehicle\tHTNK\t100"])
        if not hidden:
            wire.append("e\t107\t66\t79\tinfantry\tENGINEER\t100")
        assets, targets, commands, actions = [], [], [], ""
        if i:
            assets.append(["ATESLA", 62, 81, 100])
            wire.append("o\t95\t62\t81\tbuilding\tATESLA\t600\t600")
            if offer:
                wire.extend(["a\tattack\t95\t102\t0", "a\tforce_attack\t95\t63\t79"])
                targets.append(["ATESLA", 62, 81, "HTNK", 65, 81, 100])
                if not hidden:
                    wire.append("a\tattack\t95\t107\t0")
                    targets.append(["ATESLA", 62, 81, "ENGINEER", 66, 79, 100])
            if choice is not None:
                kind = "attack" if choice else "force_attack"
                x, y = {"HTNK": (65, 81), "ENGINEER": (66, 79), "": (63, 79)}[choice]
                commands.append([kind, "ATESLA", 62, 81, choice, x, y])
                actions = kind + "-"
        rows.append(f"{f}\t1000\t\t\t{actions}\t1\t2\t10\t\t0")
        ledger = dict(schema=1, balance=1000, output=200, drain=75, assets=assets,
                      tower_targets=targets, tower_orders=commands)
        details.append(json.dumps(dict(frame=f, ledger=ledger)))
    wire.append("verified hashes=32 final_tick=32 hash=abc")
    return rows, details, wire


class Tower(unittest.TestCase):
    def test_single_thick_and_optional_priority(self):
        for fixture, code in TOWERS.items():
            m = scene()
            data = prepare_tower(b"", m, fixture, replace_section)
            self.assertEqual(m, scene())
            self.assertIn(b"Neutral,ATESLA,256,62,81", data)
            self.assertIn(b"Computer,HTNK,256,65,81", data)
            if fixture == "tower-relief":
                self.assertIn(b"1,ENGINEER", data)
                self.assertIn(b"80,1,F1AD0100", data)
            elif code:
                self.assertIn(f"Computer,{code},256,66,79".encode(), data)
            self.assertEqual(b"[SPY]" in data, fixture == "tower-open")
            self.assertEqual(b",GAPOWR," in data, fixture not in ("tower-dark", "tower-alone-dark"))
            self.assertEqual(b",ADOG," in data, fixture in ("tower-dog", "tower-dog-alone", "tower-both"))
            self.assertEqual(b",NAPSIS," in data, fixture in ("tower-sensor", "tower-both"))

    def test_reject_unknown_map_and_overrides(self):
        for d in ({"Waypoints": {}}, {"Infantry": {"0": "u"}}, {"SPY": {"Sight": 4}},
                  {"Actions": {"f1ad0011": "x"}}, {"Structures": {"0": "Neutral,T,256,62,81,0,None"}}):
            with self.assertRaises(ValueError):
                prepare_tower(b"", dict(scene(), **d), "tower-engineer", replace_section)

    def test_object_choices_require_competition(self):
        for code in ["ENGINEER", "HTNK"]:
            rows, details, wire = trial(code)
            report = audit(rows, details, project(wire, "abc", 32), 2)
            self.assertEqual(report["first"]["competing_choice"], code)
        for choice, hidden, offer in [(None, False, False), ("HTNK", True, True), ("", True, True)]:
            rows, details, wire = trial(choice, hidden, offer)
            report = audit(rows, details, project(wire, "abc", 32), 2)
            self.assertEqual(report["competing_choices"], {})
            if hidden:
                self.assertNotIn("ENGINEER", json.dumps(report))
            self.assertEqual(report["orders"]["public_cell"], int(choice == ""))

    def test_unoffered_hidden_or_stale_orders_rejected(self):
        for kw in [dict(hidden=True), dict(offer=False), dict(choice="", offer=False)]:
            rows, details, wire = trial(**kw)
            with self.assertRaises(ValueError):
                audit(rows, details, project(wire, "abc", 32), 2)
        rows, details, wire = trial()
        for changed in (wire[:-1], wire[1:], wire + wire, [*wire[:-1], wire[-1] + "0"]):
            with self.assertRaises(ValueError):
                audit(rows, details, project(changed, "abc", 32), 2)
        rows[1] = rows[1].replace("attack-", "")
        with self.assertRaises(ValueError):
            audit(rows, details, project(wire, "abc", 32), 2)

    def test_forced_object_is_not_a_cell_and_needs_its_own_authorization(self):
        rows, details, wire = trial()
        rows[1] = rows[1].replace("attack-", "force_attack-")
        details[1] = details[1].replace('"attack"', '"force_attack"')
        with self.assertRaises(ValueError):
            audit(rows, details, project(wire, "abc", 32), 2)
        wire.insert(-1, "a\tforce_attack_target\t95\t107\t0")
        r = audit(rows, details, project(wire, "abc", 32), 2)
        self.assertEqual(r["orders"], {"ENGINEER": 1})
        self.assertNotIn("cell_order", r["first"])

    def test_public_cell_after_loss_cannot_identify_an_occupant(self):
        rows, details, wire = trial("", hidden=True)
        wire.insert(2, "e\t108\t63\t79\tvehicle\tMGTK\t100")
        r = audit(rows, details, project(wire, "abc", 32), 2)
        self.assertEqual(r["orders"]["recent_public_cell"], 1)
        self.assertEqual(r["first"]["recent_cell_offer"], 16)
        self.assertNotIn("MGTK", r["orders"])

    def test_offer_sampling_control_rejects_empty_and_divergent_samples(self):
        _, _, wire = trial("", hidden=True)
        v = list(project(wire, "abc", 32))
        self.assertEqual(cell_parity(v, v), 1)
        with self.assertRaises(ValueError):
            cell_parity(v[:1], v[:1])
        other = list(project(wire, "abc", 32))
        other[-1][4].clear()
        with self.assertRaises(ValueError):
            cell_parity(v, other)

    def test_order_then_gap_is_not_a_kill(self):
        for seen, expected in ((False, "lost_or_ambiguous"), (True, "hp_down_after_order")):
            rows, details, wire = trial()
            rows.append("32\t1000\t\t\t\t1\t1\t10\t\t0")
            info = json.loads(details[-1])
            info["frame"] = 32
            info["ledger"].update(tower_targets=[], tower_orders=[])
            details.append(json.dumps(info))
            wire[-1:] = ["VR 32 80", "p\t1000\t200\t75", "o\t31\t62\t81\tbuilding\tATESLA\t600\t600"]
            if seen:
                wire.append("e\t111\t65\t79\tinfantry\tENGINEER\t45")
            wire.append("verified hashes=48 final_tick=48 hash=abc")
            r = audit(rows, details, project(wire, "abc", 48), 3)
            self.assertEqual(r["subsequent_observation"]["ENGINEER"], expected)

    def test_far_offer_and_power_regression_are_diagnostics_not_orders(self):
        rows, details, wire = trial(None)
        wire.insert(-1, "e\t205\t81\t53\tbuilding\tNACNST\t100")
        wire.insert(-1, "a\tattack\t95\t205\t0")
        wire = [r.replace("200\t75", "0\t75") for r in wire]
        for i, raw in enumerate(details):
            d = json.loads(raw)
            d["ledger"]["output"] = 0
            if i:
                d["ledger"]["tower_targets"].append(["ATESLA", 62, 81, "NACNST", 81, 53, 100])
            details[i] = json.dumps(d)
        r = audit(rows, details, project(wire, "abc", 32), 2)
        self.assertEqual(r["first"]["distant_offer"], 16)
        self.assertEqual(r["first"]["offer_during_deficit"], 16)
        self.assertFalse(r["orders"])
    def test_passive_controls_require_isolation_power_and_matching_binaries(self):
        a, b = [42, "tower-alone", "x", "ini"], [42, "tower-alone-dark", "y", "ini"]
        r = dict(bot="a", judge="b", host="c", disabled=[], fixture=a[1], orders={},
                 offered_steps={}, first={"supplied": 16}, own_types=["ATESLA","GAPOWR"])
        t = dict(r, fixture=b[1], first={}, own_types=["ATESLA"])
        validate_pair(a, b, r, t, True)
        for bad in [dict(host="d"), dict(own_types=["ATESLA", "E1"]), dict(first={"supplied": 16}),
                    dict(offered_steps={"HTNK": 2}), dict(orders={"public_cell": 1})]:
            with self.assertRaises(ValueError):
                validate_pair(a, b, r, dict(t, **bad), True)
        dog, empty = [42, "tower-dog", "x", "ini"], [42, "tower-dog-alone", "y", "ini"]
        validate_pair(dog, empty, r, t, False)
        with self.assertRaises(ValueError):
            validate_pair(dog, a, r, t, False)

    def test_relief_does_not_replace_existing_scripts(self):
        for extra in [{"TeamTypes": {"901": "keep"}}, {"f1ad0100": {"Name": "keep"}}]:
            with self.assertRaises(ValueError):
                prepare_tower(b"", dict(scene(), **extra), "tower-relief", replace_section)

    def test_towers_only_pair_requires_same_snapshot_and_no_control_orders(self):
        a = dict(bot="b", judge="j", host="h", frames=160, disabled=[])
        b = dict(a, disabled=["towers"], orders={})
        validate_ablation(1, 1, a, b)
        for delta in [dict(bot="x"), dict(disabled=["towers", "micro"]), dict(frames=320),
                      dict(orders={"HTNK": 1})]:
            with self.assertRaises(ValueError):
                validate_ablation(1, 1, a, dict(b, **delta))
