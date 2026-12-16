import unittest

from check_volley import STRUCTURES, VEHICLES, cover_bound, demand, opening, parse
from fixtures import replace_section
from volley_fixture import VOLLEYS, positions, prepare_volley


class VolleyTests(unittest.TestCase):
    def test_layout_and_collisions(self):
        m = dict(Waypoints={"0":"81056","1":"54082"})
        for key,n in VOLLEYS.items():
            result=parse(prepare_volley(b"",m,key,replace_section))[0]
            self.assertEqual(len(result["Units"]),n+6)
            self.assertEqual(len(set(positions(key))),n)
            self.assertEqual(len(result["Actions"]),10)
            self.assertEqual(len(result["Structures"]),4)
            self.assertNotIn("MTNK",result)
        for update in [dict(Triggers={"f1de0101":"a"}),dict(Units={"1":"a"}),
                       dict(AP={"verses":"0%"}),dict(Waypoints={})]:
            with self.assertRaises(ValueError):
                prepare_volley(b"",{**m,**update},"volley-ten",replace_section)

    def test_bucket_endpoints_and_ceiling(self):
        self.assertEqual(demand(400,0,65),[1,1])
        self.assertEqual(demand(400,25,65),[2,2])
        self.assertEqual(demand(400,100,65),[7,7])
        self.assertEqual(demand(1000,5,42),[2,3])
        self.assertEqual(demand(400,10,58),[1,2])
        for invalid in [-1,1,101,None,True]:
            with self.assertRaises(ValueError):
                demand(400,invalid,65)

    def test_maximum_fully_covered_subset_reassigns_flexible_actor(self):
        a,b=("tank",2,1),("tank",4,1)
        actors=[(3,1),(1,1)]
        self.assertEqual(cover_bound(actors,{a:1,b:1},1),2)
        self.assertEqual(cover_bound(actors,{a:2,b:1},1),1)
        self.assertEqual(cover_bound(actors,{a:2,b:2},0),0)
        with self.assertRaises(ValueError):
            cover_bound([(1,1)]*2,{a:1},1)

    def test_only_submissions_count_and_out_of_range_is_separate(self):
        table={k[0]:(400,65) for k in VEHICLES+STRUCTURES}
        row=dict(guards=[[*k,10] for k in VEHICLES],
                 visible=[[*k,10] for k in STRUCTURES],
                 runners=[["MTNK",x,73,100] for x in (41,43,46)],
                 attacks=[["MTNK",x,73,*VEHICLES[0],10] for x in (41,46)],
                 volley=[None]*5)
        result=opening(row,5,table)
        self.assertEqual(result["orders"],2)
        self.assertEqual(result["tank_range_proxy"],1)
        self.assertEqual(result["excess_orders"],[1,1])
        row["attacks"].append(row["attacks"][0])
        with self.assertRaises(ValueError):
            opening(row,5,table)


if __name__=="__main__":
    unittest.main()
