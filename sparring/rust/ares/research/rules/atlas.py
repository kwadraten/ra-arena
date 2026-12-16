"""Stock map overlay and strategic resource geometry. See ATLAS.md."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import struct
import sys
from collections import Counter
from rules_model import parse, MAX_BYTES

ROOT = Path(__file__).resolve().parents[5]
TECH = {"CAOILD", "CAAIRP", "CAMACH", "CATHOSP", "CAHOSP", "CAOUTP", "CASLAB", "CAPOWR"}


def block(data, size):
    pos = 0
    out = bytearray()
    def take(n):
        nonlocal pos
        if pos + n > len(data):
            raise ValueError("short LCW")
        pos += n
        return data[pos-n:pos]
    def read(n):
        return int.from_bytes(take(n), "little")
    while pos < len(data):
        cmd = read(1)
        if cmd == 128:
            break
        if cmd < 128:
            n = (cmd >> 4) + 3
            start = len(out) - ((cmd & 15)*256 + read(1))
        elif cmd < 192:
            out.extend(take(cmd-128))
            continue
        elif cmd == 254:
            n = read(2)
            if len(out)+n > size:
                raise ValueError("fill overflow")
            out.extend(take(1)*n)
            continue
        else:
            n = read(2) if cmd == 255 else cmd-189
            start = read(2)
        if not 0 <= start < len(out) or len(out)+n > size:
            raise ValueError("bad reference")
        for i in range(n):
            out.append(out[start+i])
    if len(out) != size:
        raise ValueError("LCW size")
    return out


def unpack(rows):
    data = base64.b64decode("".join(rows[k] for k in sorted(rows, key=int)), validate=True)
    pos = 0
    out = bytearray()
    while pos < len(data):
        if pos+4 > len(data):
            raise ValueError("short chunk header")
        length, size = struct.unpack_from("<HH", data, pos)
        pos += 4
        if not 0 < size <= 8192 or pos+length > len(data) or size+len(out)>512**2:
            raise ValueError("bad chunk")
        out.extend(block(data[pos:pos+length], size))
        pos += length
    if len(out) != 512**2:
        raise ValueError("overlay dimensions")
    return out


def load_map(path, name):
    if name:
        # Explicit offline archive adapter only. No dependency in the bot.
        sys.path.insert(0, str(ROOT/"third_party/vera20k/tools"))
        from mix_reader import MixArchive, mix_id
        archive = MixArchive(path)
        try:
            matches = [e for e in archive.entries if e.id == mix_id(name)]
            if len(matches)!=1 or matches[0].size > MAX_BYTES:
                raise ValueError("missing, ambiguous or oversized map")
            return archive.read(matches[0])
        finally:
            archive.close()
    if path.stat().st_size > MAX_BYTES:
        raise ValueError("oversized map")
    return path.read_bytes()


def regions(cells, density=None):
    remaining=set(cells)
    result=[]
    for seed in sorted(cells):
        if seed not in remaining:
            continue
        remaining.remove(seed)
        group=[seed]
        for x,y in group:
            for p in ((x-1,y),(x+1,y),(x,y-1),(x,y+1)):
                if p in remaining:
                    group.append(p)
                    remaining.remove(p)
        xsum=sum(p[0] for p in group)
        ysum=sum(p[1] for p in group)
        n=len(group)
        medoid=min(group,key=lambda p:((p[0]*n-xsum)**2+(p[1]*n-ysum)**2,p))
        row=dict(cell=medoid,count=n,gems=sum(cells[p] for p in group))
        if density is not None:
            # Map-authored density. The simulation values each overlay at
            # (OverlayData + 1) * Value before growth or harvesting.
            row["bales"]=[sum(density[y*512+x]+1 for x,y in group
                              if cells[x,y]==kind) for kind in (False,True)]
        result.append(row)
    return sorted(result,key=lambda g:-g["count"])


def territory(cells, starts):
    report=Counter()
    for x,y in cells:
        distances=sorted((max(abs(x-a),abs(y-b)),k) for k,(a,b) in starts.items())
        if len(distances)>1 and distances[1][0]-distances[0][0]<=3:
            report["contested"]+=1
        else:
            report[str(distances[0][1])]+=1
    return dict(report)


def build(data, rules, seats):
    s,history,_=parse(data.decode("latin1").encode())
    r=parse(rules)[0]
    start={k:(int(s["Waypoints"][str(k)])%1000,int(s["Waypoints"][str(k)])//1000) for k in seats}
    if not 2<=len(start)==len(seats)<=8 or len(set(start.values()))!=len(start):
        raise ValueError("invalid starts")
    furniture=[]
    for packed,code in s.get("Terrain",{}).items():
        y,x=divmod(int(packed),1000)
        if not (0<=x<512 and 0<=y<512) or not code or len(code)>96:
            raise ValueError("invalid Terrain cell")
        furniture.append((code,x,y))
    if len(furniture)>32768 or len({(x,y) for _,x,y in furniture})!=len(furniture):
        raise ValueError("invalid Terrain object table")
    objects=[]
    for row in s.get("Structures",{}).values():
        f=row.split(",")
        if len(f)>=5 and f[1] in TECH:
            objects.append((f[1],int(f[3]),int(f[4])))
    if "OverlayTypes" in s:
        raise ValueError("custom overlay index unsupported")
    names=list(r["OverlayTypes"].values())
    overlay=unpack(s["OverlayPack"])
    density=unpack(s["OverlayDataPack"]) if "OverlayDataPack" in s else None
    cells={}
    for i,k in enumerate(overlay):
        if k==255 or k>=len(names):
            continue
        code=names[k]
        if code.startswith(("GEM","TIB")):
            cells[i%512,i//512]=code.startswith("GEM")
    # Preserve case in rule section and key names, including distinct [VIRUS] and [Virus].
    # Reconstruct the final writer for each case-sensitive key from the original lines.
    layer={k:{name:v for _,name,v in history[k]} for k in sorted(set(r)&set(s))}
    return dict(schema=1,source=hashlib.sha256(data).hexdigest(),rules=hashlib.sha256(rules).hexdigest(),
                size=s["Map"]["size"],local=s["Map"].get("localsize",s["Map"]["size"]),
                layer=layer,starts=start,tech=objects,regions=regions(cells,density),objects=sorted(furniture),
                ore_cells=len(cells)-sum(cells.values()),gem_cells=sum(cells.values()),
                territory=territory(cells,start),overrides=sorted(set(r)&set(s)))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("map",type=Path)
    p.add_argument("--entry")
    p.add_argument("--rules",type=Path,default=ROOT/"ini/rulesmd.ini")
    p.add_argument("--seats",type=int,nargs="+",default=[0,1])
    p.add_argument("--out",type=Path)
    a=p.parse_args()
    if a.rules.stat().st_size>MAX_BYTES:
        p.error("oversized rules")
    atlas=build(load_map(a.map,a.entry),a.rules.read_bytes(),a.seats)
    if a.out:
        with a.out.open("x",encoding="utf8") as f:
            json.dump(atlas,f)
    print(atlas["source"],atlas["starts"],atlas["ore_cells"],atlas["gem_cells"],
          atlas["territory"],len(atlas["regions"]),len(atlas["tech"]),len(atlas["overrides"]))
