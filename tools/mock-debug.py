"""Like mock-lua but prints full reply JSON (including any log channel)."""
import json, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ARENA_DLL = ROOT / "dotnet" / "Arena" / "bin" / "Release" / "net8.0" / "RaArena.dll"

def bstr(s: str) -> bytes:
    raw = s.encode("utf-8")
    n = len(raw)
    out = bytearray()
    while n >= 0x80:
        out.append((n & 0x7F) | 0x80)
        n >>= 7
    out.append(n)
    return bytes(out) + raw

bot = Path(sys.argv[1])
scenario = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8"))
directory = bot.is_dir()
sources = ({p.relative_to(bot).as_posix(): p.read_bytes() for p in sorted(bot.rglob("*.lua"))}
           if directory else {"main.lua": bot.read_bytes()})
meta = json.loads((bot / "bot.json").read_text(encoding="utf-8-sig")) if directory and (bot / "bot.json").is_file() else {}

payload = bytearray()
payload += b"RALUA001"
payload.append(int(directory))
payload += bstr(meta.get("name", "")) + bstr(meta.get("version", ""))
payload += meta.get("sdk", 0).to_bytes(4, "little")
payload += bstr(meta.get("entry", "main.lua"))
payload += len(sources).to_bytes(4, "little")
for path, data in sources.items():
    payload += bstr(path) + len(data).to_bytes(4, "little") + data

proc = subprocess.Popen(["dotnet", str(ARENA_DLL), "--worker"], stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=ROOT)

def send(line):
    proc.stdin.write(line.encode() + b"\n")
    proc.stdin.flush()

def recv():
    return json.loads(proc.stdout.readline())

send("BOOT")
header = f"PAYLOAD lua-trace {len(payload)}"
proc.stdin.write(header.encode() + b"\n" + bytes(payload))
proc.stdin.flush()
ready = recv()
assert ready.get("type") == "ready", ready

base = {
    "tick": 0, "frame": 0, "rally": [95, 104],
    "units": [], "buildings": [], "enemies": [],
    "economy": {"credits": 0, "powerOutput": 200, "powerDrain": 0},
    "terrain": [], "production": [], "neutralBuildings": [], "actions": [],
}
state = dict(base)
for i, step in enumerate(scenario["steps"]):
    for k, v in step.items():
        if k in ("expect", "comment"):
            continue
        if k == "patch":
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
    print(f"--- step {i} frame {obs.get('frame')} ---")
    if reply.get("log"):
        print("LOG:")
        for line in reply["log"]:
            print("  ", line)
    print(json.dumps({k: v for k, v in reply.items() if k != "log"}, indent=1)[:1500])
