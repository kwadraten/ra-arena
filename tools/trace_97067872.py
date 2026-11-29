"""Autopsy for seed-97067872: engineer lift / barracks picket behavior.

Streaming pass over the 390MB trace; prints only sparse evidence lines.
Sections:
  1. Where/what is the enemy production + barracks (first sighting).
  2. ADOG positions vs the barracks exit over time (picket evidence).
  3. ENGINEER capture/board/unload/move orders (lift streaming evidence).
  4. Bot decision-log lines (log channel) mentioning obj abort / siteguard.
"""
import json, math, sys

path = sys.argv[1] if len(sys.argv) > 1 else "runs/yr-dune-spectate-97067872/match/trace/round-1/p1-iron.jsonl"
out = open(sys.argv[2], "w", encoding="utf-8") if len(sys.argv) > 2 else sys.stdout

def dist(a, b):
    return math.hypot(a["x"] - b["x"], a["y"] - b["y"])

rax = None  # enemy barracks anchor (position, frame first seen)
prod = {}   # enemy production buildings seen
events = []
last_frame = 0
with open(path, encoding="utf-8") as f:
    for line in f:
        if '"type":"step"' not in line[:40]:
            continue
        step = json.loads(line)
        obs = step.get("observation") or {}
        frame = obs.get("frame", 0)
        last_frame = max(last_frame, frame)
        enemies = obs.get("enemies") or []
        units = obs.get("units") or []
        # enemy production sightings
        for e in enemies:
            if e.get("category") == "building" and e.get("type") in ("NAWEAP","GAWEAP","NAHAND","GAPILE","NACNST","GACNST","NABRCK"):
                if e["type"] not in prod:
                    prod[e["type"]] = (e["x"], e["y"], frame)
                if e["type"] in ("NAHAND","GAPILE","NABRCK") and rax is None:
                    rax = (e["x"], e["y"])
                    print(f"[first-barracks] f{frame} {e['type']} at ({e['x']},{e['y']})", file=out)
        # decisions: capture/board/unload/move for engineers, attacks by dogs near rax
        for a in obs.get("actions") or []:
            pass
        sel = step.get("reply")
        ids = sel if isinstance(sel, list) else [sel] if sel else []
        byid = {a.get("id"): a for a in (obs.get("actions") or [])}
        for aid in ids:
            a = byid.get(aid)
            if not a: continue
            if a.get("kind") in ("capture","board","unload") or (a.get("kind")=="move" and a.get("unit") and "eng" in str(a.get("unit"))):
                print(f"[order] f{frame} {a.get('kind')} unit={a.get('unit')} target={a.get('target','')} at=({a.get('x')},{a.get('y')})", file=out)
        # dogs
        if rax and frame % 960 == 0:
            dogs = [u for u in units if u.get("type") in ("ADOG","DOG")]
            rx, ry = rax
            report = []
            for u in dogs:
                d = math.hypot(u["x"] - rx, u["y"] - ry)
                report.append(f"{u['id']}@{round(d)}")
            print(f"[dogs] f{frame} vs barracks: {' '.join(report)}", file=out)
        # bot log lines
        for lg in step.get("log") or obs.get("log") or []:
            if isinstance(lg, str) and ("obj" in lg or "siteguard" in lg or "lift" in lg):
                print(f"[log] f{frame} {lg}", file=out)

print(f"[production-seen] {prod}", file=out)
print(f"[last-frame] {last_frame}", file=out)
