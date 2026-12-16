"""Synthetic same-seat action audit cases."""
import unittest

from wait_audit import duplicates,activity


class WaitAuditTests(unittest.TestCase):
    def test_actor_isolation_and_break(self):
        a={"Move":{"entity_id":4,"target_rx":2,"target_ry":9}}
        b={"Move":{"entity_id":5,"target_rx":2,"target_ry":9}}
        c={"Attack":{"attacker_id":4,"target_id":99}}
        seq=[(0,a),(16,b),(32,a),(48,c),(64,a),(96,c),(192,c)]
        self.assertEqual(duplicates(seq,96),{"Move":[1,4],"Attack":[1,3]})
        self.assertEqual(duplicates(seq,80)["Attack"],[0,3])

    def test_switch_and_repeated_destination(self):
        def order(x):
            return {"MegaMission":{"entity_id":7,"mission":"Harvest","destination":{"Cell":[x,4]}}}
        seq=[(16,order(3)),(32,order(4)),(64,order(4)),(192,order(4))]
        self.assertEqual(duplicates(seq,96)["Harvest"],[1,4])
        self.assertEqual(duplicates(seq,192)["Harvest"],[2,4])

    def test_empty_then_visible_changes(self):
        def row(x,hp,q):
            return dict(queues=[q],assets=[],roster=[[1,"E2",x,3,95]],sites=[["A",2,4,hp]])
        rows={0:row(2,95,10),16:row(3,80,11),32:row(4,70,12)}
        self.assertEqual(activity(rows,{0:0,16:1,32:0}),
                         dict(empty=2,queue_change=1,movement=1,site_hp_drop=1))
        with self.assertRaises(ValueError):
            activity(rows,{0:0})

    def test_ambiguous_load(self):
        x=dict(assets=[],queues=[],harvest=[["HARV",4,5,90,2],["HARV",6,4,30,1]])
        y=dict(assets=[],queues=[],harvest=[["HARV",4,5,90,5]])
        self.assertEqual(activity({0:x,16:y},{0:0,16:1}),{"empty":1})


if __name__=="__main__":
    unittest.main()
