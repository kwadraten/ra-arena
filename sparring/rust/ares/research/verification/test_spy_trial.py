"""Synthetic checks for admissions and bilateral effects. No retail assets."""
import unittest

from spy_probe import Probe
from spy_trial import MARK, RECON, SITE, TEST, contrast, evaluate, layout, veteran


def row(frame, spy=False, rank=None, quantity=0, orders=(), offers=()):
    return dict(frame=frame, skills=[], ledger=dict(
        intents=orders, units=dict(SPY=int(spy), MTNK=quantity),
        queues=[["vehicle", "MTNK", 97]], unlocks=offers,
        assets=[["GAWEAP", 38, 40, 100]],
        roster=[[5, "MTNK", 40, 43, 100]] if rank is not None else [],
        ranks=[["MTNK", 40, 43, rank]] if rank is not None else []))


def witness(case, *, strike=True, credit=5000, debit=5000, power=(200, 200, 0, 0, 200),
            tech=False, missing=False, divert=False):
    transaction = ["infiltrate", TEST[case], *SITE, "SPY"]
    attack = [row(i * 16, spy=i == 1, orders=[transaction] if i == 1 and strike else [],
                  offers=["CCOMAND"] if i > 1 and tech else []) for i in range(5)]
    probe = [dict(frame=16 * i, spy=False, orders=[], power=p) for i, p in enumerate(power)]
    snapshots = []
    for i in (0, 2, 4):
        income, spent = (credit, debit) if i else (0, 0)
        a = dict(credits=10000 + income - (200 if i else 0), stats=dict(spent=200 if i else 0), objects=[])
        b = dict(credits=10000-spent, stats=dict(built=0, spent=spent), production=[],
                 power=[power[i], 0], objects=[] if missing and i else [[TEST[case], *SITE, 100]])
        snapshots.append(dict(frame=16*i, players=dict(p1=a, p2=b)))
    admitted = [dict(infiltrate=int(strike)), dict(produce=1) if divert else {}]
    return evaluate(case, attack, snapshots, admitted, probe)


class ReconEffects(unittest.TestCase):
    def experiment(self, case="plane", *, order=True, at=2, update=2, position=(82,54)):
        station, ability = RECON[case]
        clicks = f"r:1:superweapon:{ability}:{position[0]}:{position[1]}"
        records = [dict(frame=i*16, skills=["recon_view"] if i == update else [],
                        requests=[clicks] if i==1 and order else [],
                        ledger=dict(threats=[["GAPOWR", *MARK, 100, "p2"]] if i==at else []))
                   for i in range(9)]
        probe = [dict(frame=i*16, orders=[]) for i in range(9)]
        timeline = [dict(frame=0, players=dict(p1=dict(objects=[[station,51,79,100]]),
                                              p2=dict(objects=[["GAPOWR",*MARK,100]])))]
        return evaluate(case, records, timeline, [{"superweapon":int(order)},{}], probe)

    def test_no_shroud_needs_the_same_early_contact_and_no_scan(self):
        for case in RECON:
            visible = self.experiment(case, order=False, at=1, update=None)
            self.assertTrue(contrast(case, visible, visible, shroud=False))
            self.assertFalse(contrast(case, visible, visible, shroud=True))
            for change in (dict(at=2), dict(at=None), dict(order=True), dict(update=5)):
                with self.subTest(case=case, change=change):
                    bad = self.experiment(case, **dict(dict(order=False, at=1, update=None), **change))
                    self.assertFalse(contrast(case, bad, visible, shroud=False))
                    if not bad["orders"]:
                        self.assertFalse(contrast(case, visible, bad, shroud=False))

    def test_conversion_requires_both_rosters_and_a_clean_counterfactual(self):
        def trial(*, order=True, first=2, amount=4, dead=True, echo=True):
            ledger = [dict(frame=i*16,
                           requests=["r:1:superweapon:GeneticConverterSpecial:79:54"]
                           if order and i==1 else [],
                           skills=["mutation_arrival"] if i==first and echo else [],
                           ledger=dict(roster=[[j,"BRUTE",80,54,100] for j in range(amount)]
                                       if i>=first else [])) for i in range(5)]
            samples = [dict(frame=i*16, orders=[], infantry=[]
                            if dead and i>=2 else [["E1",79,54]]*4) for i in range(5)]
            history=[dict(frame=0, players=dict(p1=dict(objects=[["YAGNTC",51,79,100]])))]
            return evaluate("mutation",ledger,history,[dict(superweapon=int(order)),{}],samples)

        clean = trial(order=False,first=9,dead=False)
        self.assertTrue(contrast("mutation",trial(),clean,shroud=False))
        for setup in (dict(order=False),dict(first=1),dict(amount=0),dict(dead=False),dict(echo=False)):
            with self.subTest(setup=setup):
                self.assertFalse(contrast("mutation",trial(**setup),clean,shroud=False))
        self.assertFalse(contrast("mutation",trial(),trial(order=False),shroud=False))
        with self.assertRaisesRegex(ValueError,"leaked"):
            contrast("mutation", trial(), trial(), shroud=False)
        self.assertEqual(4,len(layout("mutation")[0]))

    def test_only_an_admitted_scan_with_a_new_marker_and_clean_control_qualifies(self):
        for case in RECON:
            clean = self.experiment(case,order=False,at=None,update=None)
            self.assertTrue(contrast(case,self.experiment(case),clean))
            self.assertFalse(contrast(case,self.experiment(case),
                                      self.experiment(case,order=False,update=None)))
            for cfg in (dict(order=False),dict(at=0),dict(at=1),dict(at=None),
                        dict(update=None),dict(update=0),dict(position=(10,10))):
                with self.subTest(case=case, cfg=cfg):
                    self.assertFalse(contrast(case,self.experiment(case,**cfg),clean))
            with self.assertRaisesRegex(ValueError, "leaked"):
                contrast(case, self.experiment(case),self.experiment(case))
            self.assertIn((1,"GAPOWR",*MARK), layout(case)[1])
        self.assertEqual("order",self.experiment("reveal",at=8)["evidence"])


class SpyEffects(unittest.TestCase):
    def test_money_requires_both_sides_and_order(self):
        self.assertEqual(5000, witness("cash")["transfer"])
        for args, expected in ((dict(strike=False), "no_order"),
                               (dict(debit=4000), "order"), (dict(credit=2000), "order"),
                               (dict(missing=True), "order")):
            with self.subTest(args=args):
                self.assertEqual(expected, witness("cash", **args)["evidence"])
        with self.assertRaisesRegex(ValueError, "unexpected production"):
            witness("cash", divert=True)

    def test_power_needs_supply_loss_and_recovery_after_entry(self):
        result = witness("power", credit=0, debit=0)
        self.assertEqual((32, 64), (result["frame"], result["restored"]))
        for power in [(0, 0, 0, 0, 200), (200, 200, 200, 200, 200),
                      (200, 200, 0, 0, 0)]:
            with self.subTest(power=power):
                self.assertEqual("order", witness("power", power=power)["evidence"])
        with self.assertRaisesRegex(ValueError, "sample gap"):
            witness("power", power=[200, 200, 0, 0, 200, 200])

    def test_unlock_and_legacy_comparison(self):
        yes = witness("tech", tech=True, credit=0, debit=0)
        no = witness("tech", strike=False, credit=0, debit=0)
        self.assertTrue(contrast("tech", yes, no))
        self.assertFalse(contrast("tech", yes, yes, legacy=True))
        with self.assertRaisesRegex(ValueError, "leaked"):
            contrast("tech", yes, yes)

    def test_promotion_requires_a_new_delivery_at_the_exit(self):
        first, next_body = row(160), row(176, rank=1, quantity=1)
        self.assertEqual([176, "MTNK", 40, 43, 1], veteran("factory", [first, next_body], 32))
        for change in (dict(queues=[]), dict(assets=[]), dict(ranks=[["MTNK", 12, 14, 1]]),
                       dict(units={"SPY": 1}), dict(queues=[["vehicle", "MTNK", 74]])):
            trial = row(160)
            trial["ledger"].update(change)
            self.assertIsNone(veteran("factory", [trial, next_body], 32), change)
        self.assertIsNone(veteran("factory", [first, row(176, rank=0, quantity=1)], 32))
        self.assertIsNone(veteran("factory", [first, next_body], 160))

    def test_a_brief_incursion_between_replay_snapshots_can_be_stopped(self):
        attack = [row(i*16) for i in range(3)]
        probe = [dict(frame=i*16, spy=(i == 1), orders=["infiltrate"] if i == 1 else [])
                 for i in range(3)]
        a = dict(credits=8300, objects=[["GAREFN", *SITE, 100]])
        b = dict(credits=10000, production=[], stats=dict(spent=0, built=0), objects=[])
        timeline = [dict(frame=f, players=dict(p1=a, p2=dict(b))) for f in (0, 48)]
        counts = [{}, {"infiltrate": 1}]
        active = evaluate("door", attack, timeline, counts, probe)
        self.assertEqual("no_transfer_after_attempt", active["evidence"])
        self.assertFalse(contrast("door", active, active))
        timeline[1]["players"]["p2"]["credits"] += 4150
        passive = evaluate("door", attack, timeline, counts, probe)
        self.assertTrue(contrast("door", active, passive))
        probe[1]["spy"] = False
        with self.assertRaisesRegex(ValueError, "spawn"):
            evaluate("door", attack, timeline, counts, probe)

    def test_probe_resolves_current_candidates_only(self):
        w = dict(frame=16, units=[dict(id="a", type="SPY")],
                 enemies=[dict(id="b", type="GAREFN", x=62, y=81)],
                 actions=[dict(id="k", unit="a", target="b", kind="infiltrate")])
        self.assertEqual([], Probe(False).act(w))
        probe = Probe(True)
        self.assertEqual(["k"], probe.act(w))
        self.assertEqual([], probe.act(w))
        self.assertEqual([], probe.act(dict(w, frame=336, enemies=[])))
        self.assertEqual([], probe.act(dict(w, frame=336, actions=[])))
        w["actions"][0]["id"] = "new"
        self.assertEqual(["new"], probe.act(dict(w, frame=336)))
        self.assertEqual([300], list(layout("shift")[2].values()))
