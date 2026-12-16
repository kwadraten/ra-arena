import unittest
from native_ai import observe, previous


class NativeAITests(unittest.TestCase):
    def test_grant_is_added_and_override_sets_team_tick(self):
        r = {"Easy":{"rof":".8"},"General":dict(multiplayeraicm="400,0,0",
             aivirtualpurifiers="4,2,0",purifierbonus=".25",teamdelays="2000",
             aihatedelays="30",basedefensedelay=".25")}
        v = dict(teamdelays="900",alliedbasedefensecounts="30",warfactorycounts="3",
                 extrafactorycredits="5000",aiautodeployframedelay="5")
        self.assertRaises(ValueError,previous,r,v,10000,-1)
        m = previous(r,v,10000)
        self.assertEqual((m["cash"],m["ore"],m["first_team"],m["response"]),(50000,2,1075,225))

    def test_only_enemy_current_observation(self):
        self.assertRaises(ValueError,observe,[{"frame":16}])
        observations = [{"frame":0,"own":[["SMCV",50,50]]},
          {"frame":256,"visible":[["GAPILL",50,50,100,False],["MTNK",63,50,100,True]]},
          {"frame":512,"visible":[["MTNK",62,62,100,True]]}]
        first,counts = observe(observations)
        self.assertEqual((first,dict(counts)),({"MTNK":256,"near":512},{"MTNK":1}))
