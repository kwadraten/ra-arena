"""Deeper foothold analysis: site lifecycle, threats near sites, own-force distances, building losses."""
import json, sys, math
from collections import defaultdict

path = sys.argv[1] if len(sys.argv) > 1 else "runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl"
SITE_TYPES = ("CAOILD", "CAAIRP", "CAHOSP", "CAMACH", "CAOUTP", "CATHOSP", "CATIME")
ARMY_TYPES = ("MTNK","HTNK","TNKD","TTNK","LTNK","GTNK","FV","MTNK","AMCV","HARV","CMIN","DRON","V3","SREF","MINK","SMIN","BFRT","MGTK","UTNK","DTRUCK")
INF_TYPES = ("E1","GGI","SHK","ENGINEER","E2","ADOG","DOG","HTK","FLAKT","TANY","BORIS","YURI","YURIPR","IVAN","CLEG","JUMPJET","COSMO","DESO","SPY","GHOST","INIT","BRUTE","VIRUS","SNIPER")

def dist(ax, ay, bx, by):
    return math.hypot(ax - bx, ay - by)

def sk(x, y):
    return (round(x), round(y))

sites = {}
own_buildings = {}  # id -> {type,x,y,first,last}
events = []
building_losses = []
threat_windows = defaultdict(list)  # site key -> list of (frame, n_enemies, nearest_own_army_d)

combat_power = {"MTNK":1.27,"TNKD":1.64,"HTNK":1.45,"TTNK":1.8,"GTNK":1.0,"DRON":0.4,"FV":0.7,"V3":0.9,"SREF":0.9}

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

    present_own = {}
    for b in buildings:
        k = sk(b["x"], b["y"])
        present_own[k] = b
        if b.get("type") in SITE_TYPES and k not in sites:
            sites[k] = {"x": b["x"], "y": b["y"], "type": b["type"], "state": "?", "first": frame, "stateframe": frame}
    for n in neutrals:
        if n.get("type") in SITE_TYPES:
            k = sk(n["x"], n["y"])
            if k not in sites:
                sites[k] = {"x": n["x"], "y": n["y"], "type": n["type"], "state": "?", "first": frame, "stateframe": frame}
    present_enemy = {}
    for e in enemies:
        if e.get("type") in SITE_TYPES:
            k = sk(e["x"], e["y"])
            present_enemy[k] = e
            if k not in sites:
                sites[k] = {"x": e["x"], "y": e["y"], "type": e["type"], "state": "?", "first": frame, "stateframe": frame}

    # site state transitions incl. disappearance while owned
    for k, srec in sites.items():
        if k in present_own:
            new = "own"
        elif k in present_enemy:
            new = "enemy"
        else:
            neut = any(sk(n["x"], n["y"]) == k for n in neutrals)
            new = "neutral" if neut else None
        if new == "own" and srec["state"] != "own":
            events.append((frame, k, srec["state"], "own"))
            srec["state"], srec["stateframe"] = "own", frame
        elif new == "enemy" and srec["state"] != "enemy":
            events.append((frame, k, srec["state"], "enemy"))
            srec["state"], srec["stateframe"] = "enemy", frame
        elif new is None and srec["state"] == "own":
            # owned site not visible: destroyed or fogged. Check whether the
            # area is visible at all (terrain near it).
            events.append((frame, k, "own", "gone-or-fog"))
            srec["state"], srec["stateframe"] = "gone", frame

    # own building lifecycle
    cur = {}
    for b in buildings:
        cur[b["id"]] = b
    for bid, b in own_buildings.items():
        if bid not in cur:
            building_losses.append((frame, bid, b["type"], b["x"], b["y"]))
    for bid in cur:
        own_buildings.pop(bid, None)
    for bid, b in cur.items():
        own_buildings[bid] = {"type": b.get("type"), "x": b["x"], "y": b["y"]}

    # for owned sites: enemy proximity and own army proximity
    own_combat = []
    for u in units:
        t = u.get("type", "")
        if t in ARMY_TYPES or t in INF_TYPES:
            if t in ("CMIN","HARV","MINK","SMIN","AMCV"):
                continue
            own_combat.append((u["x"], u["y"], t))
    for k, srec in sites.items():
        if srec["state"] == "own":
            near_enemies = []
            for e in enemies:
                if e.get("category") != "building" or True:
                    d = dist(e["x"], e["y"], srec["x"], srec["y"])
                    if d <= 12:
                        near_enemies.append((e.get("type"), round(d, 1)))
            if near_enemies:
                nearest_own = min((dist(ox, oy, srec["x"], srec["y"]) for ox, oy, t in own_combat), default=999)
                threat_windows[k].append((frame, len(near_enemies), round(nearest_own, 1), near_enemies[:5]))

print("=== SITE TRANSITIONS ===")
for frame, k, old, new in events:
    srec = sites[k]
    print(f"f{frame:6d}  {srec['type']:8s} @({k[0]},{k[1]})  {old} -> {new}")

print()
print("=== ENEMY NEAR OWNED SITES (frame, n_enemies, nearest_own_combat_d, sample) ===")
for k in sorted(threat_windows):
    srec = sites[k]
    print(f"--- {srec['type']} @({k[0]},{k[1]}) ---")
    rows = threat_windows[k]
    # collapse to contiguous windows
    if not rows:
        print("  (never threatened)")
        continue
    start, prev = rows[0][0], rows[0][0]
    grp = [rows[0]]
    def flush(start, prev, grp):
        mx = max(g[1] for g in grp)
        mind = min(g[2] for g in grp)
        mxtype = []
        for g in grp:
            if g[1] == mx:
                mxtype = g[3]; break
        print(f"  f{start}-f{prev}: peak_enemies={mx} nearest_own_combat_min={mind} sample={mxtype}")
    for r in rows[1:]:
        if r[0] - prev <= 100:
            grp.append(r); prev = r[0]
        else:
            flush(start, prev, grp)
            start, prev = r[0], r[0]
            grp = [r]
    flush(start, prev, grp)

print()
print("=== OWN BUILDING LOSSES (non-site) ===")
for frame, bid, t, x, y in building_losses:
    print(f"f{frame:6d}  lost {t:10s} @({x},{y}) id={bid}")
