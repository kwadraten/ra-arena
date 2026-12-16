import unittest
from check_squads import assignment_history, opening, compare, frame
from squads_fixture import prepare_squads,SQUADS,GUARDS,DISTRICTS,waves
from fixtures import replace_section
from check_volley import parse


def sample(kind):
    own=[dict(front=[],sites={t:[*t,100] for district in DISTRICTS for t in district}) for _ in range(48)]
    own[4]["front"]=[[i,*u] for district in GUARDS for i,u in enumerate(district)]
    enemy=[dict(runners=[],units={}) for _ in own]
    for side,f,points in waves(kind):
        row=enemy[frame(f)]
        row["runners"].extend(["HTNK",*p,100] for p in points)
        row["units"]["HTNK"]=len(row["runners"])
    return own,enemy


class DistrictTests(unittest.TestCase):
    def test_geometry_timing_and_transfer_validation(self):
        base=dict(Waypoints={"0":"81056","1":"54082"})
        for key in SQUADS:
            authored=parse(prepare_squads(b"",base,key,replace_section))[0]
            self.assertEqual(len(authored["Structures"]),6)
            self.assertEqual(len(authored["Infantry"]),4)
            self.assertTrue(all(",Sleep," in s for s in authored["Units"].values()))
            self.assertEqual(len(authored["Actions"]),22+sum(SQUADS[key][:2]))
            opening(*sample(key),key)
        self.assertEqual([frame(f)*16 for _,f,_ in waves("squads-relief")],[192,672])
        for update in [dict(Triggers={"f1df0101":"x"}),dict(Units={"1":"x"}),dict(HTNK={"speed":"0"})]:
            with self.assertRaises(ValueError):
                prepare_squads(b"",{**base,**update},"squads-west",replace_section)

    def test_premature_neutral_fire_and_missing_wave_rejected(self):
        for change in ("premature","missing","garrison"):
            one,two=sample("squads-relief")
            if change=="premature":
                one[4]["sites"][DISTRICTS[0][0]][3]=95
            elif change=="missing":
                two[42]["runners"].pop()
            else:
                one[4]["front"].pop()
            with self.assertRaises(ValueError):
                opening(one,two,"squads-relief")

    def test_track_break_prevents_promoting_a_return(self):
        def row(x,rally,mode):
            return dict(squad=[[7,"MTNK",x,76,100,5,"armor",mode,5,rally,76]],
                        attacks=[["MTNK",x,76,"HTNK",35,77,100]] if mode=="local" else [])
        rows=[row(43,38,"local"),row(42,38,"local"),row(41,55,"rejoin"),row(42,55,"mission")]
        result=assignment_history(rows,0,0)
        for key in ("peak","rejoin","local_attack","mission_restored","toward_rejoin","toward_local"):
            self.assertEqual(result[key],1,key)
        self.assertEqual(result["mission_at_initial_return_point"],0)
        replacement=row(54,40,"mission")
        replacement["squad"][0][5]=99
        changed=assignment_history(rows[:-1]+[replacement],0,0)
        self.assertEqual(changed["mission_at_initial_return_point"],1)
        self.assertEqual(changed["mission_with_new_group"],1)
        self.assertEqual(changed["mission_restored"],0)
        rows.insert(2,dict(squad=[],attacks=[]))
        result=assignment_history(rows,0,0)
        self.assertEqual(result["rejoin"],0)
        self.assertEqual(result["toward_rejoin"],0)
        self.assertEqual(assignment_history(rows,0,1)["peak"],0)

    def test_controls_require_identical_horizon(self):
        a=dict(ablate=[],sha256={"file":"a"})
        b=dict(a,ablate=["squads"])
        self.assertEqual(len(compare((a,[dict(last=40)]),(b,[dict(last=40)]))),1)
        with self.assertRaises(ValueError):
            compare((a,[dict(last=40)]),(b,[dict(last=80)]))


if __name__=="__main__":
    unittest.main()
