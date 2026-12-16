"""Static scenario estimates in RA Arena map cells and simulation frames."""
from collections import Counter
from heapq import heappush, heappop
import json
from math import ceil, dist, hypot, sqrt
from atlas import ROOT
from check_economy import load
from mobility import speed
from rules_model import parse

PAIRS = {
    "PCOFDUNE": ((56,81),(82,54)),
    "XHAILMARY": ((79,109),(89,61)),
    "TOUROFEGYPT": ((41,91),(91,41)),
    "XMP32S8": ((39,82),(146,76)),
}


def path(z, src, dst):
    if src not in z or dst not in z:
        return None
    queue = [(0,src)]
    best = {src:0}
    while queue:
        d, p = heappop(queue)
        if best[p] != d:
            continue
        if p == dst:
            return d
        x,y = p
        for dx,dy in ((-1,0),(0,-1),(1,0),(0,1),(-1,-1),(1,-1),(1,1),(-1,1)):
            q = (x+dx,y+dy)
            if q not in z or abs(z[p]-z[q])>1:
                continue
            if dx and dy and ((x+dx,y) not in z or (x,y+dy) not in z):
                continue
            cost = d + (sqrt(2) if dx and dy else 1)
            if cost < best.get(q,float("inf")):
                best[q] = cost
                heappush(queue,(cost,q))
    return None


def center(cell, size):
    return tuple(256*x+128*w for x,w in zip(cell,size,strict=True))


def margin(source, target, size, reach, arcing, levels=0, elevation=False):
    """Approximate outer range only. Cells use original northwest anchors."""
    d = dist(center(source,(1,1)),center(target,size))
    drop = max(0,levels) if elevation else 0
    bonus = 512 if drop>=4 else 0
    if arcing:
        return reach+bonus-int(d)
    return reach+64*sum(size)+int(hypot(bonus,104*drop))-int(hypot(d,104*levels))


def scenario_share(samples,radius):
    """Weighted overlap of hypothesized target positions and game effect area."""
    if not samples or radius<0 or min(w for w,_ in samples)<=0:
        raise ValueError("need positive scenario weights and valid radius")
    return sum(w for w,offset in samples if hypot(*offset)<=radius)/sum(w for w,_ in samples)


def oracle():
    data=json.loads(load(ROOT/"third_party/vera20k/tools/projectile_oracle/fireat_speed.json"))
    for row in data["speed"]:
        v=row["input"]
        g,d=v["gravity"],v["distance"]
        if not v["projectile"] or v["rot"]:
            estimate=v["speed"]
        elif g<0 or d<0:
            yield "excluded"
            continue
        else:
            estimate=int(sqrt(1.2*g*d*(.5 if v["floater"] else 1)))
        yield estimate-row["speed"]


def compare():
    rules=parse(load(ROOT/"ini/rulesmd.ini"))[0]
    for name,(src,dst) in PAIRS.items():
        data=json.loads(load(ROOT/f"runtime/ares/terrain/{name}.MAP.json"))
        if data["schema"]!=1:
            raise ValueError("expected terrain schema 1")
        for bit,codes in [(1,("MTNK","HTNK")),(64,("E1",))]:
            z={(i,y):level for y,x,n,flags,level in data["rows"] if flags&bit and not flags&(8|16|32)
               for i in range(x,x+n)}
            d=path(z,src,dst)
            print(name,round(dist(src,dst),2),None if d is None else round(d,2),
                  {c:ceil(256*d/speed(rules[c]["speed"])) if d else None for c in codes})


if __name__=="__main__":
    print("Game speed delta",Counter(oracle()))
    compare()
