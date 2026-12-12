"""Create a private RA Arena mixed policy from one stock baseline and reviewed staged entrants.

Example: python tools/mixed-policy.py --baseline runs/example/manifest.json --arena PATH/RaArena.exe
  --host PATH/ra-arena-vera.exe --game runtime/yr --entrant Alpha 0 runtime/alpha
  --entrant Beta 3 runtime/beta --out runtime/policy.json
"""
import argparse
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def entrant(name, side, directory):
    directory = Path(directory).resolve(strict=True)
    receipt = directory / "build.json"
    build = json.loads(receipt.read_bytes())
    if build.get("target") == "win-x64" and build.get("schemaVersion") == 1:
        kind, file, pin = "cpp", "bot.exe", build["binarySha256"]
        if int(side) not in json.loads((directory / "bot.json").read_bytes())["sides"]:
            raise ValueError(f"{name} does not declare side {side}")
    elif build.get("profile") == "moonbit-wasm-release" and build.get("version") == 1:
        kind, file, pin = "wasm", "bot.wasm", build["moduleSha256"]
        if build["workerSha256"] != digest(ROOT / "target/release/ra-arena-wasm-worker.exe"):
            raise ValueError(f"{name} used a different worker")
    else:
        raise ValueError(f"{name} has an unsupported receipt")
    if digest(directory / file) != pin.lower():
        raise ValueError(f"{name} has changed since staging")
    return dict(name=name, kind=kind, directory=str(directory), side=int(side), sha256=pin.lower(),
                receiptSha256=digest(receipt), toolchain=build["toolchain"])


def generate(baseline, arena, host, game, entrants):
    m = json.loads(baseline.read_bytes())
    settings = m["settings"]
    forced = m["forcedOptions"]
    mode = m["selectedMode"]["id"]
    if (m["ranked"] or m["engine"] != "vera20k" or settings["rules"] != "full" or
            mode not in {"yr:battle", "yr:navalwar", "yr:duel", "yr:meatgrind"} or
            settings.get("lobby") or settings.get("fixedAi") or settings.get("defense") or not forced["shortGame"] or
            forced["fogOfWar"] or any(forced[k] for k in ("allowSetArchive", "allowPowerToggle", "allowPaidSuperweapons"))):
        raise ValueError("Expected an unranked two-seat stock Short Game baseline without optional commands")
    first, = m["rounds"]
    left, right = first["seats"]
    if any(s["native"] or s["team"] is not None for s in (left, right)):
        raise ValueError("Expected two independent external seats")
    entries = [entrant(*row) for row in entrants]
    if {e["kind"] for e in entries} != {"cpp", "wasm"} or len({e["name"].lower() for e in entries}) != len(entries):
        raise ValueError("Supply both languages and unique names")
    return dict(version=1, gameMode=mode, map=m.get("mapAlias", m["map"]), mapSha256=m["mapSha256"],
                rulesHash=m["roundHashes"][str(first["id"])]["rulesHash"],
                forcedOptionsSha256=m["forcedOptionsSha256"], host=str(host.resolve()), hostSha256=digest(host),
                game=str(game.resolve(strict=True)), arena=str(arena.resolve()), arenaSha256=digest(arena),
                arenaDllSha256=digest(arena.with_suffix(".dll")),
                workerSha256=digest(ROOT / "target/release/ra-arena-wasm-worker.exe"),
                waypoints=[left["waypoint"], right["waypoint"]], maxFrames=settings["maxFrames"],
                unitCount=forced["unitCount"], startingCredits=forced["startingCredits"],
                mcvRedeploy=forced["mcvRedeploy"], superweapons=forced["superweapons"], entrants=entries)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("baseline", "arena", "host", "game", "out"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--entrant", action="append", nargs=3, metavar=("NAME", "SIDE", "DIR"), required=True)
    args = parser.parse_args()
    data = generate(args.baseline, args.arena, args.host, args.game, args.entrant)
    with args.out.open("x", encoding="utf-8", newline="\n") as target:
        json.dump(data, target, indent=2)
        target.write("\n")
    print(args.out, digest(args.out))
