"""Synthetic tests for the long-run transfer and invalid-result boundaries."""
from collections import Counter
from pathlib import Path
import tempfile
import unittest
from types import SimpleNamespace

import evolution as ev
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


if __name__ == "__main__":
    unittest.main()
