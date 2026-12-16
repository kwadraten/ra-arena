"""Synthetic-only checks for the paired micro audit and local fixture setup."""
import unittest
from copy import deepcopy

from check_tactics import (compare, controller_motion, emergence, factory_comparison, follow_exit, follow_pair, matching_stats,
                           measure_control, measure_exit_cover, measure_fire, measure_rotation, measure_screen, micro_counts,
                           remaining_value, screen_series, support_trace, tail_at_exit, target_orders, verified_costs)
from rotation_fixture import LINES, POSTS, ROTATIONS, SCREENS, SWAPS, prepare_rotation


def trial():
    line = [[1, "MTNK", 42, 76, 50], [2, "MTNK", 43, 77, 100],
            [3, "MTNK", 43, 74, 100], [4, "MTNK", 44, 78, 100]]
    log, own, opp = [], [], []
    for i in range(10):
        row = dict(ledger=dict(roster=deepcopy(line)),
                   squads=dict(units=[[*u, 9] for u in line]), skills=[])
        log.append(row)
        own.append(dict(units={"MTNK": 4}, attacks=[], runners=[u[1:] for u in line]))
        opp.append(dict(units={"HTNK": 2}, runners=[
            ["HTNK", 37, 76, 100], ["HTNK", 37, 75, 100]]))
    log[1]["planning"] = dict(pairs=[[1, 2]], pairedOrders=1,
                              scenes=[dict(rotations=3, rotated=1, screened=1, reused=3,
                                           continued=2, keptContinuations=1)])
    for r in log[2:]:
        r["ledger"]["roster"][0][2] += 1
        r["ledger"]["roster"][1][2] -= 1
    log[5]["ledger"]["roster"][1][4] = 75
    log[7]["ledger"]["roster"][2][4] = 70
    return own, opp, log


def report():
    return measure_rotation("rotation-pair", *trial())


class Tactics(unittest.TestCase):
    def test_saving_orders_is_not_progress_against_a_repaired_factory(self):
        on = dict(health=[[0, None], [16, 100], [160, 65], [176, 70]], attacks=5, absent=None)
        off = dict(health=[[0, None], [16, 100], [160, 30]], attacks=12, absent=None)
        d = factory_comparison(on, off)
        self.assertEqual((d["fewer_attacks"], d["hp_difference"]), (7, 40))
        self.assertFalse(d["same_health"])
        off.update(absent=240)
        off["health"].append([240, None])
        d = factory_comparison(on, off)
        self.assertEqual(d["control_absent"], 240)
        self.assertIsNone(d["hp_difference"])

    def test_fire_retention_needs_the_right_order_and_cannot_claim_a_new_move(self):
        own = [dict(roster=[[2, "APOC", 39, 78, 100]], attacks=[]) for _ in range(7)]
        log = [{} for _ in own]
        shoot = ["APOC", 39, 78, "GAWEAP", 34, 78, 100]
        own[1]["attacks"] = [shoot]
        own[5]["attacks"] = [shoot]
        self.assertEqual(measure_fire(own, log)["repeated_64"], 1)
        own[5]["attacks"] = []
        log[5] = dict(planning=dict(
            scenes=[dict(sustainedEligible=1, sustainedChosen=1)],
            fireHeld=[dict(actor=2, target=["GAWEAP", 34, 78], age=64, reason="damage")]))
        event, = measure_fire(own, log)["retained"]
        self.assertTrue(event["known_origin"])
        self.assertEqual(event["frame"], 80)
        log[2] = dict(planning=dict(aimingHeld=[dict(actor=2, target=["GAWEAP", 34, 78], age=16)]))
        starting, = measure_fire(own, log)["aiming"]
        self.assertTrue(starting["known_origin"])
        log[2]["planning"]["aimingHeld"][0]["target"][1] += 1
        with self.assertRaises(ValueError):
            measure_fire(own, log)
        log[2] = {}
        for issue in ("attack", "route", "conflict", "overcount", "wrong", "invalid-age"):
            trial, data = deepcopy(own), deepcopy(log)
            plan = data[5]["planning"]
            if issue == "attack":
                trial[5]["attacks"] = [shoot]
            elif issue == "route":
                trial[5]["travel"] = [[2, "APOC", 39, 78, "march", 45, 78]]
            elif issue == "conflict":
                plan["fireInterrupted"] = 1
            elif issue == "overcount":
                plan["scenes"][0]["sustainedChosen"] = 2
            elif issue == "wrong":
                plan["fireHeld"][0]["target"][0] = "MTNK"
            else:
                plan["fireHeld"][0]["age"] = 80
            with self.assertRaises(ValueError, msg=issue):
                measure_fire(trial, data)
        own[1]["roster"].append([3, "APOC", 39, 78, 100])
        d = measure_fire(own, log)
        self.assertFalse(d["retained"][0]["known_origin"])
        self.assertEqual(d["ambiguous_attackers"], 1)

    def test_motion_override_counters_and_an_interrupted_withdrawal_do_not_hide_reentry(self):
        self.assertIsNone(matching_stats([{}, {}]))
        self.assertEqual(matching_stats([dict(matching=[1, 3, 1, 0, 0])]*3), [3, 9, 3, 0, 0])
        for bad in [[1, 2], [1, 1, 2, 0, 0], [1, 2, -1, 0, 0]]:
            with self.assertRaises(ValueError):
                matching_stats([dict(matching=bad)])
        e = dict(frame=0, members=[2], target=["SREF", 34, 77])
        own = [dict(roster=[[2, "HTNK", x, 77, 70]], attacks=[])
               for x in (40, 41, 42, 41, 39, 38, 37)]
        log = [dict(fronts=dict(units=[[2, "HTNK", 0, 0, 70, r]] if r else []))
               for r in ("Cover", "Withdraw", None, "Withdraw", "Intercept", "Advance", "Advance")]
        own[4]["attacks"] = [["HTNK", 39, 77, "SREF", 35, 77, 10]]
        own[5]["roster"][0][0] = 3
        own[6]["attacks"] = [["HTNK", 37, 77, "SREF", 35, 77, 5]]
        log[2]["skills"] = ["column_protect_site"]
        log[4]["planning"] = dict(disengage=[dict(defending=[3])])
        actor, = follow_exit(e, own, log)["actors"]
        self.assertEqual((actor["tracked"], actor["gaps"], actor["assigned"]), (64, [32], [16, 48]))
        self.assertTrue(actor["resumed"])
        self.assertEqual(actor["moved_back_past_start"], 64)
        reply, = actor["reengaged"]
        self.assertTrue(reply["nearby_alert"])
        self.assertFalse(reply["defending"])
        self.assertEqual((reply["after"], reply["role"], reply["same_contact"]), (64, "Intercept", True))

    def test_controller_motion_requires_continuous_observations_after_a_transfer(self):
        targets = [("HTNK", 38, 76)]
        own = [dict(controllers=[["YURI", x, 76, 100, 1, 1]]) for x in (44, 44, 43, 43, 45)]
        result = controller_motion(own, "YURI", targets, 2)
        self.assertEqual(result["first_forward"], 32)
        self.assertEqual(result["first_transfer"], 32)
        self.assertEqual(result["first_post_transfer_retreat"], 64)
        self.assertIsNone(controller_motion(own, "YURI", targets, None)["first_post_transfer_retreat"])
        own[3]["controllers"] = []
        result = controller_motion(own, "YURI", targets, 2)
        self.assertEqual(result["last_observed"], 32)
        self.assertIsNone(result["first_post_transfer_retreat"])

    def test_controller_choice_is_not_its_manual_receipt_or_a_transfer(self):
        def seat(n):
            return dict(units={"HTNK": n}, queues=[], roster=[[i, "HTNK", i, 76, 85] for i in range(n)],
                        attacks=[], controllers=[["MIND",44,76,100,3,n]])
        own = [seat(n) for n in [0,0,1,2,1,0]+[0]*27]
        opp = [seat(n) for n in [0,5,4,3,3,4]+[4]*27]
        log = [{} for _ in own]
        log[2] = dict(skills=["mind_follow"])
        own[1]["attacks"] = [["MIND",44,76,"HTNK",39,76,100]]
        own[-1]["roster"].append([8,"MTNK",50,77,80])
        name = "mind-overload"
        def read():
            return measure_control(name, own, opp, log)
        measured = read()
        self.assertEqual(measured["follow_candidates"], [32])
        self.assertEqual(measured["follow_receipts"], [])
        self.assertEqual(measured["ownership"]["preceded_by_order"], [[32,1]])
        self.assertEqual(measured["ownership"]["without_order"], [[48,1]])
        self.assertEqual(measured["ownership"]["returned"], [[80,1]])
        self.assertEqual(measured["ownership"]["lost_without_return"], [[64,1]])
        self.assertEqual(measured["at_512"]["escort_hp"], 80)
        left = dict(fixture=name, ablate=[], sha256={"bot.exe":"abc"})
        right = dict(left, ablate=["mind-follow"])
        with self.assertRaises(ValueError):
            compare((left,[measured]), (right,[measured]))
        log[2] = {}
        pair = compare((left,[measured]),(right,[read()]))["trials"][0]
        self.assertTrue(pair["no_submission"])
        log[2] = dict(skills=["mind_follow"])
        own[2]["attacks"] = deepcopy(own[1]["attacks"])
        self.assertEqual(read()["follow_receipts"], [32])
        self.assertEqual(read()["ownership"]["without_order"], [])
        self.assertIsNone(measure_control(name,own[:6],opp[:6],log[:6])["at_512"])

    def test_lure_geometry_needs_a_receding_vehicle_and_a_separate_guard(self):
        own = [dict(roster=[[1, "HTNK", 40+i, 77, 80]], attacks=[]) for i in range(12)]
        opp = [dict(roster=[[3, "SREF", 34+i, 77, 100], [4, "GGI", 34, 76, 90]])
               for i in range(12)]
        e = dict(frame=0, members=[1], target=["SREF", 34, 77])
        r = emergence(own, opp, [e], set())
        self.assertEqual((r["move"], r["six_cell_gap"]), (48, 96))
        self.assertIsNone(emergence(own, opp, [], set()))
        self.assertIsNone(emergence([own[0]]*12, opp, [e], set()))
        self.assertIsNone(emergence(own, [opp[0]]*12, [e], set()))
        for i, side in enumerate(opp):
            side["roster"][1][2] = 34+i
        self.assertIsNone(emergence(own, opp, [e], set())["six_cell_gap"])
        self.assertTrue(tail_at_exit(e, own)["alive_128"])
        own[4]["roster"][0][0] = 9
        tail = tail_at_exit(e, own)
        self.assertIsNone(tail["alive_at_end"])
        self.assertIsNone(tail["alive_128"])
        self.assertEqual(tail["observed_frames"], 48)
        own[1]["roster"][0][2] = 39
        self.assertEqual(tail_at_exit(e, own)["initially_closer"], [16])

    def test_adjacent_repeats_use_exact_friendly_origins_and_ignore_ambiguous_contacts(self):
        own = [dict(roster=[[1, "HTNK", 40, 77, 80]],
                    attacks=[["HTNK", 40, 77, "SREF", 34+i, 77, 100]]) for i in range(4)]
        opp = [dict(roster=[[3, "SREF", 34+i, 77, 100]]) for i in range(4)]
        opp[2]["roster"].append([4, "SREF", 36, 76, 100])
        log = [{}, dict(fronts=dict(units=[[1, "HTNK", 40, 77, 80, "Withdraw"]])), {}, {}]
        q = target_orders(own, opp, log)
        self.assertEqual((q["orders"], q["unresolved"]), (4, 1))
        self.assertEqual(q["repeated"], [[16, 1]])
        self.assertEqual(q["during_withdraw"], [[16, 1]])
        own[1]["roster"][0][2] = 41
        self.assertEqual(target_orders(own, opp, log)["repeated"], [])

    def test_strike_needs_the_other_roster_for_loss_and_independent_motion_for_exit(self):
        name = "rotation-screen"
        def seat(team):
            actors = [[i, code, x, y, int(hp/256*20)*5]
                      for i, (code, x, y, hp) in enumerate(team, 1)]
            counts = {u[1]: sum(a[1] == u[1] for a in actors) for u in actors}
            return [dict(roster=deepcopy(actors), units=dict(counts), attacks=[]) for _ in range(8)]
        own, opp = map(seat, SCREENS[name])
        base = dict(members=[1, 2, 3, 4], target=["SREF", 35, 83], originFrame=16, deadline=80)
        opened = dict(base, mode="strike", ordered=3, accepted=3, held=0, retained=True,
                      loss=800, fragmentLoss=200, beforeFirst=400, first=12, kill=32, scores=[-1, 2, 1])
        watch = dict(base, mode="watch", ordered=0, held=3, accepted=0, targetVisible=True,
                     cause="visible", retained=True)
        exit_order = dict(base, mode="disengage", cause="lost", targetVisible=False,
                          accepted=4, ordered=4, held=0)
        log = [{}]+[dict(planning=dict(disengage=[e])) for e in [opened, watch, exit_order]]+[{}]*4
        def audit():
            return measure_screen(name, own, opp, log)
        row = audit()["strikes"][0]
        self.assertEqual((row["exit_frame"], row["exit_reason"]), (48, "lost"))
        original = deepcopy(exit_order)
        exit_order.update(originMembers=[1,2,3,4], members=[11,12,13,14], joined=4, recovered=4)
        self.assertEqual(audit()["strikes"][0]["exit_frame"], 48)
        exit_order.update(recovered=5)
        with self.assertRaises(ValueError):
            audit()
        exit_order.update(recovered=4, deferred=[1])
        with self.assertRaises(ValueError):
            audit()
        exit_order.update(recovered=0, joined=0, members=[1,2,3,4], deferred=[1])
        with self.assertRaises(ValueError):
            audit()
        exit_order.update(ordered=3, accepted=3)
        self.assertEqual(audit()["strikes"][0]["exit_frame"], 48)
        exit_order.clear()
        exit_order.update(original)
        opened.update(ordered=0, accepted=0, held=3)
        held = audit()["strikes"][0]
        self.assertTrue(held["retained_only"])
        self.assertFalse(held["complete_submission"])
        opened.update(ordered=3, accepted=3, held=0)
        peel = dict(watch, mode="peel", cause="exposed", ordered=1, accepted=1, held=2, peeling=3)
        log.insert(3, dict(planning=dict(disengage=[peel])))
        log.pop()
        self.assertEqual(audit()["strikes"][0]["peels"], [[48, 3, 1]])
        inputs = dict(fixture=name, ablate=[], sha256={"bot.exe": "123"})
        with self.assertRaises(ValueError):
            compare((inputs, [audit()]), (dict(inputs, ablate=["peel"]), [audit()]))
        for key, value in [("held", 0), ("peeling", 8), ("targetVisible", False), ("accepted", 0)]:
            before = peel[key]
            peel[key] = value
            with self.assertRaises(ValueError):
                audit()
            peel[key] = before
        log[2], log[3] = log[3], log[2]
        with self.assertRaises(ValueError):
            audit()
        log.pop(2)
        log.append({})
        self.assertIsNone(row["opponent_loss_frame"])
        self.assertFalse(row["loss_before_exit"])
        self.assertEqual(row["moved_away"], [])
        for i in range(3, len(opp)):
            opp[i]["roster"].pop(0)
            opp[i]["units"]["SREF"] = 0
            own[i]["roster"][0][2] += i-3
            own[i]["roster"][1][2] += 10*(i-3)  # implausible motion
        row = audit()["strikes"][0]
        self.assertTrue(row["loss_before_exit"])
        self.assertEqual(row["opponent_loss_frame"], 48)
        self.assertEqual(row["moved_away"], [1])
        self.assertEqual(row["beyond_target"], [])
        self.assertEqual(row["uncertain"], [])
        own[2]["roster"][2][0] = 30
        self.assertEqual(audit()["strikes"][0]["uncertain"], [3])
        own[2]["roster"][2][0] = 3
        opened.update(coverOrdered=1, coverAccepted=1)
        self.assertEqual(audit()["strikes"][0]["cover_sent"], 1)
        opened.update(coverOrdered=2)
        with self.assertRaises(ValueError):
            audit()
        opened.update(coverOrdered=1)
        inputs = dict(fixture=name, ablate=[], sha256={"bot.exe": "123"})
        with self.assertRaises(ValueError):
            compare((inputs, [audit()]), (dict(inputs, ablate=["strike-exit"]), [audit()]))
        opp[-1] = deepcopy(opp[1])  # return after transient absence
        self.assertIsNone(audit()["strikes"][0]["opponent_loss_frame"])
        for event, key, value in [(opened, "accepted", 2), (watch, "retained", False),
                                  (watch, "originFrame", 32), (exit_order, "targetVisible", True),
                                  (opened, "scores", [3, 2, 1])]:
            before = event[key]
            event[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                audit()
            event[key] = before
        log[2:] = [{}]*6
        opened.update(accepted=2, retained=False)
        self.assertFalse(audit()["strikes"][0]["complete_submission"])

    def test_exit_cover_is_atomic_and_requires_real_receipts_after_a_withdrawal(self):
        roster = [[i, "APOC", 40+i, 76, 100] for i in range(1,4)]
        own = [dict(roster=deepcopy(roster), attacks=[], travel=[]) for _ in range(4)]
        event = dict(members=[1,2,3], shooters=[1,2], accepted=2, ordered=2, limit=16,
                     target=["SREF",39,76], impact=11, withdrawLoss=200, coverLoss=180)
        log = [dict(fronts=dict(units=[r+["Withdraw"] for r in roster])) for _ in own]
        log[1]["planning"] = dict(exitCover=[event])
        own[1]["attacks"] = [r[1:4]+["SREF",39,76,100] for r in roster[:2]]
        own[2]["travel"] = [r[:4]+["march",46,76] for r in roster[:2]]
        def row():
            return measure_exit_cover(own,log)[0]
        self.assertEqual(row()["resumed"], [1,2])
        own[2]["travel"].pop()
        self.assertEqual(row()["resumed"], [1])
        own[2]["roster"][0][0] = 10
        self.assertEqual(row()["unresolved"], [1])
        for name, value in [("accepted",1),("members",[1,2]),("shooters",[1,1]),
                            ("limit",32),("target",["SREF",40,76]),("impact",-1)]:
            before=event[name]
            event[name]=value
            with self.subTest(key=name), self.assertRaises(ValueError):
                row()
            event[name]=before
        event["accepted"]=0
        own[1]["attacks"]=[]
        self.assertEqual(row()["resumed"], [])

    def test_conventional_exit_checks_cost_guard_reach_and_control_group(self):
        name = "rotation-no-prism"
        def seat(team):
            actors = [[i, code, x, y, int(hp/256*20)*5]
                      for i, (code, x, y, hp) in enumerate(team, 1)]
            counts = {u[1]: sum(a[1] == u[1] for a in actors) for u in actors}
            return [dict(roster=deepcopy(actors), units=dict(counts), attacks=[]) for _ in range(8)]

        own, opp = map(seat, SCREENS[name])
        risk = dict(threats=5, projected=1200, enemyValue=3600, hold=0)
        event = dict(members=[1, 2, 3, 4], target=["MTNK", 40, 80],
                     mode="disengage", ordered=4, accepted=4, held=0, atRisk=2800,
                     defending=[], loss=1000, withdrawLoss=400, first=16, kill=None,
                     fragmentLoss=0, beforeFirst=0, outnumbered=risk, scores=[-2, None, -3])
        def audit(**change):
            log = [{}, dict(planning=dict(disengage=[dict(event, **change)]))] + [{}]*6
            return measure_screen(name, own, opp, log)
        self.assertEqual(len(audit()["exit_tracks"]), 1)
        self.assertEqual(audit(mode="hold", ordered=0, accepted=0)["exit_tracks"], [])
        for case in [dict(outnumbered=dict(risk, hold=1)), dict(outnumbered=dict(risk, threats=3)),
                     dict(outnumbered=dict(risk, controller=True)),
                     dict(outnumbered=dict(risk, contested=True)),
                     dict(outnumbered=dict(risk, enemyValue=500)),
                     dict(outnumbered=dict(risk, projected=250)), dict(originFrame=16),
                     dict(defending=[1]), dict(withdrawLoss=1000), dict(mode="focus")]:
            with self.subTest(case=case), self.assertRaises(ValueError):
                audit(**case)
        inputs = dict(fixture=name, ablate=[], sha256={"bot.exe": "123"})
        with self.assertRaises(ValueError):
            compare((inputs, [audit()]), (dict(inputs, ablate=["outnumbered"]), [audit()]))

    def test_series_requires_distinct_matched_scenarios_and_separates_inactive_trials(self):
        def pair(name, store="123", active=True):
            inputs = dict(fixture=name, ablate=[], sha256={"bot.exe": store, "fixture.map": name})
            marker = dict(complete_submission=False, retained_only=True, loss_before_exit=True,
                          uncertain=[], beyond_target=[])
            old = dict(hp_percent_sum=40, survivors=1, remaining_value=[300, 340])
            new = dict(hp_percent_sum=80, survivors=2, remaining_value=[600, 640])
            enemy = dict(hp_percent_sum=100, survivors=1, remaining_value=[800, 800])
            base = dict(own=old, enemy=enemy, prism=enemy, decisions=[], strikes=[],
                        exit_tracks=[], target_orders=dict(repeated=[], unresolved=0, orders=0))
            current = dict(base, own=new, strikes=[marker]) if active else base
            return ((inputs, [current]), (dict(inputs, ablate=["strike-exit"]), [base]))

        key, other = "rotation-screen", "rotation-line-tail"
        summary = screen_series([pair(key), pair(other, active=False)])
        self.assertEqual(summary["all_trials"]["value"], [220, 380])
        self.assertEqual(summary["strike_trials"]["value"], [260, 340])
        self.assertEqual(summary["active"]["retained_only"], 1)
        self.assertEqual(summary["active"]["submitted"], 0)
        self.assertEqual(summary["peel_trials"]["trials"], 0)
        for seq in ([], [pair(key), pair(key)], [pair(key), pair(other, "456")]):
            with self.assertRaises(ValueError):
                screen_series(seq)
        trial = pair(key)
        trial[0][1][0]["own"]["remaining_value"] = None
        self.assertIsNone(screen_series([trial])["all_trials"]["value"])

    def test_public_hp_value_extremes_and_missing_rules(self):
        line = [["A", 2, 2, 0], ["B", 5, 5, 100]]
        prices = {"A": (900, 400), "B": (700, 300)}
        self.assertEqual(remaining_value(line, prices), [702, 743])
        self.assertEqual(remaining_value([], prices), [0, 0])
        self.assertIsNone(remaining_value(line, {"A": (500, 400)}))
        self.assertIsNone(remaining_value(line, None))
        self.assertIsNone(verified_costs(None))
        line[1][-1] = 18
        with self.assertRaises(ValueError):
            remaining_value(line, prices)

    def test_standoff_only_credits_submitted_roots_and_checks_both_rosters(self):
        def seat(team):
            actors = [[i, name, x, y, int(health/256*20)*5]
                      for i, (name, x, y, health) in enumerate(team, 1)]
            counts = {}
            for a in actors:
                counts[a[1]] = counts.get(a[1], 0)+1
            return [dict(units=dict(counts), roster=deepcopy(actors), attacks=[]) for _ in range(6)]
        name = "rotation-screen"
        own, enemy = map(seat, SCREENS[name])
        log = [{} for _ in range(6)]
        event = dict(mode="disengage", members=[1, 2, 3, 4], accepted=0, ordered=4, held=0,
                     target=["SREF", 35, 83],
                     fragmentLoss=70, beforeFirst=400, loss=700, first=50, kill=96)
        log[1] = dict(planning=dict(disengage=[event], scenes=[dict(fragmentHits=3)]))
        log[2] = dict(skills=["column_breakoff_held"])
        prices = {"HTNK": (900, 400), "SREF": (1200, 150), "MTNK": (700, 300)}
        def run():
            return measure_screen(name, own, enemy, log, prices)
        self.assertEqual(run()["withdrawal_frames"], [])
        event["accepted"] = 2
        r = run()
        self.assertEqual(r["withdrawal_frames"], [16])
        self.assertEqual(r["continuation_frames"], [32])
        self.assertEqual(r["projected_fragments"], 3)
        inputs = dict(fixture=name, ablate=[], sha256={"bot.exe": "123"})
        off = deepcopy(r)
        off.update(decisions=[], continuation_frames=[], withdrawal_frames=[])
        off["own"]["remaining_value"] = [0, 0]
        comparison = compare((inputs, [r]), (dict(inputs, ablate=["disengage"]), [off]))
        self.assertGreater(comparison["trials"][0]["change_in_remaining_field_value"][0], 0)
        for switch in ("disengage", "fragments"):
            with self.assertRaises(ValueError):
                compare((inputs, [r]), (dict(inputs, ablate=[switch]), [r]))
        for change in [dict(accepted=5), dict(held=1), dict(kill=25), dict(fragmentLoss=701),
                       dict(mode="hold"), dict(members=[1, 2, 2, 4])]:
            log[1]["planning"]["disengage"] = [dict(event, **change)]
            with self.subTest(change=change), self.assertRaises(ValueError):
                run()
        log[1]["planning"]["disengage"] = [event]
        enemy[-1]["roster"].pop()
        with self.assertRaises(ValueError):
            run()

    def test_pair_projections_submission_and_observed_damage_are_separate(self):
        r = report()
        self.assertEqual([r[k] for k in ("candidates", "selected", "predicted", "submitted")],
                         [3, 1, 1, 1])
        f, = r["followed"]
        self.assertTrue(f["complete"] and f["relief_only_hp_loss"] and f["both_moved"])
        self.assertEqual(f["other_members_hit"], [3])
        self.assertEqual(f["hp_loss"], [0, 25])
        own, opp, log = trial()
        log[1]["planning"]["pairedOrders"] = 0
        r = measure_rotation("rotation-pair", own, opp, log)
        self.assertEqual((r["predicted"], r["followed"]), (1, []))

    def test_continuing_one_real_helper_order_is_not_two_new_submissions(self):
        own, opp, log = trial()
        p = log[1]["planning"]
        p.update(pairedOrders=0, pairedRetained=[[1, 2]])
        def run():
            return measure_rotation("rotation-pair", own, opp, log)
        with self.assertRaises(ValueError):
            run()
        own[0]["attacks"].append(["MTNK", 43, 77, "HTNK", 37, 76, 100])
        r = run()
        self.assertEqual((r["submitted"], r["followed"]), (0, []))
        self.assertEqual(len(r["retained_pairs"]), 1)
        own[1]["attacks"] = list(own[0]["attacks"])
        with self.assertRaises(ValueError):
            run()
        own[1]["attacks"] = []
        p["pairedOrders"] = 1
        with self.assertRaises(ValueError):
            run()

    def test_disappearance_or_ambiguous_jump_never_credits_a_full_exchange(self):
        for change in ("missing", "teleport", "different-type"):
            _, _, log = trial()
            rows = log[6]["ledger"]["roster"]
            if change == "missing":
                rows.pop(0)
            elif change == "teleport":
                rows[0][2] += 4
            else:
                rows[0][1] = "HTNK"
            r = follow_pair(log, 1, [1, 2])
            self.assertEqual((r["complete"], r["frames"], r["relief_only_hp_loss"]),
                             (False, 64, False))
            self.assertEqual(r["hp_loss"], [0, 25])

    def test_invalid_counter_pairs_or_duplicate_roster_fail(self):
        for update in ("duplicate", "squad", "overlap", "sent", "screened",
                       "continued", "kept", "omission", "wrong-hp"):
            own, opp, log = trial()
            p = log[1]["planning"]
            s = p["scenes"][0]
            if update == "duplicate":
                log[3]["ledger"]["roster"][-1][0] = 1
            elif update == "squad":
                log[1]["squads"]["units"][0][5] = 0
            elif update == "overlap":
                p["pairs"].append([2, 4])
                s["rotated"] += 1
            elif update == "sent":
                p["pairedOrders"] = 2
            elif update == "screened":
                s["screened"] += 1
            elif update == "continued":
                s["continued"] = 4
            elif update == "kept":
                s["keptContinuations"] = 3
            elif update == "omission":
                opp[2]["units"]["HTNK"] = 1
            else:
                own[1]["runners"][0][3] = 100
            with self.subTest(update=update), self.assertRaises(ValueError):
                measure_rotation("rotation-pair", own, opp, log)

    def test_support_intent_is_separate_from_a_uniquely_located_order(self):
        own, opp, log = trial()
        log[1]["skills"] = ["support_requested"]
        log[2]["skills"] = ["support_maintained"]
        for i in [1, 2]:
            own[i]["attacks"] = [["MTNK", 44, 78, "HTNK", 37, 76, 100]]
        log[2]["ledger"]["roster"][1][2:4] = [44, 78]
        s = support_trace(log, own, opp, "HTNK")
        self.assertEqual((s["orders"], s["requested"], s["maintained"]), ([16], [16], [32]))
        self.assertEqual(s["distance_squared"][0], 53)

    def test_compare_checks_identical_inputs_and_one_applicable_switch(self):
        for switch in ("rotation", "support-window", "shift", "cadence", "pursuit"):
            meta = dict(fixture="rotation-pair", ablate=[], sha256={"bot.exe": "123"}, seed=7)
            active = meta, [report()]
            off = deepcopy(active)
            off[0]["ablate"] = [switch]
            r = off[1][0]
            if switch == "rotation":
                r.update(candidates=0, submitted=0, selected=0, predicted=0, followed=[])
            elif switch == "shift":
                r.update(continued=0, kept_continuations=0)
            self.assertEqual(compare(active, off)["ablation"], switch)
            for change in (dict(seed=8), dict(sha256={"bot.exe": "other"}),
                           dict(ablate=["rotation", "support-window"]), dict(ablate=[])):
                with self.assertRaises(ValueError):
                    compare(active, (dict(off[0], **change), off[1]))
            r.update(candidates=1, continued=1)
            r["support"]["maintained"] = [16]
            r["cadence"]["aim"] = 1
            r["pursuit"]["direct"] = 1
            with self.assertRaises(ValueError):
                compare(active, off)

    def test_an_altered_result_without_a_handoff_is_reported_separately(self):
        inputs = dict(fixture="rotation-pair", ablate=[], sha256={"bot.exe": "123"})
        active = report()
        active.update(submitted=0, followed=[])
        control = deepcopy(active)
        control.update(candidates=0, selected=0, predicted=0)
        def difference():
            pair = compare((inputs, [active]), (dict(inputs, ablate=["rotation"]), [control]))
            return pair["trials"][0]["changed_without_handoff"]
        self.assertFalse(difference())
        control["own"]["hp_percent_frames"] -= 160
        self.assertTrue(difference())
        active["submitted"] = 1
        self.assertFalse(difference())

    def test_mid_health_is_the_only_change_in_the_six_extra_scenes(self):
        count = 0
        for name, fresh in ROTATIONS.items():
            if not name.startswith("rotation-mid-"):
                continue
            original = ROTATIONS[name.replace("mid-", "")]
            count += 1
            self.assertEqual(original[:2] + original[3:], fresh[:2] + fresh[3:])
            self.assertLess(original[2], fresh[2])
        self.assertEqual(count, 6)

    def test_do_not_count_an_inference_twice_or_an_unsubmitted_recall(self):
        rows = [["order", 0, 30], ["aim", 1, 0, 48, 13], ["loss", 2, 0, 8]]
        stats = dict(checked=6, direct=1, assists=2, blocked=1, reserve=2, steps=0,
                     recalls=1, stops=[8, 9])
        cadence, counts = micro_counts([dict(pursuit=stats)], [dict(cadence=rows)])
        self.assertEqual(cadence, dict(order=1, aim=1, loss=1))
        self.assertEqual(counts["recalls"], 1)
        for row in (["order", 3, 0], ["loss", 1, 0, 19], ["aim", 4, 2, 5, 9],
                    ["loss", 4, 4, 50], ["aim", 5, 3, 9], ["guess", 1, 2]):
            with self.subTest(row=row), self.assertRaises(ValueError):
                micro_counts([], [dict(cadence=rows+[row])])
        for change in (dict(checked=5), dict(stops=[8, 8]), dict(recalls=3), dict(steps=-1)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                micro_counts([dict(pursuit=dict(stats, **change))], [])

    def test_fixtures_are_isolated_and_reject_different_starts_and_overrides(self):
        def replace(out, key, values):
            return {**out, key: values}
        layout = dict(Waypoints={"0": "81056", "1": "54082"})
        for name, armies in SCREENS.items():
            fixture = prepare_rotation({}, layout, name, replace)
            count = sum(map(len, armies))
            self.assertEqual(len({(x, y) for g in armies for _, x, y, _ in g}), count)
            self.assertEqual(len(fixture["Units"]) + len(fixture.get("Infantry", {})), count)
            buildings = int(name in LINES)+len(POSTS.get(name, ()))
            self.assertEqual(len(fixture.get("Structures", {})), buildings)
            for k in ("Triggers", "Tags", "Events", "Actions"):
                self.assertEqual(len(fixture[k]), count+buildings)
            with self.assertRaises(ValueError):
                prepare_rotation({}, dict(layout, SREF={"Strength": "9"}), name, replace)
        for name, (_, _, _, _, n) in SWAPS.items():
            fixture = prepare_rotation({}, layout, name, replace)
            for k in ("Units", "Triggers", "Tags", "Events", "Actions"):
                self.assertEqual(len(fixture[k]), abs(n)+1+(n == 4))
            for update in (dict(Waypoints={}), dict(MTNK={"Speed": "8"}),
                           dict(Triggers={"f1b70101": "taken"})):
                with self.assertRaises(ValueError):
                    prepare_rotation({}, dict(layout, **update), name, replace)


if __name__ == "__main__":
    unittest.main()
