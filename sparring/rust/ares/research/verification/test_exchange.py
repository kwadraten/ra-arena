"""Synthetic opposite-side and corruption tests for check_exchange.py."""
import csv
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

import check_exchange as check


def unit(code):
    return dict(id=code, register="VehicleTypes", defined=True, hp=100,
                price=300 if code=="A" else None, speed=10, capacity=0, leash=0,
                primary="None", secondary="None", suicideSlots=[code=="A",False],
                building=False, air=False, naval=False, control=False, parasite=False,
                immuneToControl=False, immuneToParasite=False, crush=False, passive=True,
                oreLoad=None, gemsLoad=None, discountPer1000=None, queue=None,
                stages=None,fragments=[None,None])


class Stream(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)
        self.ini=self.root/"test.ini"
        self.ini.write_bytes(b"Tiny")
        self.path=self.root/"table.jsonl"
        digest=sha256(b"Tiny").hexdigest()
        self.catalog=[unit("A"),unit("B")]
        self.header=dict(schema=2,source=digest,model=sha256(digest.encode()).hexdigest(),
                         columns=check.COLUMNS,scenarios=check.SCENARIOS,
                         trialColumns=check.TRIAL, step=4,horizon=640,catalog=self.catalog)
        e={s["id"]:dict(hp=100,cost=s["price"],kind=s["register"],evidence="rules",
                         armor="wood",countries={"test":"candidate"}) for s in self.catalog}
        (self.root/"mechanisms.json").write_text(json.dumps(dict(schema=1,sha256=digest,entities=e)))
        with (self.root/"matrix.csv").open("w",newline="") as f:
            writer=csv.writer(f)
            writer.writerow(["a","b","a_mode","ratio_b_over_a","legacy_primary_ratio"])
            for a in e:
                for b in e:
                    writer.writerow([a,b,"conditional","",""])
        self.rows=[
            [0,0,"conditional","conditional",False,[None]*6,None],
            [0,1,"direct","utility",True,[[100,50,300,None,16,None,1,0,0,0] for _ in range(6)],
             {"selfDestructs":True}],
            [1,0,"utility","direct",True,[[50,100,None,300,None,16,0,1,0,0] for _ in range(6)],
             {"otherSelfDestructs":True}],
            [1,1,"utility","utility",False,[[0,0,None,None,None,None,0,0,0,0]]*6,None],
        ]

    def verify(self):
        with self.path.open("w") as f:
            for row in [self.header]+self.rows:
                f.write(json.dumps(row)+"\n")
        return check.verify(self.path,self.ini,self.root,{"B"})

    def test_stream_separates_neutral_outcome_unknown_price_and_passive_gain(self):
        r=self.verify()
        self.assertEqual(r["totals"]["computed_trials"],18)
        self.assertEqual(r["totals"]["null_trials"],6)
        self.assertEqual(r["candidate"]["only_unopposed"],["B"])
        self.assertEqual(r["candidate"]["sources_by_metric"].get("with_launch",0),0)
        self.assertEqual(r["special"]["pairs_by_metric"]["pairs"],2)
        self.catalog[1]["price"]=0
        with self.assertRaisesRegex(ValueError,"body/price"):
            self.verify()

    def test_column_order_source_definition_and_coverage(self):
        for attr,wrong in [("schema",3),("source","x"),("model","a"*64),
                           ("catalog",self.catalog[::-1]),("scenarios",["close5"])]:
            old=self.header[attr]
            self.header[attr]=wrong
            with self.assertRaises(ValueError,msg=attr):
                self.verify()
            self.header[attr]=old
        self.rows.reverse()
        with self.assertRaisesRegex(ValueError,"order"):
            self.verify()
        self.rows.reverse()
        self.rows.append(self.rows[-1])
        with self.assertRaisesRegex(ValueError,"extra"):
            self.verify()
        self.rows=self.rows[:-2]
        with self.assertRaisesRegex(ValueError,"truncated"):
            self.verify()

    def test_hp_cash_clock_and_unknown_are_distinct(self):
        for k,bad in [(0,101),(2,299),(3,0),(4,15),(4,None),(6,2),(7,1),(8,2)]:
            t=self.rows[1][5][0]
            old=t[k]
            t[k]=bad
            with self.assertRaises(ValueError,msg=k):
                self.verify()
            t[k]=old
        self.rows[0][5][0]=[0]*10
        with self.assertRaisesRegex(ValueError,"conditional"):
            self.verify()
        self.rows[0][5][0]=None
        self.assertEqual(self.verify()["totals"]["rows"],4)

    def test_bad_status_control_and_child_bounds(self):
        b,a=self.catalog
        a["capacity"]=1
        check.conditions({"control":dict(slots=1,limit=0,temporary=300,release=0)},a,b,"conditional","direct")
        with self.assertRaises(ValueError):
            check.conditions({"control":dict(slots=1,limit=0,temporary=300,release=300)},a,b,"conditional","direct")
        with self.assertRaises(ValueError):
            check.conditions({"status":dict(name="Lift",min=9,range=5,updates=0)},a,b,"conditional","utility")
        s=dict(children=2,events=5,hp=40,reload=100,regenerate=200,
               damagePerEvent=25,intercepted=0,allArrive=100)
        check.conditions({"sortie":s},a,b,"conditional","direct")
        for value in [dict(intercepted=5),dict(allArrive=250),dict(events=0)]:
            with self.assertRaises(ValueError):
                check.conditions({"sortie":s|value},a,b,"conditional","direct")


if __name__=="__main__":
    unittest.main()
