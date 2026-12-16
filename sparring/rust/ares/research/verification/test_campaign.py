"""Offline checks for the same-binary campaign comparison."""
from copy import deepcopy
import unittest

from campaign_effects import after_arrival, measured, scheduled, verify_arrivals, verify_guard
from campaign_fixture import CAMPAIGNS, deployment, prepare_campaign
from check_campaign import compare_inputs, first_divergence, summarize, verify_opening
from fixtures import NAMES, replace_section


def snapshot(index=0):
    units = [[1, "HTNK", 10, 9, 65]]
    return {
        "frame": index*16, "micros": 3, "ledger": {
            "schema": 1, "roster": units, "units": {"HTNK": 1}, "balance": 1200, "assets": []},
        "fronts": {"objective": [50, 9], "units": [units[0] + ["Advance", 0, 50, 9, None, False]]},
        "operation": {"nodes": 3, "required": 1, "available": 1, "allocation": [0, 0, 0, 1],
                      "assault": True, "active": False, "blocked": False, "pause": False,
                      "escort": None, "sector": [16, 9], "clear": True, "objective": [50, 9],
                      "committed": 0, "nearby": 0},
        "skills": ["campaign_launch"], "requests": []
    }


class Checks(unittest.TestCase):
    def test_one_switch_only(self):
        a = {"interval": 16, "tasks": [[1]], "record_economy": True, "fixture": None,
             "judge_revision": "abc", "sha256": {"one/bot.exe": "42"}, "ablate": []}
        b = dict(a, ablate=["campaign-search"], sha256={"two/bot.exe": "42"})
        compare_inputs(a, b)
        pressure = dict(b, ablate=["campaign-pressure"])
        compare_inputs(a, pressure, "campaign-pressure")
        with self.assertRaises(ValueError):
            compare_inputs(a, pressure)
        with self.assertRaises(ValueError):
            compare_inputs(a, dict(b, ablate=["other"]), "other")
        for change in [{"sha256": {"two/bot.exe": "41"}}, {"interval": 8}, {"tasks": [[2]]},
                       {"ablate": ["campaign-search", "directions"]}, {"record_economy": False}]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                compare_inputs(a, {**b, **change})

    def test_preserved_station_metrics_require_the_same_local_actor(self):
        before, after = snapshot(), snapshot(1)
        for row in (before, after):
            row["fronts"]["units"][0][5:] = ["Rally", 5, 11, 9, [10, 9], True]
        after["fronts"].update(kept=[1, 0])
        seen = summarize([before, after], 32)[1]["metrics"]
        self.assertEqual([seen[k] for k in ("armor_route_orders", "tracked_posts", "post_orders",
                                           "held_slots", "held_post_changes")], [2, 1, 1, 1, 0])
        after["fronts"]["units"][0][9] = [14, 9]
        self.assertEqual(summarize([before, after], 32)[1]["metrics"]["held_post_changes"], 1)
        after["fronts"]["units"][0][0] = 44
        self.assertNotIn("tracked_posts", summarize([before, after], 32)[1]["metrics"])

    def test_a_rearward_reassignment_needs_an_existing_advancing_neighbor_group(self):
        lead, current = snapshot(), snapshot(1)
        current["operation"].update(active=True)
        current["skills"] = ["campaign_sustain"]
        current["fronts"]["units"][0][5:] = ["Rally", 5, 37, 9, None, True]
        for k in (2, 3):
            v = [k, "HTNK", 10+k, 9, 90]
            current["ledger"]["roster"].append(v)
            current["ledger"]["units"]["HTNK"] += 1
            current["fronts"]["units"].append(v + ["Advance", 0, 50, 9, None, False])
        metrics = summarize([lead, current], 32)[1]["metrics"]
        self.assertEqual(metrics["near_main_reassigned"], 1)
        current["fronts"]["units"][-1][5] = "Withdraw"
        self.assertNotIn("near_main_reassigned", summarize([lead, current], 32)[1]["metrics"])

    def test_common_window_ignores_clock_noise_but_identifies_real_changes(self):
        a = [snapshot(i) for i in range(4)]
        b = deepcopy(a)
        b[0]["micros"] += 100
        b[1]["fronts"]["objective"] = [3, 3]
        b[2]["requests"].append("r:2:march_path:u0:12:9:15:9")
        b[3]["ledger"]["balance"] = 1199
        self.assertEqual(first_divergence(a, b, 49), dict(fronts=16, requests=32, ledger=48))
        self.assertEqual(first_divergence(a, b, 48), dict(fronts=16, requests=32, ledger=None))
        with self.assertRaises(ValueError):
            first_divergence(a, b[:2], 48)

    def test_pressure_credit_needs_real_presence_and_own_order(self):
        row = snapshot()
        force = [[k, "HTNK", k+9, 9, 90] for k in range(1, 4)]
        row["ledger"].update(roster=force, units={"HTNK": 3},
                             attacks=[["HTNK", 11, 9, "NAREFN", 12, 9]])
        row["fronts"]["units"] = [u + ["Blockade", 6, 10, 9, None, True] for u in force]
        row["operation"]["pressure"] = {"goal": [12, 9], "step": [10, 9], "held": 64}
        seen = summarize([row], 16)[1]["metrics"]
        self.assertEqual(seen["pressure_fire_ticks"], 1)
        self.assertEqual(seen["pressure_held_ticks"], 1)
        self.assertEqual(seen["pressure_destination_ticks"], 1)
        row["fronts"]["units"][1][5] = "Intercept"
        unseen = summarize([row], 16)[1]["metrics"]
        self.assertEqual(unseen["pressure_fire_ticks"], 0)
        self.assertEqual(unseen["pressure_held_ticks"], 0)
        self.assertEqual(unseen["pressure_destination_ticks"], 0)

    def test_campaign_setup_and_ownership_checks_are_explicit(self):
        waypoint = {"Waypoints": {"0": "81056", "1": "54082"}}
        for name in CAMPAIGNS:
            self.assertIn(name, NAMES)
            troops, sites = deployment(name)
            sample = prepare_campaign(b"", waypoint, name, replace_section)
            self.assertEqual(sample.count(b"1,14,0,4475,"),
                             sum(not owner for owner, *_ in troops + sites))
            self.assertEqual(sample.count(b"1,14,0,4476,"),
                             sum(owner for owner, *_ in troops + sites))
            self.assertEqual(len({tuple(v[2:]) for v in troops + sites}), len(troops + sites))
            with self.assertRaises(ValueError):
                prepare_campaign(b"", {**waypoint, "Units": {"old": "x"}}, name, replace_section)
        troops, sites = deployment("campaign-spare")
        seat = {"roster": [[i, c, x, y, 100] for i, (who, c, x, y) in enumerate(troops)
                           if not who and c == "MTNK"],
                "units": {"CMIN": 3}, "assets": [[c, x, y] for who, c, x, y in sites if not who]}
        verify_opening(seat, "campaign-spare", 16)
        with self.assertRaises(ValueError):
            verify_opening(seat, "campaign-spare", 32)
        seat["assets"].append(["GACNST", 55, 80])
        verify_opening(seat, "campaign-spare", 32)
        seat["roster"].pop()
        with self.assertRaises(ValueError):
            verify_opening(seat, "campaign-spare", 16)

    def test_reinforcements_require_changes_in_ownership_and_a_confirmed_arrival(self):
        self.assertFalse(scheduled("campaign-visible"))
        self.assertEqual(deployment("campaign-visible"), deployment("campaign-relief"))
        delayed = scheduled("campaign-rejoin")
        self.assertEqual([(v["seat"], v["trigger"]) for v in delayed], [(1, 8), (0, 40)])
        self.assertEqual(len(scheduled("campaign-relief-heavy")[0]["sites"]), 8)
        self.assertEqual(len(scheduled("campaign-rejoin-heavy")[1]["sites"]), 21)
        wave = scheduled("campaign-relief")
        roster = [[i, "HTNK", x, y, 100] for i, (x, y) in enumerate(wave[0]["sites"])]
        base = {"roster": [], "units": {}}
        complete = {"roster": roster, "units": {"HTNK": len(roster)}}
        verify_arrivals(wave, 112, [base, base])
        verify_arrivals(wave, 128, [base, complete])
        self.assertEqual(wave[0]["net_gain"], len(roster))
        self.assertEqual(wave[0]["occupied_sites"], len(roster))
        with self.assertRaises(ValueError):
            verify_arrivals(scheduled("campaign-relief"), 16, [base, complete])
        # Four tanks that merely moved into place do not prove a transfer.
        old = deepcopy(complete)
        for u in old["roster"]:
            u[2] += 18
        known = scheduled("campaign-relief")
        verify_arrivals(known, 112, [base, old])
        with self.assertRaises(ValueError):
            verify_arrivals(known, 128, [base, complete])

    def test_returning_armor_is_distinct_from_an_order_a_fresh_attack_and_damage(self):
        wave = {"at": 16}
        enemy = {"assets": [["NAREFN", 35, 74, 100]]}
        for i in range(1, 6):
            row = snapshot(i)
            row["skills"] = ["campaign_launch"] if i == 1 else []
            row["ledger"]["roster"][0][1] = "MTNK"
            row["fronts"]["units"][0][1] = "MTNK"
            row["ledger"]["attacks"] = [["MTNK", 39, 74, "NAREFN", 35, 74, 100]] if i == 3 else []
            row["operation"].update(active=i > 1, resistance={"engaged": i >= 3})
            if i == 4:
                enemy["assets"][0][3] = 95
            if i == 5:
                enemy["assets"].clear()
            after_arrival(wave, row, enemy)
        self.assertEqual(wave["next_launch"], 16)
        self.assertEqual(wave["next_accepted"], 32)
        self.assertEqual(wave["next_contact"], 48)
        self.assertEqual(wave["first_new_attack"], 48)
        site = next(iter(wave["objectives"].values()))
        self.assertEqual((site["damaged"], site["absent"]), (64, 80))

    def test_terminal_strength_is_compared_at_the_last_common_observation(self):
        rows = [snapshot(i) for i in range(4)]
        for i, item in enumerate(rows):
            item["ledger"]["roster"][0][4] = 80 - i * 10
        early = summarize(rows[:2], 32)[1]
        late = summarize(rows, 64, through=32)[1]
        self.assertEqual(early["at_common"], late["at_common"])
        self.assertEqual(late["at_common"]["health"], 70)
        self.assertEqual(late["final_health"], 50)
        self.assertEqual(summarize(rows, 64, through=33)[1]["at_common"]["frame"], 32)
        with self.assertRaises(ValueError):
            summarize(rows, 64, through=65)

    def test_commands_arrivals_and_claims_are_different_observations(self):
        a, b, c = (snapshot(i) for i in range(3))
        b["fronts"]["units"][0][-1] = True
        b["requests"] = ["r:1:attack_march:u0:50:9"]
        c["operation"]["active"] = True
        c["ledger"]["roster"][0][2] = 39
        _, summary = summarize([a, b, c], 33)
        self.assertEqual(summary["first_release"], 0)
        self.assertEqual(summary["first_advance_order"], 16)
        self.assertEqual(summary["first_close_while_active"], 32)
        self.assertIsNone(summary["first_wave_contact"])
        self.assertEqual(summary["observed_sectors"], [[16, 9, 2]])
        self.assertEqual(summary["final_health"], 65)
        self.assertEqual(summarize([a], 16)[1]["first_advance_order"], None)

    def test_detached_scout_and_remote_escort_are_not_a_committed_wave(self):
        a, b = snapshot(), snapshot(1)
        for row in (a, b):
            row["operation"].update(escort=[33, 9], active=True, committed=1)
            row["fronts"]["units"][0][5:7] = ["Patrol", 3]
            row["ledger"]["assets"] = [["NACNST", 34, 10, 100]]
        b["operation"]["resistance"] = {"engaged": True}
        b["fronts"]["units"][0][2] = 34
        b["ledger"]["roster"][0][2] = 34
        _, score = summarize([a, b], 32)
        self.assertEqual(score["first_wave_contact"], 16)
        self.assertEqual(score["metrics"]["assigned_armor_on_site_ticks"], 1)
        self.assertEqual(score["metrics"]["escort_assigned_ticks"], 2)
        self.assertEqual(score["final_armor_near_yard"], 1)

    def test_defender_checks_orders_damage_and_disappearance_separately(self):
        rows = [snapshot(i) for i in range(4)]
        fixture = "campaign-perimeter"
        troops, buildings = deployment(fixture)
        guards = deepcopy(rows)
        for r in guards:
            r["ledger"].update(
                units={"HTNK": 6, "SMCV": 1}, output=150, drain=75, intents=[],
                assets=[[name, x, y, 100] for owner, name, x, y in buildings if owner],
                roster=[[i, name, x, y, 100] for i, (owner, name, x, y) in enumerate(troops) if owner])
        for r in rows:
            r["ledger"]["attacks"] = []
        rows[1]["ledger"]["attacks"] = [
            ["MTNK", 41, 74, "NAREFN", 35, 74, 100],
            ["MTNK", 41, 75, "NAREFN", 35, 74, 100],
            ["MTNK", 41, 76, "NAREFN", 35, 75, 100]]
        guards[2]["ledger"]["assets"][0][3] = 80
        guards[2]["ledger"]["assets"].extend([["NACNST", 81, 53, 100], ["CAMORR10", 86, 44, 100]])
        guards[2]["ledger"]["intents"] = [["repair", "NAREFN", 35, 74, "", 80]]
        guards[3]["ledger"]["assets"].pop(0)
        guards[3]["ledger"].update(build=[["produce", "NAREFN", None, None]],
                                   queues=[["vehicle", "HARV", 33, "paused", 0]])
        s = measured(rows, guards, fixture, 64)["targets"][0]
        self.assertEqual((s["offers_sent"], s["peak_same_tick"]), (2, 2))
        self.assertEqual((s["first_attack"], s["first_damage"], s["first_repair"],
                          s["first_absent"], s["minimum_seen"]), (16, 32, 32, 48, 80))
        self.assertIsNone(s["final_hp"])
        self.assertEqual(s["first_rebuild_request"], 48)
        self.assertEqual(s["when_absent"]["queues"], [["vehicle", "HARV", 33, "paused"]])
        self.assertEqual(measured(rows, guards, fixture, 64)["paused_ticks"], {"HARV": 1})
        self.assertNotIn("first_sell", s)
        acquired = measured(rows, guards, fixture, 64)["targets"]
        self.assertEqual(acquired[-1]["asset"], ["NACNST", 81, 53])
        self.assertEqual((acquired[-1]["first_observed"], acquired[-1]["first_absent"]), (32, 48))
        self.assertFalse(any(x["asset"][0] == "CAMORR10" for x in acquired))
        with self.assertRaises(ValueError):
            measured(rows, guards[:-1], fixture, 64)
        with self.assertRaises(ValueError):
            verify_guard(guards[1]["ledger"], "campaign-perimeter-guard")
        guards[1]["ledger"]["roster"][0][2] += 1
        with self.assertRaises(ValueError):
            measured(rows, guards, fixture, 64)

    def test_offered_attack_counts_only_on_the_relevant_front(self):
        rows = [snapshot(i) for i in range(3)]
        for i, (actor, target) in enumerate([(5, 49), (10, 17), (10, 49)]):
            rows[i]["ledger"]["attacks"] = [["HTNK", actor, 9, "NAWEAP", target, 9, 100]]
            rows[i]["operation"]["staging"] = [24 if i == 0 else 52, 9]
        summary = summarize(rows, 48)[1]
        self.assertEqual(summary["first_direct_attack"], 32)
        self.assertEqual(summary["metrics"]["camp_shifts_over_24"], 1)
        self.assertIsNone(summary["first_committed"])
        self.assertIsNone(summary["first_advance_order"])

    def test_mobile_and_transit_subtotals_are_not_double_counted(self):
        r = snapshot()
        resistance = dict(mobile=2400, travel=300, siege=640,
                          output900=1500, reinforcements=400,
                          movement=dict(local=1500, returning=900, fromMemory=700,
                                        delivery=220, onOtherFront=315, disconnected=900))
        r["operation"]["resistance"] = resistance
        score = summarize([r], 16)[1]
        self.assertEqual(score["metrics"]["other_front_ticks"], 1)
        self.assertEqual(score["peak_opposition"]["frame"], 0)
        for patch in [dict(delivery=230), dict(local=1400), dict(returning=-20), dict(fromMemory=3000)]:
            invalid = deepcopy(r)
            invalid["operation"]["resistance"]["movement"].update(patch)
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                summarize([invalid], 16)

    def test_consolidation_needs_local_losses_and_major_capacity_evidence(self):
        row = snapshot()
        changed = {"sites": 2, "major": 1, "replacement": 2000}
        row["operation"].update(event="consolidate", assault=False, pause=True, retreat=True,
                                resistance={"capacityChange": changed,
                                            "impact": {"deployed": 3600, "observed": 2200, "lost": 1200}})
        stats = summarize([row], 16)[1]
        self.assertEqual(stats["metrics"]["confirmed_consolidations"], 1)
        for patch in [dict(major=0), dict(major=3), dict(replacement=1199)]:
            altered = deepcopy(row)
            altered["operation"]["resistance"]["capacityChange"].update(patch)
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                summarize([altered], 16)
        row["operation"]["retreat"] = False
        with self.assertRaises(ValueError):
            summarize([row], 16)

    def test_only_verified_local_shrinkage_can_count_as_a_failed_commitment(self):
        row = snapshot()
        row["operation"].update(event="repulsed", assault=False, pause=True,
                                resistance={"impact": {"deployed": 3600, "observed": 2200, "lost": 1200}})
        stats = summarize([row], 16)[1]
        self.assertEqual(stats["metrics"]["confirmed_shortfalls"], 1)
        self.assertEqual(stats["metrics"]["peak_local_loss"], 1200)
        for bad in [dict(observed=-5), dict(deployed=0), dict(observed=3601), dict(lost=1199)]:
            altered = deepcopy(row)
            altered["operation"]["resistance"]["impact"].update(bad)
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                summarize([altered], 16)

    def test_delayed_escort_requires_a_later_seat_and_no_live_guards(self):
        row = snapshot()
        row["operation"].update(escortOption=True, escortDelayed=True, active=True,
                                escort=[30, 9], later=[0, 1, 0, 1], nodes=310)
        marks = summarize([row], 16)[1]["metrics"]
        self.assertEqual(marks["escort_options"], 1)
        self.assertEqual(marks["escort_delayed_ticks"], 1)
        self.assertEqual(marks["escort_assigned_ticks"], 0)
        for bad in [dict(nodes=325), dict(escortOption=False), dict(later=[0, 0, 0, 1]),
                    dict(screened=True), dict(committed=1), dict(active=False), dict(nearby=1),
                    dict(allocation=[0, 1, 0, 0]), dict(escort=None), dict(assault=False)]:
            altered = deepcopy(row)
            altered["operation"].update(bad)
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                summarize([altered], 16)

    def test_inconsistent_or_incomplete_evidence_fails(self):
        for changed in [{"nodes": 307}, {"available": 0}, {"blocked": True},
                        {"allocation": [0, 1, 1, -1]}, {"required": 0}]:
            row = snapshot()
            row["operation"].update(changed)
            with self.subTest(change=changed), self.assertRaises(ValueError):
                summarize([row], 16)
        a = snapshot()
        b = deepcopy(a)
        b["ledger"]["units"] = {}
        for rows, limit in [([a], 32), ([a, a], 32), ([b], 16), ([], 16)]:
            with self.assertRaises(ValueError):
                summarize(rows, limit)
