import unittest
from check_extension import audit


def row(frame,build=(),assets=(),request=None):
    return dict(frame=frame,ledger=dict(build=build,assets=assets),
                extension=dict(reason="link",trials=100,request=request,goal=[8,9],
                               net=3000,path=[],picks=[["NAPOWR",3,4,600]]))


class ExtensionTests(unittest.TestCase):
    def test_public_orders_are_not_delivery(self):
        items=[row(0,[["produce","NAPOWR",None,None]],request=[215,"NAPOWR"]),
               row(16,[["place","NAPOWR",3,4]])]
        first=audit(items)
        self.assertEqual(first["matching_produce"],{"NAPOWR":1})
        self.assertEqual(first["matching_place"],{"NAPOWR":1})
        self.assertEqual(first["confirmed"],[])
        items.append(row(32,assets=[["NAPOWR",4,3,100]]))
        self.assertFalse(audit(items)["confirmed"])
        items.append(row(48,assets=[["NAPOWR",3,4,100]]))
        self.assertEqual(audit(items)["confirmed"],[[16,48,"NAPOWR",3,4,True]])

    def test_gaps_and_budget_overrun_rejected(self):
        with self.assertRaises(ValueError):
            audit([row(0),row(32)])
        bad=row(0)
        bad["extension"]["trials"]=2049
        with self.assertRaises(ValueError):
            audit([bad])
