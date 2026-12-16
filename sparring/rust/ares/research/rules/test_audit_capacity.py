import unittest
from audit_capacity import audit, clock_sample


def frame(at, step, balance=900):
    return {'frame':at,'ledger':{
        'balance':balance,'output':100,'drain':90,
        'assets':[['GAWEAP',8,8,100,-25,'vehicle'],['NAWEAP',2,3,100,-25,'vehicle']],
        'units':{},'queues':[['vehicle','MTNK',step*100//54,'building',0]],
        'vehicles':[],'boxes':[],'build':[]}}


def rules():
    return {'General':{'buildspeed':'.7','multiplefactory':'.8','minlowpowerproductionspeed':'.5',
                       'maxlowpowerproductionspeed':'.8','lowpowerpenaltymodifier':'1'},
            'MTNK':{'cost':'700','buildtimemultiplier':'1.5'}}


class CapacityAudit(unittest.TestCase):
    def test_stage_bounds_and_control(self):
        rows=[frame(16*i, int(16*i/9)) for i in range(4)]
        self.assertEqual(audit(rows,rules())['clocks']['vehicle/2'],{'ok':1,'one_miss':1})
        rows[-1]=frame(48,4)
        self.assertEqual(audit(rows,rules())['clocks']['vehicle/2'],{'miss':1,'one_miss':0})
        rows[-1]=frame(48,4,99)
        self.assertIsNone(clock_sample(rows,'vehicle',rules(),{}))
        rows[-1]=frame(64,6)
        self.assertIsNone(clock_sample(rows,'vehicle',rules(),{}))

    def test_weak_box_evidence_is_distinct_from_confirmed_yard(self):
        rows=[frame(i*16,i) for i in range(4)]
        rows[0]['ledger']['boxes']=[[2,8]]
        rows[1]['ledger']['units']={'PCV':1}
        rows[1]['ledger']['vehicles']=[['PCV',2,7,'YACNST',1,6,True]]
        rows[2]['ledger']['units']={'PCV':1}
        rows[2]['ledger']['vehicles']=[['PCV',2,7,'YACNST',1,6,False]]
        self.assertEqual(audit(rows,rules())['possible_box'],[[16,'PCV',2,7]])
        self.assertFalse(audit(rows,rules())['deployed'])
        rows[3]['ledger']['assets'].append(['YACNST',1,6,100,0,'building'])
        self.assertEqual(audit(rows,rules())['deployed'],[[16,48,'YACNST',1,6]])
        rows[1]['ledger']['vehicles'][0][4]=2
        self.assertFalse(audit(rows,rules())['deployed'])
        self.assertEqual(audit(rows,rules())['moved_before_deploy'],[[16,48,'YACNST',1,6]])
        rows[0]['ledger']['units']={'PCV':1}
        self.assertFalse(audit(rows,rules())['possible_box'])

    def test_missing_ledger(self):
        with self.assertRaises(ValueError):
            audit([{'frame':1}],rules())
