"""Synthetic tests for the long-run transfer and invalid-result boundaries."""
from collections import Counter
from dataclasses import dataclass
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import evolution as ev
import experiment as ex
import offline
import screening as s


def samples(arms, cases):
    return [dict(arm=a.name, seed=c.seed, swap=swap, outcome="timeout", score=0., verified=True)
            for c in cases for swap in (False, True) for a in arms]


def reject(row, seat="p1"):
    row.update(outcome="invalid", score=None, verified=False, faults={seat:"invalid_action"}, frames=16)


class ScreenTest(unittest.TestCase):
    def setUp(self):
        self.arms=ev.population(82,0,3)
        self.cases=s.long_cases(123,4,3,34560)
        self.rows=samples(self.arms,self.cases)

    def test_long_schedule_preserves_countries_and_unequal_map_budgets_across_arms(self):
        self.assertEqual(offline.schedule("long")["games"],720)
        self.assertEqual(offline.schedule("long")["blind_frames"],64800)
        second=s.long_cases(123,7,3,51840)
        pool=ev.scenarios(123,0,4,19456)+self.cases+second+ev.scenarios(123,0,6,64800,True)
        self.assertEqual(len({c.seed for c in pool}),len(pool))
        for cases, frames in ((self.cases,34560),(second,51840)):
            self.assertEqual(Counter(c.own for c in cases),Counter({i:3 for i in range(10)}))
            self.assertEqual({c.map for c in cases},set(ev.TRAIN))
            for c in cases:
                self.assertEqual(c.frames,86400 if c.map=="XMP32S8.MAP" else frames)

    def test_all_other_results_of_a_faulty_candidate_are_withheld_even_when_it_led(self):
        for row in self.rows:
            if row["arm"]==self.arms[1].name:
                row.update(score=1.,outcome="win")
        self.assertEqual(s.advance(self.arms,self.cases,self.rows)[0][0],self.arms[1])
        reject(self.rows[1])
        ranked,report=s.advance(self.arms,self.cases,self.rows)
        self.assertNotIn(self.arms[1],ranked)
        self.assertEqual(ranked[0],ev.BASE)
        self.assertEqual(report["audit"]["disqualified"],[self.arms[1].name])
        self.assertEqual(report["audit"]["verified"],239)
        self.assertEqual(report["audit"]["compared"],180)
        self.assertEqual(report["scores"]["base"]["games"],60)

    def test_baseline_or_opponent_failure_drops_both_seats_for_every_arm(self):
        reject(self.rows[0])
        reject(self.rows[9],"p2")
        arms,cases,rows,report=s.panel(self.arms,self.cases,self.rows)
        self.assertEqual(arms,self.arms)
        self.assertEqual(cases,self.cases[2:])
        self.assertEqual(report["excluded_seeds"],[c.seed for c in self.cases[:2]])
        self.assertEqual(len(rows),224)

    def test_incomplete_duplicate_unscored_or_unexpected_outcomes_fail_closed(self):
        for rows in (self.rows[1:],self.rows+[self.rows[0]],[self.rows[1]]+self.rows[1:]):
            with self.assertRaises(ValueError):
                s.panel(self.arms,self.cases,rows)
        reject(self.rows[0])
        for key,v in (("verified",True),("score",0.),("faults",{"p1":"timeout"})):
            changed={**self.rows[0],key:v}
            with self.assertRaises(ValueError):
                s.panel(self.arms,self.cases,[changed]+self.rows[1:])

    def test_faults_in_held_out_games_cannot_promote_even_unanimous_other_wins(self):
        class Fake(offline.Run):
            def block(self,name,arms,cases):
                (self.a.out/name).mkdir()
                rows=samples(arms,cases)
                for r in rows:
                    if r["arm"]!="base":
                        r.update(score=1.,outcome="win")
                if name=="test":
                    assert arms[1].name == offline.read(self.a.out/"frozen.json")["arm"]["name"]
                    reject(rows[1])
                return rows
        with tempfile.TemporaryDirectory() as tmp:
            a=SimpleNamespace(size="long",seed=891,minutes=1,out=Path(tmp),screen=None)
            result=Fake(a,{},"id").train()
            self.assertEqual(result["games"],720)
            self.assertEqual(result["verified"],719)
            self.assertEqual(result["holdout_audit"]["compared"],236)
            self.assertEqual(result["evaluation"]["delta"],1.)
            self.assertFalse(result["recommended"])

    def test_screens_cannot_cross_map_pack_seed_or_frozen_boundary(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)
            manifest={"size":"large","seed":12,"interval":16,"index":{"a":"b"}}
            offline.seal(p/"run.json",manifest)
            for seed,pack in [(13,ev.digest(manifest["index"])),(12,"wrong")]:
                with self.assertRaisesRegex(ValueError,"incompatible"):
                    s.screen(p,seed,pack)
            (p/"test").mkdir()
            with self.assertRaisesRegex(ValueError,"later matches"):
                s.screen(p,12,ev.digest(manifest["index"]))

    def test_opponent_forfeit_handled_on_any_size_and_allows_recommend_retest(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "0000"
            (folder / "match").mkdir(parents=True)
            case = ev.Case(
                map="PCOFDUNE.MAP", own=6, enemy=0, opponent="opponent-bot",
                seats=(0, 1), seed=42, shroud=True, frames=600, credits=10000, units=0,
            )
            arm = ex.Arm(name="base", style="balanced", nodes=192, planner="asymmetric", free=4, tune=())
            (folder / "config.json").write_text(json.dumps({
                "bots": {"ares": {"args": ["--style", "balanced", "--nodes", "192", "--planner", "asymmetric", "--free", "4"]}},
                "intervalFrames": 16, "scenarioSeed": 42, "shroud": True, "rules": "full",
                "maxFrames": 600, "unitCount": 0, "startingCredits": 10000, "shortGame": True,
                "mcvRedeploy": True, "fogOfWar": False, "superweapons": False,
                "gameMode": "yr:battle", "crates": False,
            }))
            (folder / "summary.json").write_text(json.dumps({"outcome": "invalid", "frames": 120}))
            (folder / "match/manifest.json").write_text(json.dumps({
                "map": "PCOFDUNE.MAP", "mapSha256": "h", "nativePaths": True,
                "ranked": False, "timingMode": "lockstep", "timing": {"noCpuLimit": False},
                "settings": {
                    "intervalFrames": 16, "scenarioSeed": 42, "shroud": True, "rules": "full",
                    "maxFrames": 600, "unitCount": 0, "startingCredits": 10000, "shortGame": True,
                    "mcvRedeploy": True, "fogOfWar": False, "superweapons": False,
                    "gameMode": "yr:battle", "crates": False,
                    "lineup": [
                        {"bot": "ares", "side": 6, "waypoint": 0},
                        {"bot": "opponent-bot", "side": 0, "waypoint": 1},
                    ],
                },
            }))
            opp_res = {
                "status": "forfeit", "winner": "p1", "timingFault": False,
                "bots": {"p1": "ares", "p2": "opponent-bot"},
                "faults": {"p2": "process_exited"},
                "seed": 42, "frames": [120], "platformStalls": [0, 0],
            }
            (folder / "match/results.jsonl").write_text(json.dumps(opp_res))
            row = {"outcome": "invalid", "frames": 120, "opponent_forfeit": True}
            # validate(fault=True) accepts any non-empty fault reason for p2-only forfeit.
            res = offline.validate(folder, case, False, arm, row, {"maps": {"PCOFDUNE.MAP": "h"}}, fault=True)
            self.assertEqual(res["faults"], {"p2": "process_exited"})

            # Run.one() handles p2-only forfeit via rejected_game() even on size="standard".
            a_std = SimpleNamespace(size="standard", seed=1, minutes=5, out=root)
            (root / "scores").mkdir()
            rejected = offline.Run(a_std, {"maps": {"PCOFDUNE.MAP": "h"}}, "id").one(root, 0, (arm, case, False))
            self.assertEqual(rejected["outcome"], "invalid")
            self.assertTrue(rejected["opponent_forfeit"])
            self.assertTrue((root / "faults/0000.json").is_file())

            # p1 fault with non-invalid_action reason is still rejected, and p1 fault on size="standard" fails closed.
            (folder / "match/results.jsonl").write_text(json.dumps({
                **opp_res, "winner": "p2", "faults": {"p1": "process_exited"},
            }))
            with self.assertRaises(ValueError):
                offline.validate(folder, case, False, arm, {"outcome": "invalid", "frames": 120},
                                 {"maps": {"PCOFDUNE.MAP": "h"}}, fault=True)

            folder1 = root / "0001"
            shutil.copytree(folder, folder1)
            (folder1 / "match/results.jsonl").write_text(json.dumps({
                **opp_res, "winner": "p2", "faults": {"p1": "invalid_action"},
            }))
            with self.assertRaises(ValueError):
                offline.Run(a_std, {"maps": {"PCOFDUNE.MAP": "h"}}, "id").one(
                    root, 1, (arm, case, False)
                )

        # panel() + Run.train(): p2-only forfeit does not block recommend_retest, while p1 fault still does.
        class OppForfeitRun(offline.Run):
            def block(self, name, arms, cases):
                (self.a.out / name).mkdir()
                rows = samples(arms, cases)
                for r in rows:
                    if r["arm"] != "base":
                        r.update(score=1., outcome="win")
                if name in ("train-0", "test"):
                    rows[1].update(outcome="invalid", score=None, verified=False,
                                   faults={"p2": "crash"}, frames=16)
                return rows

        with tempfile.TemporaryDirectory() as tmp:
            a = SimpleNamespace(size="long", seed=891, minutes=1, out=Path(tmp), screen=None)
            result = OppForfeitRun(a, {}, "id").train()
            self.assertEqual(result["holdout_audit"]["opponent_forfeits"], 1)
            self.assertTrue(result["recommended"])


if __name__ == "__main__":
    unittest.main()
