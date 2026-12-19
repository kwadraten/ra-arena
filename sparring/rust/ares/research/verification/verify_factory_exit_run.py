#!/usr/bin/env python3
"""Regression check for the Ares factory-exit fix on real match artifacts.

Two independent views:

* ``diag``  -- parse the bot diagnostics JSONL (``--diagnostics``).  Shows how
  often a vehicle inside the own NAWEAP footprint was selected for a move
  (``ledger.travel``), whether ``factory_unloading`` fired, and how often the
  fronts stalled.
* ``trace`` -- parse ``ra-arena-vera verify --trace-views 0`` output (VR1 text
  frames) and measure how long vehicles stay inside the own NAWEAP footprint
  (78..82, 112..114 on Hail Mary; 5x3 foundation at 78,112).  Before the fix
  vehicles were pinned on the foundation centre (80,113) for the whole match.
* ``compare`` -- print old/new diag deltas.
* ``fuse``  -- combine the trace views with the replay's Move/AttackMove
  commands to check the consecutive-unchanged-position breaker
  (3 static orders then a 192-frame suppression window).

Usage (from the repository root):
  python -B sparring/rust/ares/research/verification/verify_factory_exit_run.py diag <diag.jsonl>
  python -B sparring/rust/ares/research/verification/verify_factory_exit_run.py trace <views.txt>
  python -B sparring/rust/ares/research/verification/verify_factory_exit_run.py compare <old.jsonl> <new.jsonl>
  python -B sparring/rust/ares/research/verification/verify_factory_exit_run.py fuse <views.txt> <replay.json>
"""

from __future__ import annotations

import json
import sys
from collections import Counter, defaultdict

FOOT = (78, 112, 83, 115)  # x0, y0, x1(exclusive), y1(exclusive)
CENTER = (80, 113)
# A healthy unload leaves the 5x3 foundation in well under a second of sim
# time.  Anything spending > STUCK_FRAMES decision frames inside is pinned.
STUCK_FRAMES = 1200


def in_foot(x: int, y: int) -> bool:
    return FOOT[0] <= x < FOOT[2] and FOOT[1] <= y < FOOT[3]


def read_diag(path: str) -> dict:
    rows = 0
    frames = []
    events = Counter()
    travel_total = 0
    travel_from_foot = Counter()
    travel_to_foot = Counter()
    travel_kind = Counter()
    stalls = 0
    repeated = Counter()
    last_cmd = {}
    max_repeat = 0
    factory_rows = 0
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError:
            continue
        rows += 1
        frame = row.get("frame")
        if isinstance(frame, int):
            frames.append(frame)
        skills = row.get("skills") or []
        for ev in skills:
            name = ev.split(":", 1)[0] if isinstance(ev, str) else str(ev)
            events[name] += 1
        if any(isinstance(e, str) and e.split(":", 1)[0] == "factory_unloading" for e in skills):
            factory_rows += 1
        if any(isinstance(e, str) and e.split(":", 1)[0] == "front_stalled" for e in skills):
            stalls += 1
        ledger = row.get("ledger") or {}
        for tr in ledger.get("travel") or []:
            if len(tr) < 7:
                continue
            uid, code, x, y, kind, tx, ty = tr[:7]
            travel_total += 1
            travel_kind[kind] += 1
            if in_foot(x, y):
                travel_from_foot[kind] += 1
            if in_foot(tx, ty):
                travel_to_foot[kind] += 1
            if kind in ("march", "attack_march", "march_path", "attack_march_path"):
                key = (uid, x, y)
                if last_cmd.get(uid) == (x, y):
                    repeated[uid] += 1
                    max_repeat = max(max_repeat, repeated[uid])
                else:
                    repeated[uid] = 1
                last_cmd[uid] = (x, y)
    return {
        "rows": rows,
        "frame_range": [min(frames), max(frames)] if frames else None,
        "event_factory_unloading": events.get("factory_unloading", 0),
        "factory_unloading_rows": factory_rows,
        "event_front_stalled": events.get("front_stalled", 0),
        "travel_total": travel_total,
        "travel_kind": dict(travel_kind),
        "travel_from_foot": dict(travel_from_foot),
        "travel_from_foot_total": sum(travel_from_foot.values()),
        "travel_to_foot": dict(travel_to_foot),
        "travel_to_foot_total": sum(travel_to_foot.values()),
        "max_consecutive_same_pos_march": max_repeat,
    }


def read_trace(path: str) -> dict:
    frames = 0
    first_frame = None
    last_frame = None
    cur_frame = None
    seen = {}  # id -> (type, last_x, last_y, last_frame)
    inside_frames = defaultdict(list)  # id -> [frame, ...]
    center_frames = defaultdict(list)
    vehicles = {}
    cur_inside = {}
    for line in open(path, encoding="utf-8", errors="replace"):
        if line.startswith("VR "):
            parts = line.split()
            cur_frame = int(parts[1])
            frames += 1
            if first_frame is None:
                first_frame = cur_frame
            last_frame = cur_frame
            cur_inside = {}
            continue
        if cur_frame is None:
            continue
        if line.startswith("o\t"):
            q = line.rstrip("\n").split("\t")
            if len(q) < 6:
                continue
            try:
                eid = q[1]
                x = int(q[2])
                y = int(q[3])
            except ValueError:
                continue
            category = q[4]
            code = q[5]
            if category == "vehicle":
                vehicles[eid] = code
                seen[eid] = (code, x, y, cur_frame)
                if in_foot(x, y):
                    inside_frames[eid].append(cur_frame)
                    cur_inside[eid] = (x, y)
                    if (x, y) == CENTER:
                        center_frames[eid].append(cur_frame)
    # Summaries.  frames are decision frames spaced by intervalFrames (16).
    per_unit = []
    stuck = []
    left = 0
    for eid, f in inside_frames.items():
        code, lx, ly, lf = seen[eid]
        span = f[-1] - f[0]
        # continuous longest run: max gap between consecutive inside samples
        max_run = 0
        run_start = f[0]
        prev = f[0]
        for fr in f[1:]:
            if fr - prev > 64:
                max_run = max(max_run, prev - run_start)
                run_start = fr
            prev = fr
        max_run = max(max_run, prev - run_start)
        left_after = lf > f[-1] and not in_foot(lx, ly)
        still_inside_at_end = lf == f[-1] and in_foot(lx, ly)
        if left_after:
            left += 1
        if still_inside_at_end or max_run >= STUCK_FRAMES:
            stuck.append(eid)
        per_unit.append(
            {
                "id": eid,
                "code": code,
                "samples": len(f),
                "first": f[0],
                "last": f[-1],
                "max_run_frames": max_run,
                "last_seen": [lx, ly, lf],
                "left_after": left_after,
                "still_inside_at_end": still_inside_at_end,
            }
        )
    per_unit.sort(key=lambda u: (-u["max_run_frames"], u["id"]))
    center_stats = {
        "units": len(center_frames),
        "samples": sum(len(v) for v in center_frames.values()),
        "max_run_frames": 0,
    }
    for f in center_frames.values():
        if not f:
            continue
        run = 0
        prev = None
        for fr in f:
            run = run + (fr - prev) if prev is not None and fr - prev <= 64 else 0
            center_stats["max_run_frames"] = max(center_stats["max_run_frames"], run)
            prev = fr
    return {
        "trace_frames": frames,
        "frame_range": [first_frame, last_frame] if first_frame is not None else None,
        "vehicles_seen": len(seen),
        "vehicles_inside_foot": len(inside_frames),
        "vehicles_left_foot": left,
        "stuck_units": len(stuck),
        "stuck_ids": stuck,
        "center": center_stats,
        "worst": per_unit[:12],
    }


def load_trace_positions(path: str) -> tuple[list[int], dict[str, dict[int, tuple[int, int]]]]:
    """Own mobile objects (``o`` rows) -> ``{eid: {frame: (x, y)}}``."""
    frames: list[int] = []
    pos: dict[str, dict[int, tuple[int, int]]] = defaultdict(dict)
    cur_frame = None
    for line in open(path, encoding="utf-8", errors="replace"):
        if line.startswith("VR "):
            cur_frame = int(line.split()[1])
            frames.append(cur_frame)
            continue
        if cur_frame is None or not line.startswith("o\t"):
            continue
        q = line.rstrip("\n").split("\t")
        if len(q) < 6 or q[4] not in ("vehicle", "infantry"):
            continue
        try:
            pos[q[1]][cur_frame] = (int(q[2]), int(q[3]))
        except ValueError:
            continue
    return frames, pos


def fuse_check(trace_path: str, replay_path: str, top: int = 10) -> dict:
    """Check the 'consecutive orders without movement' breaker on a real run.

    Orders are Move/AttackMove commands recorded in the replay (engine entity
    ids).  A command counts as static when the unit's own-view position on the
    decision frame and the next decision frame is the same cell.  A breaker
    violation is any 4 consecutive static Move/AttackMove orders to the same
    cell issued within 192 frames (STALL_ORDERS=3, STALL_RELEASE=192).
    """
    from bisect import bisect_right

    frames, pos = load_trace_positions(trace_path)
    data = json.load(open(replay_path, encoding="utf-8"))
    cmds = defaultdict(list)  # eid -> [(tick, kind, dst)]
    for tk in data.get("ticks", []):
        for c in tk.get("commands") or []:
            payload = c.get("payload") or {}
            for kind in ("Move", "AttackMove"):
                if kind not in payload:
                    continue
                v = payload[kind]
                eid = str(v.get("entity_id"))
                dst = None
                if kind == "AttackMove":
                    cell = (v.get("destination") or {}).get("Cell")
                    dst = tuple(cell) if cell else None
                elif "target_rx" in v:
                    dst = (v.get("target_rx"), v.get("target_ry"))
                cmds[eid].append((int(c.get("execute_tick") or tk.get("tick") or 0), kind, dst))
    total_orders = 0
    static_orders = 0
    runs = []
    for eid, items in cmds.items():
        items.sort()
        total_orders += len(items)
        hist = pos.get(eid, {})
        if not hist:
            continue
        run = []
        prev_pos = None
        for tick, kind, dst in items:
            i = bisect_right(frames, tick - 1) - 1
            if i < 0 or i + 1 >= len(frames):
                continue
            f0, f1 = frames[i], frames[i + 1]
            p0, p1 = hist.get(f0), hist.get(f1)
            if p0 is None or p1 is None:
                continue
            if p0 != p1:
                if len(run) >= 2:
                    runs.append(run)
                run = []
                prev_pos = p0
                continue
            static_orders += 1
            if run and p0 != prev_pos:
                if len(run) >= 2:
                    runs.append(run)
                run = []
            run.append((tick, kind, p0, dst, eid))
            prev_pos = p0
        if len(run) >= 2:
            runs.append(run)
    long_runs = []
    violations = 0
    for run in runs:
        if len(run) < 4:
            continue
        ticks = [r[0] for r in run]
        bad = 0
        for j in range(3, len(ticks)):
            if ticks[j] - ticks[j - 3] < 192:
                bad += 1
        violations += bad
        gaps = [ticks[j + 1] - ticks[j] for j in range(len(ticks) - 1)]
        long_runs.append(
            {
                "eid": run[0][4],
                "pos": run[0][2],
                "orders": len(run),
                "first": ticks[0],
                "last": ticks[-1],
                "span": ticks[-1] - ticks[0],
                "gaps_min": min(gaps),
                "gaps_max": max(gaps),
                "gaps": gaps[:12],
                "kinds": sorted({r[1] for r in run}),
                "fuse_violations": bad,
            }
        )
    long_runs.sort(key=lambda r: (-r["orders"], -r["span"]))
    return {
        "move_orders": total_orders,
        "static_orders": static_orders,
        "runs_ge4": len(long_runs),
        "fuse_violations": violations,
        "worst": long_runs[:top],
    }


def print_section(name: str, data: dict) -> None:
    print(f"== {name} ==")
    print(json.dumps(data, ensure_ascii=False, indent=1, sort_keys=True))


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(__doc__)
        return 2
    cmd = argv[1]
    if cmd == "diag":
        print_section("diag", read_diag(argv[2]))
        return 0
    if cmd == "trace":
        print_section("trace", read_trace(argv[2]))
        return 0
    if cmd == "fuse" and len(argv) >= 4:
        print_section("fuse", fuse_check(argv[2], argv[3]))
        return 0
    if cmd == "compare" and len(argv) >= 4:
        old = read_diag(argv[2])
        new = read_diag(argv[3])
        print_section("old", old)
        print_section("new", new)
        print("== delta ==")
        print("travel_from_foot_total", old["travel_from_foot_total"], "->", new["travel_from_foot_total"])
        print("event_factory_unloading", old["event_factory_unloading"], "->", new["event_factory_unloading"])
        print("event_front_stalled", old["event_front_stalled"], "->", new["event_front_stalled"])
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
