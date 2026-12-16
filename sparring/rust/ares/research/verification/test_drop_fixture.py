"""python -B -m unittest test_drop_fixture"""
import unittest

from check_drop import audit, launches, projection
from drop_fixture import DROP_CASES, prepare_drop
from fixtures import replace_section


def map_data():
    return dict(Waypoints={"0":"81056","1":"54082"},
                Structures={"0":"Neutral,CAMORR08,256,64,77,0,None"})


def sequence():
    wire=[]
    observations=[]
    for i in range(5):
        f=i*16
        wire.extend([f"VR {f} 80","p\t200\t0\t0"])
        wire.append("e\t41\t73\t76\tbuilding\tNAWEAP\t95")
        if i>=2:
            wire.append("o\t1\t22\t22\taircraft\tPDPLANE\t400\t400")
        if i>=3:
            wire.extend(["o\t2\t23\t22\tinfantry\tE1\t125\t125",
                         "o\t3\t22\t21\tinfantry\tE1\t125\t125"])
        if i==4:
            wire.append("a\tattack\t2\t70\t0")
        tags={1:["drop_claim","drop_raid"],3:["drop_cohort"]}.get(i,[])
        row=dict(skills=tags,ledger=dict(schema=1,balance=200,assets=[["AMRADR",60,80,100]],
                                         units=dict(E1=2 if i>=3 else 0,PDPLANE=int(i>=2))))
        observations.append((f,200,None,None,None,None,row))
    wire.append("verified hashes=80 final_tick=80 hash=abc")
    return observations,wire


class Drop(unittest.TestCase):
    def test_one_time_charge_without_payload_or_recharge_override(self):
        for case in DROP_CASES:
            m=map_data()
            raw=prepare_drop(b"",m,case,replace_section)
            self.assertEqual(raw.count(b"129,11,6,0,0,0,0,100"),1)
            self.assertIn(b",AMRADR,",raw)
            self.assertEqual(b",NAWEAP," in raw, case in ("drop-raid","drop-front"))
            self.assertEqual(b"6,E2" in raw, case in ("drop-west", "drop-east"))
            self.assertNotIn(b"RechargeTime",raw)
            self.assertNotIn(b"[PDPLANE]",raw)
            self.assertEqual(m,map_data())
        for key,value in [("Actions",{"f1ce0901":"x"}),("AMRADR",{"Power":"0"}),
                          ("Structures",{"1":"Neutral,X,256,60,80,0,None"})]:
            with self.assertRaises(ValueError):
                prepare_drop(b"",dict(map_data(),**{key:value}),"drop-front",replace_section)

    def test_delayed_ingress_only_changes_waypoint(self):
        west,east=[prepare_drop(b"",map_data(),f"drop-{k}",replace_section) for k in ("west","east")]
        self.assertIn(b"1,13,0,58",west)
        self.assertEqual(west.replace(b"24=80046",b"24=81065"),east)
        with self.assertRaises(ValueError):
            prepare_drop(b"",dict(map_data(),TeamTypes={"931":"keep"}),"drop-east",replace_section)

    def test_execute_tick_alignment_and_matching_seat(self):
        shot=dict(sw_type_id=8,target_rx=22,target_ry=22)
        cmd=dict(owner=0,execute_tick=17,payload=dict(LaunchSuperWeapon=shot))
        ticks=[dict(tick=i+1,commands=[]) for i in range(32)]
        ticks[0]["commands"].append({"owner":1})
        ticks[16]["commands"].append(cmd)
        self.assertEqual(launches(ticks,32),[(16,22,22)])
        cmd["execute_tick"]=18
        with self.assertRaises(ValueError):
            launches(ticks,32)

    def test_separate_flight_growth_and_attack(self):
        rows,wire=sequence()
        view=projection(wire,80,"abc")
        report=audit(rows,view,[(16,22,22)])
        self.assertEqual(report["first"]["nearby_growth"],48)
        self.assertEqual(report["first"]["infantry_attack_available"],64)
        self.assertEqual(report["first"]["passed_near"],32)
        self.assertEqual(report["pre_attack_cell_additions_removals"],[[48,2,0]])
        self.assertEqual(report["first_infantry_to_offer"],16)
        with self.assertRaises(ValueError):
            projection(wire,80,"abc123")
        with self.assertRaises(ValueError):
            audit(rows,view,[])
        with self.assertRaises(ValueError):
            audit(rows,view,[(16,60,60)])
        rows[-1][-1]["ledger"]["units"]["E1"]=0
        with self.assertRaises(ValueError):
            audit(rows,view,[(16,22,22)])

    def test_descent_claim_needs_prior_cohort_and_distinct_actors(self):
        rows,wire=sequence()
        view=projection(wire,80,"abc")
        rows[3][-1]["dropStatus"]={"falling":[7,8],"landed":[]}
        rows[4][-1]["dropStatus"]={"falling":[8],"landed":[[7,22,22]]}
        result=audit(rows,view,[(16,22,22)])
        self.assertEqual(result["status"]["peak_falling"],2)
        self.assertEqual(result["status"]["peak_landed"],1)
        rows[4][-1]["dropStatus"]["falling"].append(7)
        with self.assertRaises(ValueError):
            audit(rows,view,[(16,22,22)])
        rows[2][-1]["dropStatus"]=rows[3][-1]["dropStatus"]
        with self.assertRaisesRegex(ValueError,"before public cohort"):
            audit(rows,view,[(16,22,22)])

    def test_losses_before_arrival_are_not_negative_growth_at_release(self):
        rows,wire=sequence()
        view=projection(wire,80,"abc")
        for i in range(2):
            rows[i][-1]["ledger"]["units"]["E1"]=2
            view[i]["E1"]=[(5,5),(6,6)]
        # The last pre-overflight sample still has two troops, so replacing
        # two elsewhere with two nearby cannot itself prove new arrivals.
        with self.assertRaises(ValueError):
            audit(rows,view,[(16,22,22)])
