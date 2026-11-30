#!/usr/bin/env python3
"""Mock-drive a Lua bot worker with crafted observations.

Speaks the Arena worker protocol directly (BOOT/PAYLOAD/observation lines),
so we can unit-test bot decision logic in seconds instead of running full
matches. Usage:

    python tools/mock-lua.py sparring/iron scenario.json [--worker-exe PATH]

scenario.json: { "steps": [ {observation fields...}, ... ] }
Each step is one decision frame; fields omitted reuse the previous step's
values (so you mutate cash/units incrementally). The harness prints the
chosen action id per step, or "wait".

Observation shape (all optional):
  tick, frame, rally:[x,y], units:[], buildings:[], enemies:[],
  economy:{credits,powerOutput,powerDrain}, terrain:[],
  production:[], neutralBuildings:[], players:[], actions:[]
Entities: {id,x,y,category,type,health,owner?}
Actions: {id,kind,unit,x,y,type,category,target}
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKER_EXE = ROOT / "target" / "release" / ("ra-arena-lua-worker.exe" if sys.platform == "win32" else "ra-arena-lua-worker")


def find_worker() -> list[str]:
    if WORKER_EXE.is_file():
        return [str(WORKER_EXE)]
    raise SystemExit("ra-arena-lua-worker not found; run: cargo build --release -p ra-arena-lua --bin ra-arena-lua-worker")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("bot", type=Path)
    ap.add_argument("scenario", type=Path)
    worker = ap.add_mutually_exclusive_group()
    worker.add_argument("--arena-dll", type=Path, help="Use a specific Arena build for the protocol fixture")
    worker.add_argument("--worker-exe", type=Path, help="Run the Native AOT LuaBotWorker directly")
    ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--stats", action="store_true", help="Report the actual Lua instruction peak and total")
    ap.add_argument("--raw", action="store_true", help="Print worker replies as JSON, including trace logs")
    args = ap.parse_args()

    if not args.bot.is_dir():
        raise SystemExit(f"Bot must be a directory: {args.bot}")
    directory = True
    sources = {p.relative_to(args.bot).as_posix(): p.read_bytes() for p in sorted(args.bot.rglob("*.lua"))}
    manifest = args.bot / "bot.json"
    meta = json.loads(manifest.read_text(encoding="utf-8-sig")) if directory and manifest.is_file() else {}
    scenario = json.loads(args.scenario.read_text(encoding="utf-8"))
    steps = scenario["steps"]

    proc = subprocess.Popen(
        ([str(args.worker_exe.resolve())] if args.worker_exe else
         ["dotnet", str(args.arena_dll.resolve()), "--worker"] if args.arena_dll else find_worker()), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, cwd=ROOT,
    )
    assert proc.stdin and proc.stdout

    def send(line: str):
        proc.stdin.write(line.encode() + b"\n")
        proc.stdin.flush()

    def recv() -> dict:
        line = proc.stdout.readline()
        if not line:
            raise SystemExit("worker closed stdout")
        return json.loads(line)

    # Encode the sources as a RALUA001 payload (mirrors
    # BotPayload.Encode in dotnet/Arena/BotPayload.cs).
    def bstr(s: str) -> bytes:
        raw = s.encode("utf-8")
        n = len(raw)
        # 7-bit encoded length prefix, like .NET BinaryWriter.Write(string)
        out = bytearray()
        while n >= 0x80:
            out.append((n & 0x7F) | 0x80)
            n >>= 7
        out.append(n)
        return bytes(out) + raw

    payload = bytearray()
    payload += b"RALUA001"
    payload.append(int(directory))
    payload += bstr(meta.get("name", "")) + bstr(meta.get("version", ""))
    payload += meta.get("sdk", 0).to_bytes(4, "little")
    payload += bstr(meta.get("entry", "main.lua"))
    payload += len(sources).to_bytes(4, "little")
    for path, data in sources.items():
        payload += bstr(path) + len(data).to_bytes(4, "little") + data

    send("BOOT")
    header = f"PAYLOAD {'lua-trace' if args.stats or args.raw else 'lua'} {len(payload)}"
    proc.stdin.write(header.encode() + b"\n" + bytes(payload))
    proc.stdin.flush()
    ready = recv()
    if ready.get("type") != "ready":
        print("startup error:", ready, file=sys.stderr)
        return 1

    base = {
        "tick": 0, "frame": 0, "rally": [95, 104],
        "units": [], "buildings": [], "enemies": [],
        "economy": {"credits": 0, "powerOutput": 200, "powerDrain": 0},
        "terrain": [], "production": [], "neutralBuildings": [], "actions": [],
    }
    state = dict(base)
    instruction_peak = instruction_total = 0
    for i, step in enumerate(steps):
        for k, v in step.items():
            if k == "expect":
                continue
            if k == "patch":  # deep merge convenience for economy etc.
                for kk, vv in v.items():
                    if isinstance(state.get(kk), dict):
                        state[kk].update(vv)
                    else:
                        state[kk] = vv
            else:
                state[k] = v
        obs = dict(state)
        obs["tick"] = i
        obs.setdefault("frame", i * 16)
        send(json.dumps(obs))
        reply = recv()
        if args.raw:
            print(json.dumps(reply))
        used = reply.get("instructions") or 0
        instruction_peak = max(instruction_peak, used)
        instruction_total += used
        if reply.get("type") == "error":
            print(f"step {i}: ERROR {reply.get('category')}: {reply.get('message')}")
            return 1
        ids = reply.get("actionIds")
        if ids is None:
            ids = [reply["actionId"]] if reply.get("actionId") else []
        def describe(aid):
            for a in obs.get("actions", []):
                if a.get("id") == aid:
                    parts = [a.get("kind", "?")]
                    if a.get("type"):
                        parts.append(a["type"])
                    if a.get("unit"):
                        parts.append(f"unit={a['unit']}")
                    if a.get("target"):
                        parts.append(f"target={a['target']}")
                    if a.get("x") is not None:
                        parts.append(f"@({a.get('x')},{a.get('y')})")
                    return " ".join(str(p) for p in parts)
            return aid
        desc = ", ".join(describe(a) for a in ids) or "wait"
        credits = obs.get("economy", {}).get("credits", "?")
        if not args.raw:
            print(f"step {i:3} frame {obs.get('frame', '?'):>6} cash {credits:>6}: {desc}")
        if 'expect' in step and sorted(ids) != sorted(step['expect']):
            print(f"expected {step['expect']}, got {ids}", file=sys.stderr)
            proc.kill()
            proc.wait()
            return 1

    try:
        proc.stdin.close()
        proc.wait(timeout=5)
    except Exception:
        proc.kill()
    if args.stats:
        print(f"instructions: peak={instruction_peak}, total={instruction_total}, steps={len(steps)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
