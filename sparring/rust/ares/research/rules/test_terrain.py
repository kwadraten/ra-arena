import base64
import struct
import unittest

import terrain as t


def pack(raw):
    data = bytes([17+len(raw)])+raw+b'\x11\0\0'
    return {"1":base64.b64encode(struct.pack("<HH",len(data),len(raw))+data).decode()}


class TerrainTests(unittest.TestCase):
    def test_lzo_overlap_truncation_and_bad_sizes(self):
        data = bytes([18,65,64,0,17,0,0])
        for bad,size in ((data[:-1],4),(data,3),(data,5),(data+b"!",4),(bytes([66,0]),3)):
            with self.subTest(bad=bad,size=size), self.assertRaises(ValueError):
                t.lzo(bad,size)
        self.assertEqual(t.lzo(data,4),b"AAAA")

    def test_iso_record_order_and_duplicate_rejection(self):
        raw = struct.pack("<hhiBBB",81,56,65535,2,7,0)
        for bad in (raw*2,raw[:-1],b"\xff\xff"+raw[2:]):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                t.records(pack(bad))
        self.assertEqual(t.records(pack(raw+bytes(4))),{(81,56):(65535,2,7)})

    def test_invalid_tmp_then_sparse_and_present(self):
        hdr = struct.pack("<6I",2,1,60,30,0,24)
        with self.assertRaises(ValueError):
            t.tmp(hdr)
        self.assertEqual(t.tmp(hdr+bytes(41)+bytes([9,4])+bytes(9)),{1:(9,4)})

    def test_tile_registration(self):
        self.assertEqual(t.catalog(b"[TileSet0000]\nFileName=a\nTilesInSet=2\n", "sno"),
                         ["A01.SNO","A02.SNO"])

    def test_land_masks(self):
        rules = {"Clear":dict(track="100%",foot="100%",buildable="yes"),
                 "Water":dict(track="0%",foot="0%"),
                 "Tiberium":dict(track="0%",foot="80%"),
                 "Fence":dict(wall="yes")}
        for raw,ramp,overlay,expected in ((13,0,255,67),(13,1,255,65),(9,0,255,4),
                (9,0,24,12),(13,0,0,64),(13,0,1,16),(32,0,255,32)):
            with self.subTest(raw=raw,ramp=ramp,overlay=overlay):
                self.assertEqual(t.classify((raw,ramp),overlay,["TIB01","Fence"]+[""]*23,rules),expected)

    def test_a_neutral_gate_can_link_a_bridge_but_cannot_make_water_walkable(self):
        sections = {"Structures":{"0":"Neutral,Door,256,4,5","1":"France,Door,256,9,5",
                                 "2":"Neutral,Wall,256,4,6"}, "Terrain":{"5005":"TREE"}}
        rules = {"Door":{"gate":"yes","image":"wide"}, "Wall":{"gate":"no"}}
        blocked,gates=t.obstacles(sections,rules,{"wide":{"foundation":"3x1"}})
        self.assertEqual(gates,{(4,5),(5,5),(6,5)})
        self.assertTrue({(5,5),(9,5),(10,5),(11,5),(4,6)}<=blocked)
        def mask(p, bits=67):
            return t.occupied_mask(bits,p,blocked,gates,lambda x,y:True)
        self.assertEqual(mask((4,5)),t.FOOT|t.TRACK)
        self.assertEqual(mask((5,5)),t.BLOCK)
        self.assertEqual(mask((6,5),t.WATER),t.WATER)
        self.assertEqual(mask((6,5),t.UNKNOWN),t.UNKNOWN)
        self.assertEqual(mask((9,5)),t.BLOCK)
        self.assertEqual(mask((4,6)),t.BLOCK)
        self.assertEqual(mask((4,4)),67)

    def test_geometry_and_row_runs(self):
        self.assertTrue(t.geometry(-2147483648,-2147483647,-2147483648,
                                   -32768,-32768,-2147483597,50))
        inside = t.inside(dict(size="0,0,70,60",localsize="2,7,66,47"))
        self.assertFalse(inside(42,42))
        self.assertTrue(inside(42,43))
        self.assertTrue(inside(90,90))
        self.assertFalse(inside(90,91))
        self.assertFalse(inside(82,16))
        self.assertEqual(t.compress({(4,3):(0,1),(1,3):(0,0),(2,3):(0,0),
                                     (5,3):(0,2),(1,4):(0,2),(6,3):(1,2)}),
                         [[3,1,2,0,0],[3,4,1,0,1],[3,5,1,0,2],[3,6,1,1,2],[4,1,1,0,2]])


if __name__ == "__main__":
    unittest.main()
