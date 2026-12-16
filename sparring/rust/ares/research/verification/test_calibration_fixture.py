from copy import deepcopy
import unittest

from calibration_fixture import CALIBRATION, TARGET, prepare_calibration
from check_fire_clock import DAMAGE, compatible, evaluate, extract, fit
from fixtures import replace_section


def trace():
    rows=[]
    for n in range(6):
        hp=90 if n>=4 else 100
        examples=[]
        if n>=2:
            lo,hi=(26,50) if n>=4 else (0,0)
            examples=[["MTNK","NAHAND",16*(n-1),DAMAGE,58 if n==5 else DAMAGE,lo,hi,False]]
        orders=[["MTNK",40,75,*TARGET,hp]] if n==1 else []
        row=dict(frame=16*n,ledger=dict(sites=[[*TARGET,hp]],units={"MTNK":1},
                 runners=[["MTNK",40,75,100]],attacks=orders),
                 calibration=dict(examples=examples,forecast=[["MTNK","NAHAND",DAMAGE]]))
        rows.append(row)
    return rows


class CalibrationTests(unittest.TestCase):
    def test_interventions(self):
        source={"Waypoints":{"0":"81056","1":"54082"}}
        starts=set()
        for fixture in CALIBRATION:
            data=prepare_calibration(b"",source,fixture,replace_section)
            self.assertIn(b"ClickRepairable=no",data)
            starts.add(data)
        self.assertEqual(len(starts),len(CALIBRATION))
        for bad in (dict(MTNK={"Speed":"0"}),dict(Tags={"f1caaa02":"x"})):
            with self.assertRaises(ValueError):
                prepare_calibration(b"",source|bad,"cal-fit-mid",replace_section)

    def test_censored_drop_and_closed_interval(self):
        self.assertEqual(compatible(0),(1,24))
        self.assertEqual(compatible(100),(500,500))
        with self.assertRaises(ValueError):
            compatible(96)
        report=extract(trace())
        self.assertEqual(report["visible_drops"],[64])
        windows=report["accepted"]
        self.assertEqual(len(windows),1)
        self.assertEqual(windows[0]["delay"],48)
        self.assertEqual(evaluate(windows,0)["outside"],3)
        self.assertEqual(evaluate(windows,40)["outside"],0)

    def test_frozen_fit_and_phase(self):
        report=extract(trace())
        split={"cal-fit-near":report,"cal-fit-mid":report,"cal-test-mid":deepcopy(report)}
        split["cal-test-mid"]["accepted"][0]["delay"]=16
        self.assertEqual(fit(split),40)
        no_drop=report["accepted"][0]
        no_drop["delay"]=None
        with self.assertRaises(ValueError):
            fit(split)
        delayed=[dict(age=32, intervals=[(0,0),(26,50),(26,50),(26,50)])]
        self.assertEqual(evaluate(delayed,40,True)["outside"],0)
        self.assertEqual(evaluate(delayed,40)["outside"],1)

    def test_do_not_promote_orders_to_hits(self):
        rows=trace()
        for row in rows[2:]:
            row["ledger"]["sites"][0][3]=100
            row["calibration"]["examples"][0][5:7]=[0,0]
        self.assertIsNone(extract(rows)["accepted"][0]["delay"])
        self.assertEqual(extract(rows)["visible_drops"],[])
        for reason in ("healed","movement_or_ambiguity","runtime_filter","reissue"):
            rows=trace()
            if reason=="healed":
                rows[-1]["ledger"]["sites"][0][3]=100
            elif reason=="movement_or_ambiguity":
                rows[3]["ledger"]["sites"]*=2
            elif reason=="runtime_filter":
                rows[3]["calibration"]["examples"]=[]
            else:
                rows[3]["ledger"]["attacks"]=rows[1]["ledger"]["attacks"]
            self.assertEqual(extract(rows)["dropped"][reason],1)
            self.assertEqual(extract(rows)["accepted"],[])
        malformed=trace()
        malformed[3]["calibration"]["examples"][0][6]=18
        with self.assertRaises(ValueError):
            extract(malformed)


if __name__=="__main__":
    unittest.main()
