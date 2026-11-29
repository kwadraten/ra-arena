"""Foothold analysis v3 — correct enemy/own attribution, mobile-threat focus,
building-by-cell lifecycle, and own-army positioning around site threat windows."""
import json, sys, math
from collections import defaultdict

path = sys.argv[1] if len(sys.argv) > 1 else "runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl"
SITE_TYPES = ("CAOILD", "CAAIRP", "CAHOSP", "CAMACH", "CAOUTP", "CATHOSP", "CATIME")
MINERS = ("CMIN", "HARV", "MINK", "SMIN", "CHMIN", "WMIN")

def dist(ax, ay, bx, by):
    return math.hypot(ax - bx, ay - by)

def sk(x, y):
    return (round(x), round(y))

sites = {}
state_by_cell = {}   # cellkey of own buildings -> type, for loss detection
own_bldg_cells = {}
bldg_losses = []
bldg_gains = []

# threat windows near sites: only mobile enemy units count
frames_data = []  # sparse samples for context

last = None
results = []
match_end = None

for raw in open(path, encoding="utf-8"):
    if '"type":"step"' not in raw[:40]:
        continue
    step = json.loads(raw)
    obs = step["observation"]
    frame = obs["frame"]
    units = obs.get("units") or []
    buildings = obs.get("buildings") or []
    enemies = obs.get("enemies") or []
    neutrals = obs.get("neutralBuildings") or []

    # -- sites registry
    present = {}
    for b in buildings:
        if b.get("type") in SITE_TYPES:
            k = sk(b["x"], b["y"])
            present[k] = "own"
            sites.setdefault(k, {"x": b["x"], "y": b["y"], "type": b["type"], "state": "?", "first": frame})
    for n in neutrals:
        if n.get("type") in SITE_TYPES:
            k = sk(n["x"], n["y"])
            present.setdefault(k, "neutral")
            sites.setdefault(k, {"x": n["x"], "y": n["y"], "type": n["type"], "state": "?", "first": frame})
    for e in enemies:
        if e.get("type") in SITE_TYPES:
            k = sk(e["x"], e["y"])
            present.setdefault(k, "enemy")
            sites.setdefault(k, {"x": e["x"], "y": e["y"], "type": e["type"], "state": "?", "first": frame})
    for k, srec in sites.items():
        st = present.get(k)
        if st and st != srec["state"]:
            results.append(f"f{frame:6d} SITE {srec['type']} @({k[0]},{k[1]}) {srec['state']} -> {st}")
            srec["state"] = st
        elif st is None and srec["state"] == "own":
            # owned building no longer observed: destroyed (a building can't un-own)
            results.append(f"f{frame:6d} SITE {srec['type']} @({k[0]},{k[1]}) own -> GONE (destroyed)")
            srec["state"] = "gone"

    # -- own building gains/losses by cell
    cur = {}
    for b in buildings:
        cur[sk(b["x"], b["y"])] = b.get("type")
    for cell, t in cur.items():
        if cell not in own_bldg_cells:
            bldg_gains.append((frame, t, cell))
        elif own_bldg_cells[cell] != t:
            bldg_losses.append((frame, own_bldg_cells[cell], cell))
            bldg_gains.append((frame, t, cell))
    for cell, t in own_bldg_cells.items():
        if cell not in cur:
            bldg_losses.append((frame, t, cell))
    own_bldg_cells = cur

    # -- per-site threat + own force sample every ~240 frames OR when mobile enemy within 10
    sample = []
    for k, srec in sorted(sites.items()):
        if srec["state"] not in ("own",):
            continue
        mobile = []
        for e in enemies:
            if e.get("category") != "building" and e.get("type") not in MINERS:
                d = dist(e["x"], e["y"], srec["x"], srec["y"])
                if d <= 14:
                    mobile.append((e.get("type"), round(d)))
        miners = [e for e in enemies if e.get("type") in MINERS and dist(e["x"], e["y"], srec["x"], srec["y"]) <= 14]
        own_near = []
        for u in units:
            if u.get("type") in MINERS or u.get("type") in ("AMCV","MCV"):
                continue
            d = dist(u["x"], u["y"], srec["x"], srec["y"])
            if d <= 16:
                own_near.append((u.get("type"), round(d)))
        if mobile or miners or frame % 480 < 20:
            sample.append((k, srec["type"], len(mobile), mobile[:4], len(miners), len(own_near), own_near[:4]))
    if sample and (frame % 480 < 20 or any(s[2] > 0 or s[4] > 0 for s in sample)):
        frames_data.append((frame, sample))

print("=== SITE STATE TRANSITIONS ===")
for r in results:
    print(r)

print()
print("=== OWN BUILDING GAINS (defenses/tech only) ===")
for frame, t, cell in bldg_gains:
    if t in ("GAPILL","ATESLA","NASAM","GACNST","GAAIRC","GAPRIS","GTGCAN","GATECH","GADEPT","GAPOWR","GAREFN","GAWEAP","GAPILE","NAHAND","NAWEAP","NAREFN","TESLA","NALASR"):
        print(f"f{frame:6d}  +{t:8s} @({cell[0]},{cell[1]})")
print()
print("=== OWN BUILDING LOSSES ===")
seen = set()
for frame, t, cell in bldg_losses:
    kk = (frame // 100, t, cell)
    if kk in seen:
        continue
    seen.add(kk)
    print(f"f{frame:6d}  -{t:8s} @({cell[0]},{cell[1]})")

print()
print("=== SITE VICINITY SAMPLES (mobile threats & own presence) ===")
for frame, sample in frames_data:
    line = f"f{frame:6d}: "
    parts = []
    for k, t, nmob, mob, nmin, nown, ownl in sample:
        p = f"{t}@({k[0]},{k[1]})"
        if nmob:
            p += f" THREAT x{nmob} {mob}"
        if nmin:
            p += f" enemyMiners x{nmin}"
        if nown:
            p += f" own x{nown} {ownl}"
        parts.append(p)
    print(line + " | ".join(parts))
