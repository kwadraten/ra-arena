import unittest

from atlas import unpack
from clearance import animation, catalog, harvest, hits, reduction, reduction_band
from clearance_probe import decide, observe, pack, summarize


def frame(n=528, land=5):
    return dict(frame=n,tick=n//16,maxOrdersPerStep=3,
                terrain=[dict(x=59,y=81,kind=land)],economy={"credits":3000},
                units=[dict(id="u1",type="MTNK",x=62,y=81,capabilities=["guard","stop"])],
                buildings=[dict(type="GACNST")],production=[dict(type="GAPOWR")],
                actions=[dict(kind="force_attack",unit="u1",x=59,y=81,id="test")])


def clear(n):
    v=frame(n,7)
    v["actions"].append(dict(kind="place",x=59,y=81,type="GAPOWR",id="offered"))
    return v


class Clearance(unittest.TestCase):
    def test_density_and_credit_are_different(self):
        self.assertEqual(reduction(None,1),(None,0))
        self.assertEqual(reduction(11,11),(0,11))
        self.assertEqual(reduction(11,12),(None,11))
        self.assertEqual(reduction(0,1),(None,0))
        with self.assertRaises(ValueError):
            reduction(5,-1)

    def test_harvest_needs_space_for_last_zero(self):
        self.assertEqual(harvest(11,11),dict(clear=False,creditable=11,attempts=11))
        self.assertEqual(harvest(0,1),dict(clear=True,creditable=0,attempts=1))
        for d in range(12):
            for s in range(14):
                ore=d
                cargo=0
                count=0
                while ore is not None and cargo<s:
                    ore,taken=reduction(ore,1)
                    count+=1
                    cargo+=taken
                self.assertEqual(harvest(d,s),dict(clear=ore is None,creditable=cargo,attempts=count))

    def test_animation_bands(self):
        wh=dict(animlist="a,b,c")
        self.assertEqual([animation(wh,x) for x in (0,24,25,49,50,100)],list("aabbcc"))
        self.assertIsNone(animation(dict(**wh,emeffect="yes"),20))
        self.assertIsNone(animation(wh,-1))

    def test_no_requirement_for_warhead_or_overlay_chain_for_crater(self):
        band=reduction_band(dict(damage="65"),dict(animlist="X"),{},{"X":{"crater":"yes"}})
        self.assertEqual(hits(11,band),(2,2))
        self.assertEqual(hits(6,band),(2,2))
        self.assertEqual(hits(5,band),(1,1))
        self.assertEqual(band["area"],0)

    def test_chance_is_not_guaranteed_and_height_gate(self):
        def at(h):
            return reduction_band(dict(damage="25"),dict(animlist="X"),{},
                                  {"X":dict(crater="yes",scorch="true")},height=h)
        self.assertEqual(hits(11,at(29)),(2,None))
        self.assertEqual(at(30)["maximum"],0)
        self.assertEqual(hits(11,at(30)),(None,None))

    def test_area_gate_separate_and_additive(self):
        def band(d=25,overlay="yes",wh="yes",enabled=True,art=None):
            return reduction_band(dict(damage=d),dict(tiberium=wh,animlist="x"),
                dict(tiberium="yes",chainreaction=overlay),{"x":art or {}},allow_area=enabled)
        self.assertEqual(hits(11,band()),(6,6))
        for denied in (band(d=9),band(overlay="no"),band(wh="0"),band(enabled=False)):
            self.assertEqual(denied["maximum"],0)
        self.assertEqual(band(art=dict(crater="yes"))["minimum"],8)
        self.assertEqual(hits(11,band(art=dict(tiberiumchainreaction="yes"))),(1,1))

    def test_rules_changes(self):
        rules=dict(OverlayTypes={"0":"Ore"},Ore=dict(tiberium="yes"),
                   VehicleTypes={"0":"Tank"},Tank=dict(primary="Shot"),
                   Shot=dict(damage="60",warhead="WH"),WH=dict(animlist="Fx"))
        a=catalog(rules,{"Fx":dict(crater="yes")})
        self.assertEqual(a["eligible"],[])
        self.assertEqual(a["vehicles"][0]["minimum"],6)
        rules["Ore"]["chainreaction"]="yes"
        b=catalog(rules,{})
        self.assertEqual(b["eligible"],["Ore"])
        self.assertIsNone(b["vehicles"][0]["maximum"])

    def test_lcw_roundtrip(self):
        grid=bytearray([255])*(512*512)
        grid[8191:8196]=bytes((27,27,27,102,102))
        self.assertEqual(unpack(pack(grid)),grid)

    def test_offer_current_actor_and_public_terrain_required(self):
        for key in ("terrain","actions","units"):
            v=frame()
            v[key]=[]
            self.assertIsNone(observe(v,"mtank")[0])
        for k,val in [("x",58),("y",82),("unit","another"),("kind","attack")]:
            v=frame()
            v["actions"][0][k]=val
            self.assertIsNone(observe(v,"mtank")[0])
        self.assertIsNone(observe(frame(528,7),"mtank")[0])

    def test_halt_first_and_delay_build(self):
        state={}
        def act(v):
            return decide(v,"stop",state,528,0,16)[0]
        self.assertEqual(act(frame()),["test"])
        self.assertEqual(act(frame(544)),[])
        self.assertEqual(act(clear(624)),["r:39:stop:u1"])
        self.assertEqual(act(clear(640)),["offered"])

    def test_same_tick_and_capability_guard(self):
        state={"actor":"u1"}
        self.assertEqual(decide(clear(624),"guard",state.copy(),528,0,0)[0],
                         ["r:39:guard:u1","offered"])
        v=clear(624)
        v["maxOrdersPerStep"]=1
        self.assertEqual(decide(v,"stop",state.copy(),528,0,0)[0],["r:39:stop:u1"])
        v["units"][0]["capabilities"]=[]
        with self.assertRaises(ValueError):
            decide(v,"stop",state,528,0,0)

    def test_order_does_not_prove_damage_or_placement(self):
        rows=[observe(frame(n),"mtank")[1] for n in (528,544)]
        rows.append(observe(clear(560),"mtank")[1])
        s=summarize(rows)
        self.assertEqual((s["orders"],s["cleared"],s["sent"],s["built"]),(2,560,560,None))


if __name__=="__main__":
    unittest.main()
