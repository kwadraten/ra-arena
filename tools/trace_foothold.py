"""Extract oil/neutral foothold timeline from an iron bot trace.

Tracks:
  - CAOILD/CAAIRP/CAMACH etc ownership transitions (neutral -> own -> lost)
  - enemy unit presence near each site over time
  - own combat unit positions relative to sites at capture-loss windows
  - production orders related to site defense (pillbox/cannon placements)
"""
import json, sys, math
from collections import defaultdict

path = sys.argv[1] if len(sys.argv) > 1 else "runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl"

SITE_TYPES = ("CAOILD", "CAAIRP", "CAHOSP", "CAMACH", "CAOUTP", "CATHOSP", "CATIME")

def dist(ax, ay, bx, by):
    return math.hypot(ax - bx, ay - by)

# site registry keyed by rounded position
sites = {}  # key -> {x,y,type,state,owner_history}
def site_key(x, y):
    return (round(x), round(y))

events = []
sampled = []  # per step summary lines at intervals

out = open(path, "rb")
step_no = 0
own_types_total = {}
last_summary_frame = -1
summaries = []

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

    # register sites from any observation of site-type buildings
    present_own = set()
    present_neutral = set()
    present_enemy = set()
    for b in buildings:
        if b.get("type") in SITE_TYPES:
            k = site_key(b["x"], b["y"])
            present_own.add(k)
            if k not in sites:
                sites[k] = {"x": b["x"], "y": b["y"], "type": b["type"], "state": "?", "first": frame}
    for n in neutrals:
        if n.get("type") in SITE_TYPES:
            k = site_key(n["x"], n["y"])
            present_neutral.add(k)
            if k not in sites:
                sites[k] = {"x": n["x"], "y": n["y"], "type": n["type"], "state": "?", "first": frame}
    for e in enemies:
        if e.get("type") in SITE_TYPES:
            k = site_key(e["x"], e["y"])
            present_enemy.add(k)
            if k not in sites:
                sites[k] = {"x": e["x"], "y": e["y"], "type": e["type"], "state": "?", "first": frame}

    # track transitions
    for k, srec in sites.items():
        new = None
        if k in present_own:
            new = "own"
        elif k in present_enemy:
            new = "enemy"
        elif k in present_neutral:
            new = "neutral"
        if new and new != srec["state"]:
            # ignore initial discovery flapping: only record if state was set before OR is first observation
            events.append((frame, k, srec["state"], new))
            srec["state"] = new

    step_no += 1

# print transitions
print("=== SITE OWNERSHIP TRANSITIONS ===")
for frame, k, old, new in events:
    srec = sites[k]
    print(f"f{frame:6d}  {srec['type']:8s} @({k[0]},{k[1]})  {old} -> {new}")

print()
print("=== SITES REGISTRY ===")
for k, srec in sorted(sites.items()):
    print(f"({k[0]},{k[1]})  {srec['type']:8s} final={srec['state']} first_seen=f{srec['first']}")
