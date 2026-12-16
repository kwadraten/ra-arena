import unittest
from counterfactual import Case,simulate,without


class ProductionEnvelope(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rules={
            "General":dict(buildspeed=".7",lowpowerpenaltymodifier=1,minlowpowerproductionspeed=".5",
                           maxlowpowerproductionspeed=".8",multiplefactory=".8"),
            "GAPOWR":dict(power=200),"GAWEAP":dict(power=-25),
            "CAOILD":dict(producecashdelay=100,producecashamount=20),
            "MTNK":dict(cost=700,buildtimemultiplier="1.5")}

    def test_parallelism(self):
        for policy,expected in (("shared",2),("building",6),("separate",3)):
            self.assertEqual(simulate(self.rules,Case(policy=policy))["finished"],expected,policy)

    def test_wallet_reverses_ordering(self):
        for wallet,power,factory,oil in [(50000,1,1,2),(600,1,1,0),(0,0,0,0)]:
            c=Case(wallet=wallet)
            for k,n in (("GAPOWR",power),("GAWEAP",factory),("CAOILD",oil)):
                alt=without(self.rules,c,k)
                row=simulate(self.rules,alt)
                self.assertEqual(row["finished"],n,(wallet,k))
                self.assertEqual(row["cash"]+row["spent"],wallet+row["income"])

    def test_restore_surplus_or_lose_last(self):
        c=Case(output=200,drain=225,factories=2)
        once=without(self.rules,c,"GAWEAP")
        self.assertEqual(simulate(self.rules,c),simulate(self.rules,once))
        none=without(self.rules,once,"GAWEAP")
        self.assertEqual(simulate(self.rules,none)["spent"],0)
        with self.assertRaises(ValueError):
            without(self.rules,none,"GAWEAP")

    def test_phase(self):
        self.assertEqual(simulate(self.rules,Case(phase=1))["income"],200)
        self.assertEqual(simulate(self.rules,Case(phase=99))["income"],180)
        with self.assertRaises(ValueError):
            simulate(self.rules,Case(phase=100))
