"""Explicit local integration checks after running terrain.py with defaults."""
import json
from collections import Counter
from hashlib import sha256
from atlas import ROOT, load_map, unpack
from rules_model import parse
from terrain import geometry, records, MAPS


def verify():
    oracle = ROOT/"third_party/vera20k/tools/spatial_oracle/map_queries.json"
    rows = json.loads(load_map(oracle,None))["predicates"]
    checks = [r for r in rows if r["kind"]=="playfield" and r["mode"]%256==0]
    errors = [r for r in checks if geometry(*r["bounds"],*r["xy"]) != r["inside"]]
    print("geometry",len(checks),"mismatches",len(errors))
    if len(checks)!=548 or errors:
        raise ValueError(errors[:2])
    rules = load_map(ROOT/"ini/rulesmd.ini",None)
    names = list(parse(rules)[0]["OverlayTypes"].values())
    for name in MAPS:
        raw = load_map(ROOT/"runtime/yr/multimd.mix",name)
        m = parse(raw.decode("latin1").encode())[0]
        grid = json.loads(load_map(ROOT/"runtime/ares/terrain"/(name+".json"),None))
        if grid["source"]!=sha256(raw).hexdigest() or grid["rules"]!=sha256(rules).hexdigest():
            raise ValueError(name+" changed inputs")
        size = list(map(int,m["Map"]["size"].split(",")))
        w,h = size[2:]
        expected = {(x,y):z for (x,y),(_,_,z) in records(m["IsoMapPack5"]).items()}
        cells = {(x+i,y):(bits,z) for y,x,n,bits,z in grid["rows"] for i in range(n)}
        if (len(cells)!=(2*w-1)*h or len(cells)!=sum(row[2] for row in grid["rows"])
                or {p:z for p,(_,z) in cells.items()}!=expected
                or grid["rows"]!=sorted(grid["rows"])
                or any(f&32 for f,z in cells.values())):
            raise ValueError(name+" row coverage/material")
        starts = [(int(p)%1000,int(p)//1000) for k,p in m["Waypoints"].items() if 0<=int(k)<8]
        ores = Counter(cells[i%512,i//512][0] for i,k in enumerate(unpack(m["OverlayPack"]))
                       if k!=255 and names[k].startswith(("TIB","GEM")))
        print(name,len(cells),len(starts),dict(ores))
        if not starts or not all(cells[p][0]==67 for p in starts) or not ores or any(f&2 for f in ores):
            raise ValueError(name+" start or resource mismatch")


if __name__=="__main__":
    verify()
