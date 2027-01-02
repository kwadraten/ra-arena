#!/usr/bin/env python3
"""Practice by Season 2 mode or public ladder map. Example: python tools/scrimmage.py egypt native-brutal --swap"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


# Map name and a representative diagonal for each mode. Explicit picks can be any map starts.
MAPS = {
    "battle": ("XMP32S8.MAP", (0, 6)),
    "meatgrind": ("TOUROFEGYPT.MAP", (1, 4)),
    "navalwar": ("XTsunami.MAP", (0, 2)),
    "megawealth": ("XMP10S4.MAP", (0, 2)),
}
NATIVE = ("native-easy", "native-medium", "native-brutal", "native-vera")
RUST_OPPONENTS = ("buro", "nexgen", "vanguard")


def choose_starts(starts, pair, swap):
    a, b = pair
    if a == b or a not in starts or b not in starts:
        raise ValueError(f"choose two different waypoints from {starts}")
    return (b, a) if swap else (a, b)


def static_map(name, source, required):
    cache = Path("runtime/nexgen-maps")
    atlas, terrain = (cache / f"{name.upper()}.{part}.json" for part in ("atlas", "terrain"))
    if not required and not atlas.exists() and not terrain.exists():
        return []
    if not atlas.is_file() or not terrain.is_file():
        raise ValueError(f"prepare {name} in {cache} with sparring/rust/nexgen/prepare_map.py")
    data = json.loads(atlas.read_bytes())
    tiles = json.loads(terrain.read_bytes())
    if (data.get("name", "").upper() != name.upper() or data["source"] != source or
            any(tiles[k] != data[k] for k in ("source", "rules")) or
            hashlib.sha256(Path("ini/rulesmd.ini").read_bytes()).hexdigest() != data["rules"] or
            hashlib.sha256(Path("ini/artmd.ini").read_bytes()).hexdigest() != tiles["art_sha256"]):
        raise ValueError(f"stale {name} map or rules, rebuild {cache}")
    return ["--atlas", str(atlas.resolve()), data["source"] + "-" + data["rules"],
            "--terrain", str(terrain.resolve())]


def rust_opponent(rival, name, maps, seed, source):
    home = Path("runtime", rival)
    if rival == "nexgen":
        return home / "nexgen-arena", ["--seed", str(seed), "--identity", *static_map(name, source, True)]
    path = home / "target/release" / (rival + ("-bot.exe" if os.name == "nt" else "-bot"))
    rules, art = "ini/rulesmd.ini", "ini/artmd.ini"
    if rival == "buro":
        return path, ["--rules", rules, "--art", art, "--match-info", *static_map(name, source, False)]
    return path, [rules, art, (maps / name).as_posix(), "0", str(seed)]


def main():
    root = Path(__file__).resolve().parent
    if root.name == "tools":
        root = root.parent
    os.chdir(root)
    package = (root / "bin/arena/RaArena").is_file()
    parser = argparse.ArgumentParser(description=__doc__)
    pool = root / "examples/ladder/maps.json"
    ladder = json.loads(pool.read_bytes()) if pool.is_file() else {}
    parser.add_argument("mode", nargs="?", choices=[*MAPS, *ladder],
                        help="Season 2 mode or ladder map (diagonal starts only)")
    parser.add_argument("opponent", nargs="?", choices=(*NATIVE, *RUST_OPPONENTS))
    parser.add_argument("--opponent-exe", type=Path, help="trusted local v2 executable instead of a named opponent")
    parser.add_argument("--prepare", action="store_true", help="extract maps for Vanguard")
    parser.add_argument("--game", default=os.getenv("RA_ARENA_GAME_DIR") or os.getenv("RA2_DIR"))
    parser.add_argument("--allow-unsandboxed-cpp", action="store_true", help="trusted Linux practice only")
    parser.add_argument("--bot", type=Path, default=Path("runtime/cpp-bots/contestant"))
    parser.add_argument("--side", choices=range(10), type=int, default=0)
    parser.add_argument("--enemy", choices=range(10), type=int, default=6)
    parser.add_argument("--frames", type=int, help="default 60000 for ladder, 108000 for Season 2")
    parser.add_argument("--waypoints", nargs=2, type=int, metavar=("OWN", "ENEMY"))
    parser.add_argument("--swap", action="store_true", help="exchange the two selected waypoints")
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--trace", action="store_true")
    parser.add_argument("--review", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    game = args.game
    if not game and not package and not Path("runtime/yr").is_dir() and Path("arena.local.json").is_file():
        game = json.loads(Path("arena.local.json").read_bytes()).get("gameDir")
    game = Path(game or ("/srv/ra-arena/yr" if package else "runtime/yr")).resolve()
    arena = "bin/arena/RaArena" if package else "dotnet/Arena/bin/Release/net8.0/RaArena"
    host = "bin/ra-arena-vera" if package else "target/release/ra-arena-vera"
    if args.opponent == "native-vera" and not args.prepare:
        host = "bin/ra-arena-vera-adaptive" if package else "target/release/ra-arena-vera-adaptive"
    if os.name == "nt":
        arena += ".exe"
        host += ".exe"
    maps = Path("maps" if package else "runtime/maps")
    if args.prepare:
        maps.mkdir(parents=True, exist_ok=True)
        for name, _ in MAPS.values():
            dest = maps / name
            if not dest.is_file():
                with tempfile.TemporaryDirectory(dir=maps) as tmp:
                    path = Path(tmp, name)
                    subprocess.run([host, "retail-map", "--name", name, "--ra2-dir", game, "--out", path], check=True)
                    path.replace(dest)
            print(name, dest.stat().st_size, "bytes")
        return 0
    entry = ladder.get(args.mode)
    if args.frames is None:
        args.frames = 60000 if entry else 108000
    if not args.mode or bool(args.opponent) == bool(args.opponent_exe) or args.frames <= 0:
        parser.error("choose a mode, one opponent and a positive frame limit")
    if entry:
        name, mode, default = entry["file"], entry["mode"], entry["diagonals"][0]
        if args.waypoints and not any(set(args.waypoints) == set(pair) for pair in entry["diagonals"]):
            parser.error(f"ladder requires diagonal waypoints from {entry['diagonals']} or their reverses")
        if 9 in (args.side, args.enemy) or args.frames > 60000:
            parser.error("ladder requires countries 0..8 and at most 60000 frames")
    else:
        name, default = MAPS[args.mode]
        mode = "yr:" + args.mode
    info = json.loads(subprocess.check_output([host, "map-info", "--name", name, "--ra2-dir", game]))
    try:
        own, enemy = choose_starts(info["starts"], args.waypoints or default, args.swap)
    except ValueError as e:
        parser.error(str(e))
    rival = args.opponent or "opponent"
    label = {"nexgen": "NexGen", "buro": "Buro"}.get(rival, rival)
    bots = {"contestant": {"kind": "cpp", "path": str(args.bot.resolve())}}
    if rival not in NATIVE:
        path = args.opponent_exe
        extra = []
        if rival in RUST_OPPONENTS:
            try:
                path, extra = rust_opponent(rival, name, maps, args.seed, info["sourceSha256"])
            except (OSError, ValueError, KeyError) as e:
                parser.error(str(e))
            for item in extra:
                if item.startswith(("ini/", maps.as_posix() + "/")) and not Path(item).is_file():
                    parser.error("missing " + item)
        if not path.is_file():
            parser.error(f"missing executable {path}")
        bots[label] = {"kind": "exe", "path": str(path.resolve()), "args": extra}
    cfg = dict(rules="full", map=name, gameMode=mode, unitCount=0, startingCredits=10000,
               crates=False, mcvRedeploy=True, shortGame=True, superweapons=True, shroud=True,
               intervalFrames=16, maxFrames=args.frames, scenarioSeed=args.seed, repeats=1,
               trace="own" if args.trace else "none", traceBot="contestant", bots=bots,
               lineup=[dict(bot="contestant", side=args.side, waypoint=own),
                       dict(bot=label, side=args.enemy, waypoint=enemy)])
    out = args.out or Path("runs", f"{args.mode}-{rival}-{time.time_ns()}")
    out.parent.mkdir(parents=True, exist_ok=True)
    config = out.parent / (out.name + ".json")
    with config.open("x", encoding="utf-8") as f:
        json.dump(cfg, f, indent=2)
    cmd = [arena, "run", "--game", game, "--config", config, "--out", out, "--vera-host", host]
    if package or args.allow_unsandboxed_cpp:
        cmd.append("--allow-unsandboxed-cpp")
    if rival not in NATIVE:
        cmd.append("--allow-exe-bots")
    if args.review:
        cmd.append("--review")
    print(f"Results: {out} (p1={own}, p2={enemy})", flush=True)
    status = subprocess.call(cmd)
    if args.review and (out / "review/round-1/index.json").is_file():
        print(f'{arena} review --run "{out}" --round 1 --stats')
    return status


if __name__ == "__main__":
    raise SystemExit(main())
