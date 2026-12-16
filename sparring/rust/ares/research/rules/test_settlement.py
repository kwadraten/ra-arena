"""Synthetic contract tests. No game files or saved matches needed."""
from unittest import TestCase

from settlement import cycle, receipts, speed, uninterrupted, waves, window


class SettlementTests(TestCase):
    def test_speed_and_harvest_phase(self):
        self.assertEqual([speed(n) for n in (-1,3,4,100)],[0,7,10,255])
        self.assertEqual(uninterrupted("HARV",38,39),(4,19))
        self.assertEqual(uninterrupted("CMIN",17,18),(23,38))
        self.assertEqual(uninterrupted("CMIN",19,20),(0,0))
        for args in [("SMIN",0,1),("HARV",1,1),("HARV",0,3),("CMIN",20,21)]:
            self.assertIsNone(uninterrupted(*args))

    def test_unconfirmed_and_unknown(self):
        for c,q in (("SMIN",1),("SLAV",1),("CMIN",20),("HARV",41),("HARV",0)):
            self.assertIsNone(window(c,q,3,manual=True,eligible=True))
        self.assertIsNone(window("HARV",40,5,manual=True,eligible=False))
        self.assertIsNone(window("HARV",40,float("nan"),manual=True,eligible=True))
        self.assertIsNone(window("HARV",4,3,manual=False,eligible=True))
        self.assertIsNone(window("HARV",4,3,manual=False,eligible=True,full=True))

    def test_full_automatic_vs_manual(self):
        for manual in [True,False]:
            w=window("CMIN",20,7,manual=manual,eligible=True,full=True,warp_confirmed=True)
            self.assertEqual((w.earliest,w.typical,w.cautious),
                             (32,64,128) if manual else (48,96,160))
            self.assertEqual((w.ore_equivalent,w.committed),(500,0))

    def test_harv_travel_and_mixed(self):
        def eta(d,mix=False):
            return window("HARV",5,d,manual=False,eligible=True,committed_return=True,known_mixed=mix)
        self.assertLess(eta(3).cautious,eta(4).cautious)
        self.assertEqual(eta(5).typical,256)
        self.assertEqual(eta(5,True).cautious,eta(5).cautious+32)
        self.assertEqual((eta(5,True).ore_equivalent,eta(5,True).committed),(125,0))

    def test_dock_observation(self):
        w=window("CMIN",1,0,manual=False,eligible=True,at_pad=True)
        self.assertEqual((w.earliest,w.typical,w.cautious),(16,64,112))
        with self.assertRaises(ValueError):
            window("HARV",1,4,manual=False,eligible=True,at_pad=True)

    def rows(self):
        return [dict(f=f,trucks=[["mine",x,5,q]],dock=[["ref",2,4,100]],sent=[],money=m)
                for f,x,q,m in [(0,9,20,0),(16,5,20,0),(32,5,20,0),(48,5,0,500)]]

    def test_exact_payment(self):
        r=receipts(self.rows(),"CMIN",controlled=False)
        self.assertEqual((r["to_pad"],r["wait"],r["total"],r["ordinary"]),(16,32,48,500))

    def test_reject_confounds(self):
        for key,value in (("f",14),("trucks",[["other",5,5,20]]),("money",10),("dock",[]),
                          ("trucks",[["mine",5,5,17]]),("trucks",[])):
            rows=self.rows()
            rows[1][key]=value
            with self.subTest(key=key,value=value),self.assertRaises(ValueError):
                receipts(rows,"CMIN",controlled=False)

    def test_clusters(self):
        rows=[dict(f=f,money=m) for f,m in [(0,50),(16,0),(32,100),(288,175),(560,275)]]
        self.assertEqual(waves(rows),[[32,288,175],[560,560,100]])

    def test_cycle_end(self):
        rows=[dict(f=16*i,trucks=[["mine",2,4,q]])
              for i,q in enumerate([0,0,*range(1,21),20,0,0,1])]
        self.assertEqual(cycle(rows,"CMIN"),[32,304,32,32])
        with self.assertRaises(ValueError):
            cycle(rows[:-1],"CMIN")
