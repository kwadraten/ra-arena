import unittest

from unload import choose, command, summarize, verify


def view(f=384,cargo=5,other=None):
    trucks=[dict(type="CMIN",id="a",x=61,y=92,cargo=cargo,capabilities=["enter","stop"])]
    if other is not None:
        trucks.append(dict(type="CMIN",id="b",x=63,y=92,cargo=other,capabilities=["enter"]))
    return dict(frame=f,tick=f//16,actions=[],units=trucks,
                buildings=[dict(type="GAREFN",id="ref",x=58,y=85,health=100)])


class Unload(unittest.TestCase):
    def test_invalid_action_needs_current_receipt_and_visible_identities(self):
        rows=[dict(f=0,trucks=[["u1",60,89,5]],dock=[["b1",58,85,100]],
                   money=1000,sent=["r:0:enter:u1:b1"])]
        result=dict(faults={"p1":"invalid_action"},frames=[0,0])
        self.assertEqual(verify(rows,result)["reason"],result["faults"])
        for token in ("r:1:enter:u1:b1","r:0:enter:u2:b1","r:0:enter:u1:b2","r:0:stop:u1"):
            rows[0]["sent"]=[token]
            with self.assertRaises(ValueError):
                verify(rows,result)

    def test_redirect_requires_second_own_dock_and_cargo(self):
        s={"ids":["a"],"start":384}
        v=view(832)
        self.assertEqual(choose(v,"alternate","CMIN",448,s),[])
        v["buildings"].append(dict(type="GAREFN",id="alt",x=46,y=83))
        self.assertEqual(choose(v,"alternate","CMIN",448,s),["r:52:enter:a:alt"])
        v["units"][0]["cargo"]=0
        self.assertEqual(choose(v,"alternate","CMIN",448,s),[])

    def test_entry_requires_capability_current_truck_and_matching_refinery(self):
        v=view()
        self.assertIsNone(command(v,v["units"][0],"enter",None))
        self.assertIsNone(command(v,v["units"][0],"enter",dict(type="GAWEAP",id="other")))
        for field in ("buildings","units"):
            v=view()
            v[field]=[]
            self.assertEqual(choose(v,"partial","CMIN",0,{}),[])
        v=view()
        v["units"][0]["capabilities"]=[]
        self.assertEqual(choose(v,"partial","CMIN",0,{}),[])

    def test_one_click_and_delay(self):
        s={}
        for f in (368,384,400,416,432,448):
            ids=choose(view(f,20 if f>=384 else 19),"natural","CMIN",32,s)
            self.assertEqual(ids,["r:26:enter:a:ref"] if f==416 else [])

    def test_distinguish_single_batch_and_late_request(self):
        self.assertEqual(choose(view(other=7),"pair","CMIN",0,{}),
                         ["r:24:enter:a:ref","r:24:enter:b:ref"])
        s={}
        self.assertEqual(choose(view(other=7),"stagger","CMIN",16,s),["r:24:enter:a:ref"])
        self.assertEqual(choose(view(400,5,8),"stagger","CMIN",16,s),["r:25:enter:b:ref"])

    def test_release_clock_begins_on_empty(self):
        s={}
        choose(view(other=7),"released","CMIN",128,s)
        for f in range(400,592,16):
            ids=choose(view(f,0 if f>=448 else 5,10),"released","CMIN",128,s)
            self.assertEqual(ids,["r:36:enter:b:ref"] if f==576 else [])

    def test_new_refinery_time_uses_first_observed_not_sale(self):
        s=dict(lost=800,ids=["a"])
        for f in range(3040,3152,16):
            ids=choose(view(f,20),"new","CMIN",80,s)
            self.assertEqual(ids,["r:195:enter:a:ref"] if f==3120 else [])

    def test_automatic_free_miner_has_no_harvest_orders(self):
        s={}
        for f in range(1904,2080,16):
            self.assertEqual(choose(view(f,20),"live","CMIN",0,s),[])
        self.assertEqual(choose(view(2080,20),"live-full","CMIN",0,s),["r:130:enter:a:ref"])

    def test_payment_requires_same_truck(self):
        def row(frame,truck,cargo,credits):
            return dict(f=frame,trucks=[[truck,60,89,cargo]],money=credits,sent=[])
        rows=[row(0,"old",5,1000),row(16,"new",0,1300),row(32,"new",2,1300),row(48,"new",0,1350)]
        self.assertEqual(summarize(rows,dict(faults=None))["emptied"],[[48,"new",2,50]])


if __name__=="__main__":
    unittest.main()
