"""Windowed deep-dive: what was near a point in a frame range; plus final outcome."""
import json, sys, math

path = sys.argv[1] if len(sys.argv) > 1 else "runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl"
fx, fy = int(sys.argv[2]), int(sys.argv[3])
f0, f1 = int(sys.argv[4]), int(sys.argv[5])
rad = float(sys.argv[6]) if len(sys.argv) > 6 else 20

def dist(ax, ay, bx, by):
    return math.hypot(ax - bx, ay - by)

last = None
for raw in open(path, encoding="utf-8"):
    if '"type":"step"' not in raw[:40]:
        continue
    step = json.loads(raw)
    obs = step["observation"]
    frame = obs["frame"]
    last = step
    if frame < f0 or frame > f1:
        continue
    enemies = obs.get("enemies") or []
    units = obs.get("units") or []
    near = []
    for e in enemies:
        d = dist(e["x"], e["y"], fx, fy)
        if d <= rad:
            near.append(f"{e.get('type')}({round(d)}){'B' if e.get('category')=='building' else ''}")
    own = []
    for u in units:
        d = dist(u["x"], u["y"], fx, fy)
        if d <= rad:
            own.append(f"{u.get('type')}({round(d)})")
    if near:
        print(f"f{frame}: ENEMY {' '.join(sorted(near))}")
        print(f"        OWN   {' '.join(sorted(own))}")

# final frame summary
if last:
    obs = last["observation"]
    print()
    print(f"=== FINAL step f{obs['frame']} credits={obs['economy']['credits']} own_units={len(obs.get('units') or [])} own_bldgs={len(obs.get('buildings') or [])} enemies_visible={len(obs.get('enemies') or [])}")
    types = {}
    for u in obs.get("units") or []:
        types[u["type"]] = types.get(u["type"], 0) + 1
    print("own unit types:", types)
    btypes = {}
    for b in obs.get("buildings") or []:
        btypes[b["type"]] = btypes.get(b["type"], 0) + 1
    print("own bldg types:", btypes)
    etypes = {}
    for e in obs.get("enemies") or []:
        etypes[e["type"]] = etypes.get(e["type"], 0) + 1
    print("enemy contacts:", etypes)
