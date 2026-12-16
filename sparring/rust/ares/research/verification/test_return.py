"""Synthetic route, seat alignment, binary and hash-boundary checks."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from check_return import crossing, paths, compare, roster, aggregate
from league import fixture_snapshot, sha
from return_fixture import RETURNS, deployment, prepare_return
from campaign_fixture import prepare_campaign
from fixtures import replace_section


class ReturnTests(unittest.TestCase):
    def test_positions_and_health_use_unmodified_game_data(self):
        base = {"Waypoints": {"0":"81056","1":"54082"}}
        for name in RETURNS:
            troops, sites = deployment(name)
            data = prepare_return(b"", base, name, replace_section)
            for _, unit, x, y, hp in troops:
                self.assertIn(f"{unit},{hp},{x},{y},".encode(), data)
            self.assertEqual(sum(c=="NALASR" for _,c,*_ in sites),
                             2 if name=="return-deep" else int(name!="return-quiet"))
            self.assertEqual(sum(code=="SREF" for _,code,*_ in troops), int(name!="return-empty"))
        self.assertIn(b"HTNK,256", prepare_campaign(b"",base,"campaign-escape-long",replace_section))
        for value in ({"SREF":{"Cost":"1"}},{"Units":{"0":"a"}},{"Waypoints":{}}):
            with self.assertRaises(ValueError):
                prepare_return(b"", {**base, **value}, "return-five", replace_section)

    def test_direct_lane_detour_and_sighting_are_distinct(self):
        self.assertFalse(crossing((56,41), (56,55)))
        self.assertTrue(crossing((56,41), (50,55)))
        self.assertFalse(crossing((56,41), (50,81)))
        line = [(56,41),(53,45),(49,48),(49,53),(49,58),(49,63),
                (49,68),(52,72),(55,76)]
        def seat(path):
            return [dict(units={"HTNK":1},roster=[[4,"HTNK",x,y,65]]) for x,y in path]
        enemy = [dict(sites={("NALASR",56,55):[]}) for _ in range(len(line)+1)]
        own = seat([line[0],*line])
        result = paths(own,enemy,1)
        self.assertEqual((result["arrived"],result["wide_arrivals"],result["post_samples"]), (1,1,0))
        enemy[4]["sites"] = {("NALASR",49,55):[]}
        self.assertEqual(paths(own,enemy,1)["wide_arrivals"],0)
        own[3]["roster"][0][0]=90
        result = paths(own,enemy,1)
        self.assertEqual(result["survivors"],1)
        self.assertEqual(result["arrived"],0)
        self.assertEqual(result["new_track_labels"],2)
        with self.assertRaises(ValueError):
            roster(dict(units={"HTNK":2},roster=[[1,"HTNK",1,2,95]]), {"HTNK"})

    def test_wrong_or_ineffective_controls_rejected(self):
        meta = {"fixture":"return-close","sha256":{"a.exe":"a"},"ablate":[]}
        result = dict(strike_frame=16,exit_ticks=1)
        for control in [{"ablate":[]},{"ablate":["safe-return"]},{"ablate":["strike-exit"]},
                        {"ablate":["motion-track"],"fixture":"return-tail"},
                        {"ablate":["disengage"],"sha256":{"a.exe":"b"}}]:
            with self.assertRaises(ValueError):
                compare((meta,result),({**meta,**control},result))

    def test_matrix_needs_both_fog_states_all_fixtures_and_one_executable(self):
        meta = {"sha256":{"fixture.map":"m","ares-bot.exe":"a"},"ablate":[]}
        values = dict.fromkeys(("survivors","hp_sum","new_track_labels","arrived",
                                "wide_arrivals","post_samples","final_enemy_armor",
                                "full_post_samples","armor_samples","hp_drop_near_posts",
                                "wide_still_visible","kill_then_exit"), 0)
        values["strike_frame"] = None
        def pair(fixture, dark, seed=42):
            m = dict(meta,fixture=fixture,shroud=dark,seed=seed)
            return (m,dict(values,survivors=3)), (dict(m,ablate=["sentry-route"]),dict(values,survivors=2))
        ready = [pair(name,dark) for name in RETURNS for dark in (True,False)]
        result = aggregate(ready)
        self.assertEqual(result["results"]["open"]["deltas"]["survivors"],len(RETURNS))
        for rows in [ready[:-1], ready+[ready[-1]], [pair(RETURNS[0],True,seed=19)]+ready[1:]]:
            with self.assertRaises(ValueError):
                aggregate(rows)

    def test_distinct_snapshots_do_not_follow_source_mutations(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            src, pool, a, b = root/"test",root/"pool",root/"a",root/"b"
            src.write_bytes(b"one")
            fixture_snapshot(src,a,pool)
            src.write_bytes(b"two")
            fixture_snapshot(src,b,pool)
            self.assertEqual(a.read_bytes(),b"one")
            self.assertEqual(b.read_bytes(),b"two")
            with self.assertRaises(FileExistsError):
                fixture_snapshot(src,a,pool)
            if (pool/(sha(src)+".exe")).exists():
                (pool/(sha(src)+".exe")).write_bytes(b"collision")
                with self.assertRaises(ValueError):
                    fixture_snapshot(src,root/"untrusted",pool)

    def test_without_hard_links_falls_back_to_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            base=Path(tmp)
            (base/"src").write_bytes(b"a")
            with patch("league.os.link",side_effect=OSError):
                fixture_snapshot(base/"src",base/"a",base/"pool")
            self.assertEqual((base/"a").read_bytes(),b"a")
