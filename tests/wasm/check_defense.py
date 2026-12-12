"""Unranked two-team deadline and stage verification. Same local inputs as check_modes.py."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from check_modes import ROOT


def run(arena, host, game, cpp, module):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        local = work / "opening.wasm"
        local.write_bytes(module.read_bytes())
        config = work / "config.json"
        room = dict(map="XMP02T2.MAP", rules="full", gameMode="yr:battle", unitCount=0,
                    scenarioSeed=498121141, maxFrames=128, intervalFrames=16, botMs=600, repeats=1,
                    bots=dict(Moon=dict(kind="wasm", path=local.name), Cpp=dict(kind="cpp", path=str(cpp))),
                    lineup=[dict(bot="Moon", side=0, team=0, waypoint=0),
                            dict(bot="Cpp", side=3, team=1, waypoint=1)])

        def play(label, expected):
            config.write_text(json.dumps(room), encoding="utf-8")
            output = work / label
            proc = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                   "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "own",
                                   "--trace-bot", "Moon"], cwd=ROOT, timeout=90)
            assert proc.returncode == (0 if expected == "finished" else 2)
            result = json.loads((output / "results.jsonl").read_bytes())
            assert not result["ranked"] and result["status"] == expected, result
            table = output / "qualification-table.json"
            assert table.exists() == (expected == "finished")
            if table.exists():
                data = json.loads(table.read_bytes())
                meta = json.loads((output / "manifest.json").read_bytes())
                task = meta["settings"]["defense"]
                assert data["format"] == "defense" and data["policyVersion"] == task["version"]
                assert data["gameMode"] == room["gameMode"] and data["rulesHash"] == task["rulesHash"]
                assert data["forcedOptionsSha256"] == meta["forcedOptionsSha256"]
                teams = {seat["team"] for seat in room["lineup"]}
                assert len(data["rows"]) == len(teams)
                for row in data["rows"]:
                    team = row["team"]
                    assert row["bots"] == sorted(s["bot"] for s in room["lineup"] if s["team"] == team)
                    assert row["role"] == ("defender" if team == task["team"] else "attacker")
                    assert row["rounds"] == [1] and row["timeouts"] == 0
                    winner = result["decision"]["winningTeam"]
                    assert row["wins"] == (winner == team) and row["draws"] == (winner is None)
                    assert row["wins"] + row["draws"] + row["losses"] == 1
            return output, result

        baseline, _ = play("baseline", "timeout")
        manifest = json.loads((baseline / "manifest.json").read_bytes())
        policy = dict(version=1, mapSha256=manifest["mapSha256"],
                      rulesHash=manifest["roundHashes"]["1"]["rulesHash"], team=0, deadlineFrame=48)
        room["defense"] = dict(policy, rulesHash="0"*16)
        invalid, _ = play("wrong-rules", "invalid")
        assert not (invalid / "replays/round-1.json").exists()
        del room["defense"]
        sidecar = work / "Isle.arena.toml"
        declaration = dict(version=1, gameMode=room["gameMode"], mapSha256=policy["mapSha256"],
                           rulesHash=policy["rulesHash"], forcedOptionsSha256=manifest["forcedOptionsSha256"],
                           objective="defense", visibility="public", defendingTeam=0, phaseFrame=48, deadlineFrame=96)

        def select(fields, suffix=""):
            raw = ("".join(f"{k} = {json.dumps(v)}\n" for k, v in fields.items()) + suffix).encode()
            sidecar.write_bytes(raw)
            room["scenario"] = dict(path=sidecar.name, sha256=hashlib.sha256(raw).hexdigest())

        for name, overrides, error in [
                ("edited", {}, "digest differs"),
                ("duplicate", {}, "duplicate scenario"),
                ("script", {"script": "run"}, "Unknown scenario"),
                ("unsupported", {"objective": "unknown"}, "public defense"),
                ("options", {"forcedOptionsSha256": "0"*64}, "forced options differ"),
                ("mode", {"gameMode": "yr:navalwar"}, "matching gameMode"),
                ("map", {"mapSha256": "0"*64}, "declared map digest")]:
            select(declaration | overrides, "version = 1" if name == "duplicate" else "")
            if name == "edited":
                sidecar.write_bytes(sidecar.read_bytes() + b"# changed")
            config.write_text(json.dumps(room), encoding="utf-8")
            bad = subprocess.run([arena, "run", "--config", config, "--out", work / name,
                                  "--game", game, "--vera-host", host], capture_output=True, timeout=60)
            assert bad.returncode and error.encode() in bad.stderr, (name, bad.stderr)
            assert not (work / name / "results.jsonl").exists()
        print("Rejected seven invalid declarations before play", flush=True)
        cases = []
        for label, defense in [("hold", policy), ("stages", dict(policy, phaseFrame=48, deadlineFrame=96)),
                               ("attacker", dict(policy, team=1))]:
            if label == "stages":
                select(declaration)
            else:
                room.pop("scenario", None)
                room["defense"] = defense
            output, result = play(label, "finished")
            if label == "stages":
                settings = json.loads((output / "manifest.json").read_bytes())["settings"]
                assert settings["scenario"] == room["scenario"] and settings["defense"] == defense
                sidecar.unlink()
            else:
                del room["defense"]
            expected = dict(frame=defense["deadlineFrame"], stage=2 if label == "stages" else 1,
                            winningTeam=defense["team"], reason="held_until_deadline")
            assert result["decision"] == expected and result["winner"] == f"p{1+defense['team']}"
            updates = {}
            for line in (output / result["traceFiles"][0]).read_bytes().splitlines():
                info = json.loads(line).get("observation", {}).get("matchInfo")
                if info:
                    assert info["role"] == ("attacker" if label == "attacker" else "defender")
                    assert "mapSha256" not in info and "rulesHash" not in info
                    assert "scenario" not in info and "forcedOptionsSha256" not in info
                    updates[info["effectiveFrame"]] = info["objectives"][0]
            assert updates[0]["deadlineFrame"] == 48
            if label == "stages":
                assert updates[0]["kind"] == "phase_transition"
                assert updates[48]["kind"] == "hold" and updates[48]["deadlineFrame"] == 96
            else:
                assert updates[0]["kind"] == ("hold" if label == "hold" else "eliminate")
            cases.append((output / "replays/round-1.json", expected, result["stateHash"]))

        # Stage one may pass by survival, but phase two has its own objective.
        scenario = declaration | dict(version=2, stage1="any", stage1end=48,
                                      stage1goal1="score:99999", stage1goal2="hold",
                                      stage2="all", stage2end=96, stage2goal1="hold")
        del scenario["phaseFrame"]
        for key, changes, error in [
                ("misaligned", dict(stage1end=47), "Invalid scenario stage"),
                ("wrong-end", dict(stage2end=80), "Last stage"),
                ("duplicate-goal", dict(stage2goal2="hold"), "Invalid scenario stage"),
                ("out-of-bounds-site", dict(stage2goal2="capture:512:0"), "Invalid scenario stage"),
                ("invalid-combiner", dict(stage1="other"), "Invalid scenario stage"),
                ("invalid-score", dict(stage1goal1="score:0"), "Invalid scenario stage")]:
            select(scenario | changes)
            config.write_text(json.dumps(room), encoding="utf-8")
            bad = subprocess.run([arena, "run", "--config", config, "--out", work / key,
                                  "--game", game, "--vera-host", host], capture_output=True, timeout=60)
            assert bad.returncode and error.encode() in bad.stderr, (key, bad.stderr)
            assert not (work / key / "results.jsonl").exists()
        print("Rejected six invalid timed groups before simulation", flush=True)
        for label, last, expected_frame in [("complete", {}, 96),
                                             ("fail", dict(stage2goal2="eliminate"), 96),
                                             ("early", dict(stage1="all"), 48)]:
            select(scenario | last)
            output, result = play(label, "finished")
            passed = label == "complete"
            expected = dict(frame=expected_frame, stage=1 if label == "early" else 2,
                            winningTeam=0 if passed else 1, reason="stages_completed" if passed else "stage_failed")
            assert result["decision"] == expected and result["winner"] == ("p1" if passed else "p2")
            observations = [json.loads(line).get("observation", {}).get("matchInfo")
                            for line in (output / result["traceFiles"][0]).read_bytes().splitlines()]
            updates = {info["effectiveFrame"]: info["objectives"] for info in observations if info}
            assert [g["kind"] for g in updates[0]] == [last.get("stage1", "any"), "score", "hold"]
            assert updates[0][1]["publicTarget"] == "99999" and updates[0][1]["id"] == "s1g1"
            if not passed and expected_frame == 48:
                assert 48 not in updates
            else:
                assert updates[48][0]["kind"] == "all" and updates[48][1]["id"] == "s2g1"
            cases.append((output / "replays/round-1.json", expected, result["stateHash"]))
        select(scenario | dict(stage1goal1="capture:0:0"))
        unbound, _ = play("missing-site", "invalid")
        assert not (unbound / "replays/round-1.json").exists()
        del room["scenario"]
        room.update(map="XMP10S4.MAP", fixedAi=[dict(slot=3, side=4, team=1, difficulty="easy")])
        base, _ = play("fixed-base", "timeout")
        base_manifest = json.loads((base / "manifest.json").read_bytes())
        room["defense"] = policy | dict(mapSha256=base_manifest["mapSha256"],
                                        rulesHash=base_manifest["roundHashes"]["1"]["rulesHash"])
        fixed, result = play("fixed", "finished")
        assert result["nativeAiProof"]["difficulty"] == "easy"
        assert result["winner"] == "p1" and result["waypoints"]["p3"] == 2
        assert {s["bot"] for s in json.loads((fixed / "standings.json").read_bytes())} == {"Moon", "Cpp"}
        cases.append((fixed / "replays/round-1.json", cases[0][1], result["stateHash"]))

        room.pop("defense")
        room.update(map="C1A01MD.MAP", gameMode="yr:cooperative",
                    lineup=[dict(bot="Moon", side=0, team=0), dict(bot="Cpp", side=1, team=0)],
                    fixedAi=[dict(slot=3, side=6, team=1, difficulty="hard"),
                             dict(slot=4, side=7, team=1, difficulty="hard")])
        for name, overrides, error in [
                ("coop-wrong-map", dict(map="XMP10S4.MAP"), "retail cooperative map"),
                ("coop-slots", dict(fixedAi=[room["fixedAi"][0]]), "two fixed AI opponents"),
                ("coop-teams", dict(lineup=[room["lineup"][0],dict(bot="Cpp", team=1)]), "team 0 controllers")]:
            config.write_text(json.dumps(room | overrides), encoding="utf-8")
            bad = subprocess.run([arena, "run", "--config", config, "--out", work / name,
                                  "--game", game, "--vera-host", host], capture_output=True, timeout=60)
            assert bad.returncode and error.encode() in bad.stderr, (name, bad.stderr)
        base, trial = play("coop-trial", "invalid")
        assert trial["winner"] is None and trial["reason"] == "Unverified external objective"
        trial_verify = [host, "verify", "--ra2-dir", game, "--replay", base / "replays/round-1.json",
                        "--config", base / "engine/round-1.json"]
        report = subprocess.check_output(trial_verify, cwd=work, text=True, timeout=60)
        assert "verified stock " not in report and "verified trial " in report
        assert f"final_tick=128 hash={trial['stateHash']}" in report
        meta = json.loads((base / "manifest.json").read_bytes())
        assert meta["unverifiedObjective"] and meta["maxCompetitorSeats"] == 2
        mode = meta["roundHashes"]["1"]["effectiveMode"]
        assert mode["originalRow"] == 3 and mode["overrideFile"] == "MPCoopMD.ini"
        assert mode["class"] == "Cooperative" and trial["nativeAiProof"]["nonPassiveHouses"] == 4
        info = json.loads((base / trial["traceFiles"][0]).read_bytes().splitlines()[1])["observation"]["matchInfo"]
        assert info["competitorSeats"] == 2 and info["objectiveState"] == "unknown"
        assert info["mode"]["id"] == "cooperative" and "C1A01MD" not in json.dumps(info)
        room["defense"] = policy | dict(mapSha256=meta["mapSha256"], rulesHash=meta["roundHashes"]["1"]["rulesHash"])
        coop, result = play("coop-hold", "finished")
        assert result["winners"] == ["p1", "p2"] and result["winner"] is None, result
        assert {s["bot"] for s in json.loads((coop / "standings.json").read_bytes())} == {"Moon", "Cpp"}
        cases.append((coop / "replays/round-1.json", cases[0][1], result["stateHash"]))

        local.unlink()
        for replay, expected, state in cases:
            engine = replay.parents[1] / "engine/round-1.json"
            command = [host, "verify", "--ra2-dir", game, "--config"]
            verify = [*command, engine, "--replay"]
            target = 48 if expected["frame"] > 48 else 16
            report = subprocess.check_output([*verify, replay, "--rules-at", f"0,{target}"],
                                             text=True, cwd=work, timeout=60)
            snapshot = json.loads(report.split("verified rules ")[1].splitlines()[0])
            output = replay.parents[1]
            result = json.loads((output / "results.jsonl").read_bytes())
            observations = [json.loads(line).get("observation", {}).get("matchInfo")
                            for line in (output / result["traceFiles"][0]).read_bytes().splitlines()]
            current = [info for info in observations if info and info["effectiveFrame"] <= target][-1]
            assert snapshot["defense"] == {k: current[k] for k in ("role", "objectiveState", "objectives")}
            if fixed in replay.parents:
                for point in ("2,0", "0,1", "0,48"):
                    bad = subprocess.run([*verify, replay, "--rules-at", point], cwd=work,
                                         capture_output=True, timeout=60)
                    assert bad.returncode and b"verified rules " not in bad.stdout

            assert json.loads(report.split("verified defense ")[1].splitlines()[0]) == expected
            assert f"final_tick={expected['frame']} hash={state}" in report
            if replay == cases[0][0] or fixed in replay.parents:
                keys = ("difficulty",) if fixed in replay.parents else (
                    "side", "name", "nativeAi", "superweapons", "startingCredits")
                config_copy = work / "changed-room.json"
                for key in keys:
                    changed = json.loads(engine.read_bytes())
                    if key in ("side", "name", "nativeAi"):
                        changed["seats"][1][key] = {"side": 2, "name": "Other", "nativeAi": True}[key]
                    elif key == "difficulty":
                        changed["seats"][2][key] = "hard"
                    elif key == "startingCredits":
                        changed[key] += 100
                    else:
                        changed[key] = not changed[key]
                    config_copy.write_text(json.dumps(changed), encoding="utf-8")
                    bad = subprocess.run([*command, config_copy, "--replay", replay],
                                         capture_output=True, cwd=work, timeout=60)
                    assert bad.returncode and b"expected room or seats" in bad.stderr, (key, bad.stderr)
                print("Rejected changed", keys, flush=True)
            data = json.loads(replay.read_bytes())
            data["arena_defense"]["decision"]["winningTeam"] ^= 1
            altered = work / "altered.json"
            altered.write_text(json.dumps(data), encoding="utf-8")
            bad = subprocess.run([*verify, altered], capture_output=True, cwd=work, timeout=60)
            assert bad.returncode and b"defense result does not match playback" in bad.stderr, bad.stderr
            data["arena_defense"]["decision"]["winningTeam"] ^= 1
            data["arena_defense"]["policy"]["team"] ^= 1
            altered.write_text(json.dumps(data), encoding="utf-8")
            bad = subprocess.run([*verify, altered], capture_output=True, cwd=work, timeout=60)
            assert bad.returncode and b"expected defense policy" in bad.stderr, bad.stderr
            del data["arena_defense"]
            altered.write_text(json.dumps(data), encoding="utf-8")
            bad = subprocess.run([*verify, altered], capture_output=True, cwd=work, timeout=60)
            assert bad.returncode and b"missing Arena defense proof" in bad.stderr, bad.stderr
            print("Verified decision and rejected altered winner", expected, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arena", "host", "game", "cpp", "module"):
        parser.add_argument("--" + arg, required=True, type=Path)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
