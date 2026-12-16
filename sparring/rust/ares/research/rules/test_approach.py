import unittest
from collections import Counter
from approach import center, margin, path, scenario_share, oracle
from check_forecast import windows


class ApproachTest(unittest.TestCase):
    def test_corner(self):
        z={(0,0):0,(1,1):0}
        self.assertIsNone(path(z,(0,0),(1,1)))
        z[(1,0)]=1
        self.assertEqual(path(z,(0,0),(1,1)),2)
        z[(1,0)]=2
        self.assertIsNone(path(z,(0,0),(1,1)))
        self.assertEqual(path(z,(0,0),(0,0)),0)

    def test_anchor_and_bonus(self):
        self.assertEqual(center((5,0),(3,1)),(1536+128,128))
        self.assertEqual(margin((0,0),(5,0),(3,1),1280,True),-256)
        self.assertEqual(margin((0,0),(5,0),(3,1),1280,False),0)
        self.assertEqual(margin((0,0),(5,0),(3,1),1280,True,5,True),256)

    def test_scenarios(self):
        self.assertEqual(scenario_share([(2,(0,0)),(1,(3,4)),(1,(6,0))],5),.75)
        with self.assertRaises(ValueError):
            scenario_share([],0)
        self.assertEqual(Counter(oracle()),{0:262,1:14,2:3,4:1,6:1,"excluded":78})


class ForecastTest(unittest.TestCase):
    def test_only_same_order(self):
        def row(t,c,n):
            return (dict(frame=t,production=[n,n,0,0,0],forecast=dict(
                committed=c,due=20,free=100,shortfall=0)),[t,str(c+30)])
        rows=[row(0,90,1),row(16,70,1),row(32,95,2),row(64,90,2)]
        self.assertEqual(list(windows(rows,1)),[(True,0,20,20,20,0),(False,-25,-25,20,-25,0)])
        with self.assertRaises(ValueError):
            list(windows(rows,0))
