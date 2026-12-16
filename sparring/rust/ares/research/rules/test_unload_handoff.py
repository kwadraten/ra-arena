"""Pairs are synthetic, no executable or real replay needed."""
from unittest import TestCase

from unload_handoff import SETUP, check, compare, prelude


def sample(on):
    _,start,end,_,_,ref,_,capacity=SETUP["CMIN"]
    full=start+304
    empty=full+(64 if on else 96)
    rows=[]
    ticks=[{"commands":[]} for _ in range(end)]
    for frame in range(start,end,16):
        cargo=min(capacity,1+(frame-start)//16) if frame<empty else 0
        pos=[8,6] if not cargo else [12,8]
        skills=[]
        if on and frame==full:
            skills.append("miner_first_full")
            ticks[full]["commands"].append(dict(owner=0,execute_tick=full+1,
                                               payload={"MegaMission":{"mission":"Enter"}}))
        if frame==empty:
            skills.append("miner_emptied")
        rows.append(dict(frame=frame,skills=skills,ledger=dict(assets=[[ref,5,5]],
                         balance=700+(500 if frame>=empty else 0),queues=[],
                         harvest=[["CMIN",*pos,100,cargo]])))
    return rows,dict(faults=None,reason="maxFrames reached",frames=[end],
                     ordersByKind=[{"enter":int(on)}]),ticks


class HandoffTests(TestCase):
    def test_opening(self):
        self.assertEqual(prelude("HARV"),
                         "1968,0:deploy,32:produce:NAPOWR,368:place:NAPOWR,384:produce:NAREFN,1632:place:NAREFN")
        self.assertTrue(prelude("CMIN").endswith("1792:place:GAREFN"))

    def test_reject_intent_without_receipt(self):
        rows,result,ticks=sample(True)
        ticks[2480]["commands"].clear()
        with self.assertRaisesRegex(ValueError,"receipt"):
            check("CMIN","on",rows,result,ticks)

    def test_reject_wrong_dock(self):
        rows,result,ticks=sample(True)
        rows[23]["ledger"]["harvest"][0][1]=9
        with self.assertRaisesRegex(ValueError,"dock"):
            check("CMIN","on",rows,result,ticks)

    def test_pair(self):
        left,right=sample(True),sample(False)
        a=check("CMIN","on",*left)
        b=check("CMIN","off",*right)
        self.assertEqual(compare(left[0],right[0],a,b,2481)["advance"],32)
        with self.assertRaisesRegex(ValueError,"matched"):
            compare(left[0],right[0],a,b,32)
        right[0][24]["ledger"]["balance"]+=1
        with self.assertRaisesRegex(ValueError,"confound"):
            compare(left[0],right[0],a,b,2481)
