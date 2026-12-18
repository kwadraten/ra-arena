"""Verify the reviewed CnCNet MPMaps.ini snapshot and local retail maps, without copying maps."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from check_worker import ROOT, CASES
PREFIX = "Maps\\Yuri's Revenge\\"


def run(arena, game, host, ini, cpp=None, land_rush=None):
    # Older judges use a 512-byte line reader even for default Battle.
    version = subprocess.check_output([host, "--version"], timeout=10)
    assert len(version) <= 512 and b"map-pin;" in version, version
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
    oil = next(mode for mode in data["modes"] if mode["tag"] == "Oil In Centre")
    assert oil["unverifiedObjective"] and oil["forcedOptions"] and oil["mapCodeIni"] == "Standard.ini"
    land = next(mode for mode in data["modes"] if mode["tag"] == "Land Rush")
    assert land["spawnRow"] == 6 and land["unverifiedObjective"]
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
            fixed = len(room.get("fixedAi", []))
            assert manifest["maxCompetitorSeats"] == manifest["mapInfo"]["maxSeats"] - fixed
            assert manifest["mapSha256"] == room["lobby"]["mapSha256"]
            reviewed = "landRushIni" in room["lobby"]
            assert manifest["lobbyRulesApplied"] == reviewed
            assert manifest["unverifiedObjective"] == unknown
            if not unknown:
                assert manifest["lobbyDeclaration"] == maps[room["lobby"]["entry"]]
            loaded = manifest["roundHashes"]["1"]["effectiveMode"]["originalRow"]
            if not unknown:
                assert loaded == rows[room["lobby"]["tag"]][1]
            trace = (output / result["traceFiles"][0]).read_bytes().splitlines()
            opening = json.loads(trace[1])["observation"]["matchInfo"]
            assert opening["competitorSeats"] == len(room["lineup"])
            assert opening["mode"]["originalRow"] == loaded
            if not reviewed:
                assert opening["mode"]["domain"] == "yr" and opening["mode"]["id"] == room["gameMode"][3:]
            assert len(manifest["forcedOptionsSha256"]) == 64
            assert manifest["stockLayer"]["overrideSha256"] == manifest["roundHashes"]["1"]["effectiveMode"]["overrideSha256"]
            if unknown:
                assert opening["objectiveState"] == "unknown" and opening["objectives"][0]["kind"] == "custom"
                assert result["winner"] is None and result["reason"] == "Unverified external objective"
            else:
                assert opening["objectiveState"] == "none" and not opening["objectives"]
            assert opening["map"]["name"] == Path(room["map"]).name
            assert all(key not in json.dumps(opening) for key in ("lobby", "Briefing", "sha256", ".ini"))
            replay = output / "replays/round-1.json"
            engine = output / "engine/round-1.json"
            verify = [host, "verify", "--ra2-dir", game, "--replay", replay]
            report = subprocess.check_output([*verify, "--config", engine], timeout=60, text=True)
            if reviewed:
                standalone = subprocess.check_output(verify, timeout=60, text=True)
                assert report.endswith(standalone) and "verified hashes=64" in standalone
                pin = hashlib.sha256(land_rush.read_bytes()).hexdigest()
                assert opening["mode"] == dict(domain="cncnet", id="landrush", modeClass="ManBattle", originalRow=6)
                assert manifest["lobbyRuleSource"] == "verified-stock-equivalent"
                assert manifest["mapCodeSha256"] == manifest["roundHashes"]["1"]["effectiveMode"]["landRushSha256"] == pin
                for path, key in [(engine, "landRushSha256"), (replay, "arena_land_rush_sha256")]:
                    original = path.read_bytes()
                    changed = json.loads(original)
                    assert changed.pop(key) == pin
                    try:
                        for data in (changed, changed | {key: "0"*64}):
                            path.write_text(json.dumps(data), encoding="utf-8")
                            bad = subprocess.run([*verify, "--config", engine], timeout=60, capture_output=True)
                            assert bad.returncode and b"Land Rush" in bad.stderr, bad.stderr
                    finally:
                        path.write_bytes(original)
            frame = result["gameTimeFrames"]
            assert f"final_tick={frame} hash={result['stateHash']}" in report, report
            if unknown:
                assert report == subprocess.check_output(verify, timeout=60, text=True)
                assert "verified stock " not in report
                verdict = json.loads(report.split("verified trial ")[1].splitlines()[0])
                assert verdict == dict(status="invalid", reason=result["reason"], winners=[],
                                       mapSha256=manifest["mapSha256"],
                                       rulesHash=manifest["roundHashes"]["1"]["rulesHash"])
                data_in = json.loads(replay.read_bytes())
                assert data_in.pop("arena_unverified_objective")
                assert not any(t.get("arena_score_tail") for t in data_in["ticks"])
                changed = json.loads(engine.read_bytes())
                assert changed.pop("unverifiedObjective")
                edited = work / "edited.json"
                for doc, command in [(changed, [*verify, "--config", edited]),
                                     (data_in, [*verify[:-1], edited, "--config", engine])]:
                    edited.write_text(json.dumps(doc), encoding="utf-8")
                    bad = subprocess.run(command, capture_output=True, timeout=60)
                    assert bad.returncode and b"objective verification status" in bad.stderr, bad.stderr
                if label == "elimination":
                    assert 91 < frame < room["maxFrames"], frame
                else:
                    assert frame == 64
            else:
                assert "verified stock " in report and frame == 64
            print(label, loaded, frame, result["status"], result["stateHash"], flush=True)

        for stem, tag, mode in [("xmp02t2", "Battle", "battle"), ("xmp02t2", "Meat Grinder", "meatgrind"),
                                ("xmp03t4", "Team Alliance", "teamgame"),
                                ("xmp10s4", "Naval War", "navalwar"), ("xmp14mw", "Megawealth", "megawealth")]:
            filename = stem.upper() + ".MAP"
            actual = json.loads(subprocess.check_output([host, "map-info", "--name", filename, "--ra2-dir", game]))
            lobby = dict(path=str(ini), sha256=data["sha256"], entry=PREFIX + stem, tag=tag,
                         mapSha256=actual["sourceSha256"], allowUnsupported=True)
            room = dict(map=filename, rules="full", gameMode="yr:" + mode, lobby=lobby, unitCount=0,
                        maxFrames=64, scenarioSeed=498121141, botMs=600,
                        bots={name: dict(kind="wasm", path="idle.wasm") for name in ("First", "Second")},
                        lineup=[dict(bot="First", side=0, waypoint=0), dict(bot="Second", side=1, waypoint=1)])
            if mode == "teamgame":
                room["lineup"] = [dict(bot=bot, team=i % 2, side=i, waypoint=i)
                                  for i, bot in enumerate(("First", "Second", "Third", "Fourth"))]
                for name in ("Third", "Fourth"):
                    room["bots"][name] = dict(kind="wasm", path="idle.wasm")
            play(mode, room)
            if stem == "xmp10s4":
                four = room, actual
        if land_rush:
            filename = "XMP09DU.MAP"
            info = json.loads(subprocess.check_output([host, "map-info", "--name", filename, "--ra2-dir", game]))
            selected = dict(path=str(ini), sha256=data["sha256"], entry=PREFIX + "xmp09du",
                            tag="Land Rush", mapSha256=info["sourceSha256"])
            trial = room | dict(map=filename, gameMode="yr:duel", unitCount=2)
            play("rush-no-code", trial | dict(lobby=selected), "Unsupported lobby")
            play("rush-unsupported", trial | dict(lobby=selected | dict(allowUnsupported=True)), unknown=True)
            changed = work / "changed.ini"
            changed.write_bytes(land_rush.read_bytes() + b" ")
            play("rush-modified", trial | dict(lobby=selected | dict(landRushIni=changed.name)), "Land Rush map code")
            verified = trial | dict(lobby=selected | dict(landRushIni=str(land_rush)))
            play("rush", verified)
            play("rush-swapped", verified | dict(lineup=verified["lineup"][::-1]))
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
        # Exercise the same start geometry under an unverified economic label.
        # It cannot turn the stock victory check into a resource objective.
        economic = source.replace("CustomMission", "Oil In Centre").replace("GameMode=5", "GameMode=1")
        economic = economic.replace("[Oil In Centre]", "[Oil In Centre]\nMapCodeIniName=Standard.ini")
        oil_file = work / "economic.ini"
        oil_file.write_bytes(economic.encode())
        oil_room = custom | dict(path=oil_file.name, tag="Oil In Centre",
                                 sha256=hashlib.sha256(oil_file.read_bytes()).hexdigest())
        play("oil", room | dict(lobby=oil_room, gameMode="yr:battle"), unknown=True)
        if cpp:
            bots = room["bots"] | dict(Second=dict(kind="cpp", path=str(cpp)))
            play("elimination", room | dict(lobby=custom, bots=bots, maxFrames=512,
                                             shortGame=True, mcvRedeploy=False), unknown=True)
        room, actual = four
        source = source.split("MaxPlayers=")[0] + "MaxPlayers=4\n"
        source += "".join(f"Waypoint{c['waypoint']}={c['y']*1000+c['x']}\n" for c in actual["startCells"])
        for minimum in ("bad", "3"):
            local.write_bytes((source + f"MinPlayers={minimum}\n").encode())
            custom = custom | dict(mapSha256=actual["sourceSha256"],
                                   sha256=hashlib.sha256(local.read_bytes()).hexdigest())
            trial = room | dict(gameMode="yr:megawealth", lobby=custom)
            play("minimum-" + minimum, trial, "MinPlayers")
        reserved = trial | dict(fixedAi=[dict(slot=4, side=4, difficulty="easy")])
        play("minimum-with-ai", reserved, unknown=True)
        play("slot-conflict", trial | dict(fixedAi=[dict(slot=2, side=4)]), "waypoints must be distinct")
        play("overflow", reserved | dict(players=4), "at most 3")
        print("Checked catalog pins, engine start cells, unsupported rules and reservations")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "ini"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--land-rush", type=Path, help="reviewed CnCNet Land Rush.ini")
    parser.add_argument("--cpp", type=Path, help="stage tests/wasm/sell-cpp to check early elimination")
    run(**{k: v.resolve() if v else None for k, v in vars(parser.parse_args()).items()})
