"""Synthetic streams and paired results. Run python -B -m unittest test_path_search."""
from copy import deepcopy
import gzip
import json
from pathlib import Path
import tempfile
import unittest

from path_search import first_difference, search

ARMS = {"base": ["adaptive-opponent"], "new": [], "economy": ["engine-workers"]}


def pair(seed=1, gain=1, arm="new", opponent="red", at=0, split="train", changed=True):
    def game(tag, outcome, commands):
        return dict(id=f"{tag}-{seed}", arm=tag, map="map1", seed=seed, seat="p1",
                    opponent=opponent, context="rules+build+limits", self_play=opponent=="self",
                    frame=16 if changed else None, prefix="a"*64 if changed else None,
                    orders=commands if changed else [], outcome=outcome, frames=5000,
                    verified=True, forfeit=False)
    outcome = {0:"draw", 1:"win", -1:"loss"}[gain]
    return dict(split=split, round=at, state="light",
                base=game("base","draw",[]), candidate=game(arm,outcome,["move"]))


class Taps(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base = Path(self.tmp.name) / "b.tap"
        self.new = Path(self.tmp.name) / "n.tap"

    def write(self, path, frames=(0,16), second=(), tick=2, zipped=False):
        def lines(ext, values):
            data = b"".join((json.dumps(v).encode() if isinstance(v, dict) else v)
                            + b"\n" for v in values)
            if zipped:
                data, ext = gzip.compress(data), ext + ".gz"
            Path(str(path) + ext).write_bytes(data)
        lines(".in", [b"BOOT", *(dict(tick=i+1, frame=f) for i, f in enumerate(frames))])
        lines(".out", [dict(type="ready"), dict(type="act",tick=1,actionIds=[]),
                       dict(type="act",tick=tick,actionIds=list(second))])

    def test_difference_hash_covers_the_pre_action_prefix_only(self):
        self.write(self.base)
        self.write(self.new, second=["attack"], zipped=True)
        frame, digest, a, b = first_difference(self.base, self.new)
        self.assertEqual((frame,len(digest),a,b), (16,64,[],["attack"]))
        self.write(self.new, second=["guard"], zipped=True)
        self.assertEqual(first_difference(self.base,self.new)[1],digest)
        self.write(self.new, zipped=True)
        self.assertEqual(first_difference(self.base,self.new), (None,None,[],[]))

    def test_prefix_disagreement_bad_reply_and_missing_view(self):
        self.write(self.base)
        for kw in [dict(frames=(0,17)),dict(tick=8),dict(frames=(0,))]:
            with self.subTest(**kw), self.assertRaises(ValueError):
                self.write(self.new, **kw)
                first_difference(self.base,self.new)
        for p in (self.base,self.new):
            self.write(p,frames=(0,0))
        with self.assertRaisesRegex(ValueError,"clock"):
            first_difference(self.base,self.new)


class Search(unittest.TestCase):
    def test_relative_gain_decay_worst_opponent_and_queue(self):
        cases = [pair(1,1), pair(2,-1,opponent="self",at=1)]
        report = search(cases, ARMS, decay=.5)
        edge, = report["edges"]
        self.assertAlmostEqual(edge["mean"], -1/3)
        self.assertEqual((edge["pairs"],edge["mass"],edge["worst_opponent"],edge["worst"]),
                         (2,1.5,"self",-1))
        job = report["queue"][0]
        self.assertEqual((job["reason"],job["arm"],job["seed"]), ("counterexample","economy",2))
        self.assertEqual(report["coverage"]["train"]["self_play_opponents"], {"self":1})
        self.assertEqual(report,search(reversed(cases),ARMS,decay=.5))
        self.assertEqual(search(cases, ARMS, budget=0)["queue"], [])

    def test_worst_opponent_has_priority_among_regressions(self):
        rows = [pair(1, -1, opponent="strong"),pair(2, -1),pair(3, 1)]
        job, = search(rows, ARMS, budget=1)["queue"]
        self.assertEqual((job["opponent"],job["reason"]),("strong","counterexample"))

    def test_unseen_arm_is_explored_and_shared_base_counted_once(self):
        report = search([pair(), pair(arm="economy", gain=0)], ARMS)
        self.assertEqual(report["coverage"]["train"]["games"],3)
        self.assertTrue(all(j["seed"] is None for j in report["queue"]))
        self.assertEqual(search([pair()],ARMS)["queue"][0]["arm"], "economy")

    def test_holdout_is_reported_but_never_affects_training(self):
        original = search([pair()], ARMS)
        report = search([pair(), pair(2, -1, at=99, split="holdout")], ARMS)
        for key in ("edges","queue","round"):
            self.assertEqual(original[key], report[key])
        self.assertEqual(report["holdout"]["new"]["mean"],-1)
        with self.assertRaisesRegex(ValueError, "seed"):
            search([pair(),pair(arm="economy",split="holdout")], ARMS)

    def test_no_effect_is_coverage_never_a_training_sample(self):
        r = search([pair(gain=0,changed=False)], ARMS)
        self.assertEqual((r["coverage"]["train"]["unchanged"],r["edges"],r["queue"]),(1,[],[]))
        with self.assertRaisesRegex(ValueError,"different result"):
            search([pair(changed=False)],ARMS)

    def test_timeout_reopens_the_same_scenario_without_rewarding_a_win(self):
        censored = pair(gain=1)
        censored["base"]["outcome"] = "timeout"
        res = search([censored], ARMS)
        edge, = res["edges"]
        self.assertEqual((edge["pairs"],edge["mass"],edge["censored"]), (0,0,1))
        self.assertIsNone(edge["mean"])
        self.assertEqual(edge["wins_delta"],0)
        job, = res["queue"]
        self.assertEqual((job["reason"],job["seed"],job["arm"]),("extend",1,"new"))
        censored["split"] = "holdout"
        held = search([censored], ARMS)
        self.assertEqual(held["queue"], [])
        self.assertIsNone(held["holdout"]["new"]["mean"])

    def test_the_next_batch_spans_competitors_and_mirror_games(self):
        cases = [pair(1, -1, opponent="self"),pair(2, -1),pair(3, -1)]
        q = search(cases, ARMS, budget=2)["queue"]
        self.assertEqual({j["opponent"] for j in q}, {"red","self"})

    def test_finishing_faster_only_counts_on_two_wins(self):
        both = pair()
        both["base"].update(outcome="win", frames=9000)
        r = search([both, pair(2, -1)], ARMS)
        e, = r["edges"]
        self.assertEqual((e["paired_wins"],e["mean_frames_saved"],e["mean"]), (1,4000,-.5))

    def test_capped_match_does_not_request_the_same_budget_again(self):
        q = pair()
        q["candidate"].update(outcome="timeout", frames=60_000)
        r = search([q], {"base":["early-response"],"new":[]})
        self.assertIsNone(r["queue"][0]["seed"])
        self.assertEqual(r["queue"][0]["reason"],"replicate")

    def test_no_matching_by_position_and_no_pseudo_replication(self):
        q = pair()
        for field, wrong in dict(id="base-1",arm="base",seed=2,seat="p2",opponent="green",
                                 map="other",context="other",self_play=True,verified=False,
                                 forfeit=True,cpu_forfeit=True,opponent_forfeit=True,
                                 outcome="invalid",frames=16,frame=20,prefix="b"*64,
                                 orders=[]).items():
            with self.subTest(field=field), self.assertRaises(ValueError):
                bad = deepcopy(q)
                bad["candidate"][field] = wrong
                search([bad],ARMS)
        other = deepcopy(q)
        other["candidate"]["id"] = "duplicate"
        other["state"] = "other"
        with self.assertRaisesRegex(ValueError,"duplicate"):
            search([q,other],ARMS)
        with self.assertRaisesRegex(ValueError,"duplicate"):
            search([q], {"base":[], "new":[]})


if __name__ == "__main__":
    unittest.main()
