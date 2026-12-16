import base64
import struct
import unittest

from atlas import block, build, regions, territory, unpack


def chunks():
    # 512 x 512 independent synthetic overlay. First pair is ore + gems.
    first = bytes([130, 0, 1, 254, 254, 31, 255, 128])
    rest = bytes([254, 0, 32, 255, 128])
    return base64.b64encode(b"".join(struct.pack("<HH",len(b),8192)+b
                                     for b in [first]+[rest]*31)).decode()


class MapTests(unittest.TestCase):
    def test_chunk_order_relative_absolute(self):
        s=chunks()
        layer=unpack({"2":s[20:],"1":s[:20]})
        self.assertEqual(layer[:3],b"\0\1\xff")
        self.assertEqual(block(bytes([129,7,0,1,192,0,0,255,2,0,0,0,128]),9),bytes([7]*9))

    def test_invalid_chunk_size_and_pointers(self):
        for bad in [b"", b"\x00\x01", b"\xc0\x00\x00", b"\xfe\x03\x00\x01", b"\x82\x01"]:
            with self.subTest(data=bad),self.assertRaises(ValueError):
                block(bad,2)
        with self.assertRaises(ValueError):
            unpack({"1":"AAAA"})

    def test_cluster_medoid_and_contest_boundary(self):
        c={(0,0):False,(1,0):True,(2,0):False,(3,1):True,(7,0):True}
        self.assertEqual(regions(c),[dict(cell=(1,0),count=3,gems=1),
                                     dict(cell=(3,1),count=1,gems=1),dict(cell=(7,0),count=1,gems=1)])
        self.assertEqual(territory(c,{0:(0,0),1:(7,0)}),{"0":2,"contested":2,"1":1})

    def test_bales_use_overlay_data_per_cell_and_type(self):
        cells={(0,0):False,(0,1):True,(1,0):False,(6,1):True}
        density=bytearray(1024)
        density[512]=11
        density[1]=6
        self.assertEqual([r["bales"] for r in regions(cells,density)],[[8,12],[0,1]])
        self.assertTrue(all("bales" not in r for r in regions(cells)))

    def test_same_name_changed_map_and_rules(self):
        data=("[Map]\nSize=0,0,40,40\n[Waypoints]\n0=15009\n1=12033\n"
              "[Structures]\n0=Neutral,CAOILD,256,5,6\n[OverlayPack]\n1="+chunks()).encode()
        rules=b"[OverlayTypes]\n1=TIB01\n2=GEM01"
        a=build(data,rules,[0,1])
        self.assertEqual(a["starts"],{0:(9,15),1:(33,12)})
        self.assertEqual(a["tech"],[("CAOILD",5,6)])
        self.assertEqual(a["objects"],[])
        self.assertEqual(build(data+b"\n[Terrain]\n15008=TREE01",rules,[0,1])["objects"],[("TREE01",8,15)])
        with self.assertRaises(ValueError):
            build(data+b"\n[Terrain]\n18000=TREE01\n18512=TREE01",rules,[0,1])
        self.assertEqual((a["ore_cells"],a["gem_cells"]),(1,1))
        self.assertNotEqual(a["source"],build(data+b"\n",rules,[0,1])["source"])
        self.assertNotEqual(a["rules"],build(data,rules+b"\n",[0,1])["rules"])
        with self.assertRaises(ValueError):
            build(data,rules,[1,1])
        with self.assertRaises(ValueError):
            build(data+b"\n[OverlayTypes]\n1=X",rules,[0,1])
