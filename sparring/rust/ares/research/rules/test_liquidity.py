import unittest

from liquidity import stage, balance, estimate, liquidity_gap, audit, choose, prelude, verify_handoff


class Liquidity(unittest.TestCase):
    def test_no_diagnostics_preloaded(self):
        self.assertEqual(prelude(1648),"1648,0:deploy,64:harvest,736:sell:GAREFN,816:produce:GATECH")
        with self.assertRaises(ValueError):
            prelude(816)

    def test_handoff_detects_bad_interventions(self):
        ledger=dict(balance=0,assets=[["GAWEAP"],["GAWEAP"]],
                    queues=[["building","GATECH",64,"paused",0]],
                    harvest=[["CMIN",60,91,100,20]])
        rows=[dict(frame=1648,ledger=ledger)]
        self.assertIsNone(verify_handoff(rows,1664)["refinery"])
        with self.assertRaises(ValueError):
            verify_handoff(rows,1680)
        ledger["balance"]=22
        with self.assertRaises(ValueError):
            verify_handoff(rows,1664)

    def test_every_public_stage_roundtrip(self):
        for n in range(55):
            self.assertEqual(stage(n*100//54),n)
        for p in (-1,2,99,101):
            with self.assertRaises(ValueError):
                stage(p)

    def test_fixed_price_does_not_use_percentage_times_price(self):
        self.assertEqual(estimate(2000,2000,64),dict(cancel=1316,remaining=684,due=38))
        self.assertEqual(estimate(2000,2000,62)["due"],38)
        self.assertEqual(estimate(2000,2000,37)["cancel"],746)
        self.assertEqual(estimate(2000,2000,98)["remaining"],0)
        self.assertEqual(estimate(2000,2000,100)["cancel"],2000)

    def test_no_charge_on_last_transition(self):
        for price in (0,1,53,500,700,900,2000,3000):
            for p in range(54):
                q=estimate(price,price,p*100//54)
                self.assertEqual(q["due"],q["remaining"]-balance(price,p+1))
                self.assertEqual(q["cancel"]+q["remaining"],price)
            self.assertEqual(balance(price,53),0)
            self.assertEqual(balance(price,54),0)
        with self.assertRaises(ValueError):
            balance(-1,12)

    def test_reprice_is_signed(self):
        self.assertEqual(estimate(900,675,1)["cancel"],-209)
        self.assertEqual(estimate(675,900,1)["cancel"],237)

    def test_queued_then_active(self):
        self.assertEqual(estimate(700,700,25,queued=1)["cancel"],0)
        self.assertEqual(estimate(700,700,27)["cancel"],195)
        with self.assertRaises(ValueError):
            estimate(700,700,25,queued=-1)

    def test_recovery_accounting(self):
        self.assertEqual(liquidity_gap(0,2000,1316,1000),
                         dict(now=-2000,after_cancel=-684,after_sale=316))
        self.assertEqual(liquidity_gap(0,684,0,1000)["after_sale"],316)
        self.assertEqual(liquidity_gap(0,2000,1316,1000,317)["after_sale"],-1)
        self.assertEqual(liquidity_gap(20,0,-209)["after_cancel"],-189)

    def test_reconcile_sale_cancel_and_ore(self):
        rows=[
            dict(f=0,cash=1016,b=[["GAWEAP"],["GAREFN"]],m=[[1,1,20]],q=[]),
            dict(f=16,cash=1316,b=[["GAWEAP"]],m=[[1,1,20]],q=[]),
            dict(f=32,cash=0,b=[["GAWEAP"]],m=[[1,1,20]],
                 q=[dict(type="GATECH",state="paused",progress=64)]),
            dict(f=48,cash=2316,b=[],m=[[1,1,20]],q=[]),
            dict(f=64,cash=316,b=[["GAREFN"]],m=[[1,1,20]],q=[]),
            dict(f=80,cash=816,b=[["GAREFN"]],m=[[1,1,0]],q=[]),
        ]
        self.assertEqual(audit(rows)["mismatch_count"],0)
        rows[2]["cash"]=500
        self.assertEqual(audit(rows)["examples"],[(32,0,500)])
        with self.assertRaises(ValueError):
            audit(rows[:1]+rows[2:])

    def test_enter_only_with_live_actor_and_online_evidence(self):
        def view(f):
            return dict(frame=f,tick=f//16,economy=dict(credits=316),actions=[],production=[],
                buildings=[dict(type="GACNST",id="b"),dict(type="GAREFN",health=100,id="ref")],
                units=[dict(type="CMIN",id="old",cargo=20,capabilities=["enter"]),
                       dict(type="CMIN",id="new",cargo=0)])
        state=dict(lost=800,original="old")
        self.assertIsNone(choose(view(3088),"dispatch",state))
        self.assertIsNone(choose(view(3104),"dispatch",state))
        v=view(3120)
        v["units"][0]["capabilities"]=[]
        self.assertIsNone(choose(v,"dispatch",state))
        v=view(3120)
        v["units"][1]["cargo"]=18
        self.assertIsNone(choose(v,"dispatch",state))
        self.assertEqual(choose(view(3120),"dispatch",state)["id"],"r:195:enter:old:ref")
        self.assertIsNone(choose(view(3136),"dispatch",state))


if __name__=="__main__":
    unittest.main()
