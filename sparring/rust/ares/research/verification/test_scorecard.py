import copy
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import scorecard as s


def sample(reverse=False):
    return dict(identity="build", planner="asymmetric", free=4, style="balanced", side=6,
                native_paths=True, map="a", seed=42, opponent="old", opponent_sha="other",
                swap=reverse, enemy_side=2, credits=10000, units=0, cap=30000,
                rule_map="equal", waypoints=[1,0] if reverse else [0,1])


class ScorecardTests(unittest.TestCase):
    def test_no_free_wins(self):
        rows = [{"result":k} for k in ("win", "loss", "timeout", "opponent_fault", "own_fault", "invalid")]
        result = s.tally(rows)
        self.assertEqual((result["total"],result["valid"],result["rate"]), (6,3,0.333333))
        self.assertEqual(result["win"], 1)
        self.assertIsNone(s.tally(rows[3:])["rate"])
        self.assertEqual(s.tally([{"result":"timeout"}])["rate"],0.0)

    def test_forfeit_must_match_the_referee_verdict(self):
        result = dict(status="forfeit", winner="p1", bots={"p1":"ares","p2":"old"},
                      faults={"p2":"invalid_action"})
        self.assertEqual(s.outcome(result,"old"),"opponent_fault")
        self.assertEqual(s.outcome(dict(result,winner="p2"),"old"),"invalid")
        self.assertEqual(s.outcome(dict(result,winner="p2",faults={"p1":"invalid_action"}),"old"),"own_fault")
        with self.assertRaises(ValueError):
            s.outcome(result,"another")

    def test_unverified_hard_ai_rejected(self):
        result = dict(status="finished",winner="p1",bots={"p1":"ares","p2":"native-brutal"})
        with self.assertRaises(ValueError):
            s.outcome(result,"native-brutal")
        result["nativeAiProof"] = dict(nonPassiveHouses=2,human=False,commandDriven=False,difficulty="hard")
        with self.assertRaises(ValueError):
            s.outcome(result,"native-brutal")
        self.assertEqual(s.outcome(dict(result,nativeBrutalVerified=True),"native-brutal"),"win")

    def test_compare_only_complete_pairs_and_the_same_opponents(self):
        rows=[sample(),sample(True)]
        s.audit(rows)
        for bad in [[sample()],rows+[sample()],rows+[dict(r,map="b",opponent="new") for r in rows]]:
            with self.assertRaises(ValueError):
                s.audit(bad)
        for key,v in [("side",9),("identity","wrong"),("planner","pgs"),("rule_map","changed"),
                      ("cap",8000),("waypoints",[0,1]),("opponent_sha","other version"),("seed",43)]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                changed = copy.deepcopy(rows)
                changed[1][key]=v
                s.audit(changed)

    def test_check_replay_against_result_and_last_tick(self):
        with TemporaryDirectory() as d:
            p = Path(d)/"record.json"
            p.write_text(json.dumps({"ticks":[{"tick":77,"state_hash":1234}],"ending":{"state_hash":1234}}))
            self.assertEqual(len(s.check_replay(p,77,"00000000000004d2")),64)
            with self.assertRaises(ValueError):
                s.check_replay(p,77,"00000000000004d3")
            with self.assertRaises(ValueError):
                s.check_replay(p,78,"00000000000004d2")
