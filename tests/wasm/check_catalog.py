"""Verify the reviewed CnCNet MPMaps.ini snapshot and local retail maps, without copying maps."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from check_worker import ROOT, CASES

PREFIX = "Maps\\Yuri's Revenge\\"


def run(arena, game, host, ini):
    data = json.loads(subprocess.check_output([arena, "catalog", "--ini", ini], timeout=30))
    maps = {row["entry"]: row for row in data["maps"]}
    assert len(maps) == 581 and sum(row["listed"] for row in maps.values()) == 580
    assert data["sha256"] == hashlib.sha256(ini.read_bytes()).hexdigest()
    for name, count in [("2_hard_survival_razer", 2), ("4_get_to_the_chopper_dctanxman", 4)]:
        info = maps[PREFIX + "Survival\\" + name]
        assert info["competitorSeats"] == count and info["fixedSlots"] == [count + 1]
        assert info["fixedWaypoints"] == [count] and info["modes"][0]["spawnRow"] is None
    rows = {mode["tag"]: (mode["listIndex"], mode["spawnRow"]) for mode in data["modes"]}
    assert rows["Naval War"] == (6, 8) and rows["Megawealth"] == (8, 5) and rows["Oil In Centre"] == (16, 1)
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        (work / "idle.wasm").write_bytes(CASES["idle"][0])
        config = work / "room.json"

        def play(label, room, error=None, unknown=False):
            output = work / label
            config.write_text(json.dumps(room), encoding="utf-8")
            proc = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                   "--vera-host", host, "--trace", "own", "--trace-bot", "First"],
                                  timeout=90, cwd=ROOT, capture_output=True)
            if error:
                assert proc.returncode == 1 and error.encode() in proc.stderr, (label, proc.stderr)
                assert not (output / "results.jsonl").exists()
                return
            assert proc.returncode == 2, proc.stderr
            result = json.loads((output / "results.jsonl").read_bytes())
            assert not result["ranked"] and result["status"] == ("invalid" if unknown else "timeout") and not result["faults"]
            manifest = json.loads((output / "manifest.json").read_bytes())
            assert not manifest["lobbyRulesApplied"]
            assert manifest["unverifiedObjective"] == unknown
            if not unknown:
                assert manifest["lobbyDeclaration"] == maps[room["lobby"]["entry"]]
            loaded = manifest["roundHashes"]["1"]["effectiveMode"]["originalRow"]
            if not unknown:
                assert loaded == rows[room["lobby"]["tag"]][1]
            trace = (output / result["traceFiles"][0]).read_bytes().splitlines()
            opening = json.loads(trace[1])["observation"]["matchInfo"]
            assert opening["mode"]["originalRow"] == loaded
            if unknown:
                assert opening["objectiveState"] == "unknown" and opening["objectives"][0]["kind"] == "custom"
                assert result["winner"] is None and result["reason"] == "Unverified external objective"
            else:
                assert opening["objectiveState"] == "none" and not opening["objectives"]
            assert all(key not in json.dumps(opening) for key in ("lobby", "Briefing", "sha256", ".ini", room["map"]))
            verify = subprocess.check_output([host, "verify", "--ra2-dir", game, "--replay",
                                              output / "replays/round-1.json", "--config",
                                              output / "engine/round-1.json"], timeout=60, text=True)
            assert f"final_tick=64 hash={result['stateHash']}" in verify, verify
            print(label, loaded, result["stateHash"], flush=True)

        for stem, tag, mode in [("xmp02t2", "Battle", "battle"), ("xmp02t2", "Meat Grinder", "meatgrind"),
                                ("xmp10s4", "Naval War", "navalwar"), ("xmp14mw", "Megawealth", "megawealth")]:
            filename = stem.upper() + ".MAP"
            actual = json.loads(subprocess.check_output([host, "map-info", "--name", filename, "--ra2-dir", game]))
            lobby = dict(path=str(ini), sha256=data["sha256"], entry=PREFIX + stem, tag=tag,
                         mapSha256=actual["sourceSha256"], allowUnsupported=True)
            room = dict(map=filename, rules="full", gameMode="yr:" + mode, lobby=lobby, unitCount=0,
                        maxFrames=64, scenarioSeed=498121141, botMs=600,
                        bots={name: dict(kind="wasm", path="idle.wasm") for name in ("First", "Second")},
                        lineup=[dict(bot="First", side=0, waypoint=0), dict(bot="Second", side=1, waypoint=1)])
            play(mode, room)
        play("wrong-tag", room | dict(gameMode="yr:battle"), "spawn row")
        for label, changes, error in [
            ("version", dict(sha256="0"*64), "Catalog version"),
            ("overlay", dict(allowUnsupported=False), "Unsupported lobby"),
            ("map", dict(mapSha256="0"*64), "Catalog map"),
            ("cells", dict(entry=PREFIX+"xmp02t2", tag="Battle"), "start cell"),
        ]:
            play(label, room | dict(lobby=lobby | changes, gameMode="yr:battle" if label == "cells"
                                    else room["gameMode"]), error)
        play("slots", room | dict(lobby=lobby | dict(entry=PREFIX+"Survival\\2_hard_survival_razer",
                                                      tag="Survival")), "Reserved AI")
        local = work / "synthetic.ini"
        source = "[GameModes]\n0=CustomMission\n[CustomMission]\nForcedSpawnIniOptions=Launch\n[Launch]\nGameMode=5\n[MultiMaps]\n0=Maps\\test\n[Maps\\test]\nGameModes=CustomMission\nMaxPlayers=2\n"
        source += "".join(f"Waypoint{cell['waypoint']}={cell['y']*1000+cell['x']}\n" for cell in actual["startCells"])
        local.write_bytes(source.encode())
        custom = lobby | dict(path=local.name, sha256=hashlib.sha256(local.read_bytes()).hexdigest(),
                              entry="Maps\\test", tag="CustomMission")
        play("unknown", room | dict(lobby=custom), unknown=True)
        print("Checked catalog pins, engine start cells, unsupported rules and reservations")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "ini"):
        parser.add_argument("--" + key, type=Path, required=True)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
