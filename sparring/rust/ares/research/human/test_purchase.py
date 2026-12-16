"""python -B -m unittest test_purchase"""
import unittest

from check_purchase import measure, catalogue


RULES=b"""
[VehicleTypes]
1=V3
2=HTNK
[InfantryTypes]
1=E2
[BuildingTypes]
1=GAWEAP
[V3]
Cost=800 ; synthetic price
[HTNK]
Cost=900
[GAWEAP]
Cost=2000
"""
CODES=catalogue(RULES)


def sample(index,units=1,orders=(),targets=(),anchors=(),size=1):
    build=[[op,k,None,None] for op,k in orders]
    group=dict(arms={"siege":{"V3":1}},role="Cover",size=size,position=[40,40])
    ledger=dict(schema=1,balance=2000,build=build,queues=[],units={"V3":units},
                attacks=[["V3",40,40,k,44,40,95] for k in targets],
                sites=[[k,x,40,95] for k,x in anchors])
    return index*16,2000,None,None,None,None,dict(ledger=ledger,squads=dict(groups=[group] if units else []))


class Purchase(unittest.TestCase):
    def test_visible_growth_and_order_value_are_different(self):
        rows=[sample(0,0,[("produce","V3"),("produce","E2"),("produce","GAWEAP")]),
              sample(1,orders=[("place","GAWEAP")]),sample(2,0),sample(3)]
        result=measure(rows,CODES)
        self.assertEqual(result["known_order_face_value"],{"vehicle":800,"building":2000})
        self.assertEqual(result["unknown_cost"],["E2"])
        r=result["specialists"]["V3"]
        self.assertEqual((r["peak"],r["growth"],r["order_face_value"]),(1,2,800))
        self.assertEqual(r["diagnostic"],"short_exposure")

    def test_mixed_group_and_engineer_are_not_single_unit_building_evidence(self):
        data=[sample(0,anchors=[("GAWEAP",55)],size=2),sample(1,anchors=[("E2",50)]),
              sample(2,anchors=[("GAWEAP",43),("GAWEAP",58)]),
              sample(3,anchors=[("GAWEAP",59)])]
        r=measure(data,CODES)["specialists"]["V3"]
        self.assertEqual((r["solo"],r["solo_with_sites"],r["range_samples"]),(3,2,1))
        self.assertEqual(r["median_anchor_distance"],11)

    def test_mobile_targets_unknown_objects_and_no_evidence_are_distinct(self):
        for names,tag in [((),"no_object_attack_record"),(("E2","HTNK"),"only_mobile_orders"),
                          (("UFO",),"inspect_targets"),(("GAWEAP",),"inspect_targets")]:
            rows=[sample(i,targets=names) for i in range(32)]
            r=measure(rows,CODES)["specialists"]["V3"]
            self.assertEqual(r["diagnostic"],tag)
            self.assertEqual(r["attack_windows"],4 if names else 0)
            self.assertEqual(r["growth"],0)

    def test_missing_actor_and_invalid_sample(self):
        with self.assertRaises(ValueError):
            measure([sample(0,0,targets=["HTNK"])],CODES)
        with self.assertRaises(ValueError):
            measure([sample(0,-1)],CODES)
