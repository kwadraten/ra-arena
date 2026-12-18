"""Windows unranked stock-mode checks. Supply the staged C++ SDK example and opening.wasm."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
FRAMES = 2400


def check_layer(host, game, work, engine, replay, manifest, mode, negative):
    layer = manifest["stockLayer"]
    cfg = json.loads(engine.read_bytes())
    assert cfg["mapSha256"] == manifest["mapInfo"]["sourceSha256"] == manifest["mapSha256"]
    assert layer == cfg["stockLayer"] == {key: mode[key] for key in layer}
    assert cfg["stockMode"] == layer["originalRow"] == manifest["selectedMode"]["originalRow"]
    if not negative:
        return
    probe = [host, "mode-info", "--ra2-dir", game, "--stock-mode"]
    assert json.loads(subprocess.check_output([*probe, str(cfg["stockMode"])], timeout=30)) == layer
    for row in ("4", "0", "999", "MPBattleMD.ini"):
        bad = subprocess.run([*probe, row], capture_output=True, timeout=30)
        assert bad.returncode and not bad.stdout, (row, bad.stdout)
    changed = work / "layer.json"
    rejected = work / "rejected.json"
    edits = [dict(stockLayer=layer | patch) for patch in (
        dict(overrideSha256="0"*64), dict(includeSha256=["1"*64]),
        dict(overrideFile="MPDuelMD.ini"), dict(originalRow=6))]
    for patch in [*edits, dict(mapSha256="0"*64)]:
        changed.write_text(json.dumps(cfg | patch), encoding="utf-8")
        error = b"mapsha256" if "mapSha256" in patch else b"layer"
        for command in (["run", "--controller", "idle", "--replay-out", rejected],
                        ["verify", "--replay", replay]):
            bad = subprocess.run([host, *command, "--config", changed, "--ra2-dir", game],
                                 cwd=work, capture_output=True, timeout=60)
            assert bad.returncode and error in bad.stderr.lower(), (patch, bad.stderr)
            assert b"MATCH " not in bad.stdout and b"verified stock " not in bad.stdout
            assert not rejected.exists()
    # Legacy engine configs had no digest pin. Keep the mode/seat checks active.
    del cfg["stockLayer"], cfg["mapSha256"]
    changed.write_text(json.dumps(cfg), encoding="utf-8")
    old = subprocess.check_output([host, "verify", "--replay", replay, "--config", changed,
                                   "--ra2-dir", game], cwd=work, timeout=120)
    assert b"verified stock " in old
    print("Mode selection, map and layer pins and legacy verification passed", flush=True)


def check_output(output, mode, expected, digest, start, snapshots, map_name):
    manifest = json.loads((output / "manifest.json").read_bytes())
    metadata = manifest["roundHashes"]["1"]
    assert len(metadata["effectiveMode"]["overrideSha256"]) == 64
    assert manifest["mapInfo"]["catalogCandidates"][0]["source"] == "pkt"
    assert len(manifest["forcedOptionsSha256"]) == 64
    result = json.loads((output / "results.jsonl").read_bytes())
    assert result["ranked"] is False and result["faults"] is None, result
    assert result["status"] == "timeout" and result["frames"] == [FRAMES] * 2
    assert result["waypoints"] == {"p1": 0, "p2": 1}
    assert result["bots"][f"p{start+1}"] == "Moon"
    assert metadata["effectiveMode"]["crates"] is False
    assert result["botWorkers"] == [["wasmtime-appcontainer", "cpp-appcontainer"],
                                    ["cpp-appcontainer", "wasmtime-appcontainer"]][start]
    assert expected in result["seenUnitTypes"][start]
    moves = result["ordersByKind"][start]
    assert moves.get("produce", 0) > 0
    assert moves.get("move", 0) + moves.get("march", 0) >= 1
    assert result["movementSeen"][start], (mode, start, moves)
    with (output / result["traceFiles"][0]).open(encoding="utf-8") as stream:
        assert json.loads(next(stream))["bot"]["sha256"] == digest
        revision = 0
        known = {}
        prerequisites = set()
        for line in stream:
            row = json.loads(line)
            if row["type"] != "step":
                continue
            info = row["observation"].get("matchInfo")
            expected_parts = (row["observationBytes"] + 2047) // 2048
            if info and expected_parts > 1:
                assert row["observationParts"] == expected_parts
            else:
                assert "observationParts" not in row
            if info:
                assert info.get("baseRevision") == (revision or None)
                revision += 1
                assert info["revision"] == revision and info["effectiveFrame"] == row["frame"]
                assert set(info["map"]) == {"name", "width", "height", "theater", "coordinates"}
                assert info["map"]["name"] == map_name
                assert info["mode"]["id"] == mode
                prerequisites = set(info["stockPrerequisitesMet"])
                for rule in info["typeRules"]:
                    assert rule["code"] not in known
                    known[rule["code"]] = rule
            if row["frame"] == FRAMES // 2:
                assert revision > 1
                snapshots[output] = dict(seat=start, effectiveFrame=row["frame"], ruleUpdates=revision,
                                         typeRules=list(known.values()), stockPrerequisitesMet=sorted(prerequisites))
            if row["frame"] == 0:
                assert not prerequisites
                assert known["MTNK"]["access"] == ("banned" if mode == "navalwar" else "allowed")
                assert known["MTNK"]["factories"] == ["vehicle"] and known["E1"]["factories"] == ["infantry"]
                assert known["DEST"]["factories"] == ["naval"] and "naval" in known["DEST"]["capabilities"]
                if mode == "meatgrind":
                    assert known["ORCA"]["access"] == "banned"
                assert known["ADOG"]["startingUnit"] == (mode == "duel")
            assert all(item["status"] == "admitted" for item in row["outcomes"] or [])
        assert expected in prerequisites and "MTNK" not in prerequisites
        assert revision > 1 and known["GAPOWR"]["price"] > 0
    return dict(mode=manifest["selectedMode"]["id"], mapSha256=manifest["mapSha256"],
                rulesHash=metadata["rulesHash"], effectiveMode=metadata["effectiveMode"],
                forcedOptionsSha256=manifest["forcedOptionsSha256"], seed=result["seed"],
                engine=manifest["veraSubtreeCommit"], hostVersion=manifest["hostVersion"],
                bots=manifest["bots"], timing=manifest["timing"], trained=expected,
                run=dict(moonSeat=start + 1, moonWaypoint=start, status=result["status"],
                         stateHash=result["stateHash"], frames=FRAMES, workers=result["botWorkers"],
                         movementSeen=result["movementSeen"][start], trainedTypes=result["seenUnitTypes"][start],
                         orders=result["ordersByKind"], peakCommitBytes=result["peakCommitBytes"]))


def check_variants(work, arena, host, game, cpp, local):
    # Optional local community maps, pinned by MapCatalog. Both have the same
    # geometry but distinct sources and defaults.
    hashes = set()
    for alias, count, redeploy in [("plot", 2, True), ("plot-ore", 4, False)]:
        output = work / alias
        config = work / "config.json"
        config.write_text(json.dumps(dict(
            map=alias, rules="full", gameMode="yr:battle", unitCount=0,
            scenarioSeed=498121141, maxFrames=64, intervalFrames=16, botMs=600, repeats=2,
            bots=dict(Moon=dict(kind="wasm", path=local.name), Cpp=dict(kind="cpp", path=str(cpp))),
            players=count, fill="Cpp", lineup=[dict(bot="Moon", side=0), dict(bot="Cpp", side=3)],
            fixedAi=[dict(slot=count + 1, side=4, team=1, difficulty="easy")])), encoding="utf-8")
        result = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                 "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "own",
                                 "--trace-bot", "Moon"], timeout=120, cwd=ROOT)
        assert result.returncode == 2
        manifest = json.loads((output / "manifest.json").read_bytes())
        hashes.add(manifest["mapSha256"])
        assert manifest["fixedAi"][0]["waypoint"] == count
        assert {s["bot"] for s in json.loads((output / "standings.json").read_bytes())} == {"Moon", "Cpp"}
        rounds = list(map(json.loads, (output / "results.jsonl").read_bytes().splitlines()))
        assert len(rounds) == 2 and rounds[0]["waypoints"]["p1"] != rounds[1]["waypoints"]["p1"]
        for row in rounds:
            assert row["status"] == "timeout" and row["ranked"] is False
            assert row["waypoints"][f"p{count + 1}"] == count
            assert row["nativeAiProof"]["nonPassiveHouses"] == count + 1
            assert row["nativeAiProof"]["difficulty"] == "easy"
            with (output / row["traceFiles"][0]).open(encoding="utf-8") as stream:
                next(stream)
                opening = json.loads(next(stream))["observation"]["matchInfo"]
            assert opening["competitorSeats"] == count
            assert opening["map"]["name"] == ("YiKuaiDiOre.yrm" if alias == "plot-ore" else "YiKuaiDi.yrm")
            assert not any(x in json.dumps(opening).lower() for x in (manifest["mapSha256"], "plot"))
            assert opening["currentOptions"]["mcvRedeploy"] is redeploy
            yield output / f"replays/round-{row['id']}.json", row["stateHash"], 64
    assert len(hashes) == 2


def run(arena, host, game, cpp, module, variants, report_path):
    evidence = []
    data = module.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    print("opening", digest, flush=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        local = work / "opening.wasm"
        local.write_bytes(data)
        replays = []
        snapshots = {}
        if variants:
            replays.extend(check_variants(work, arena, host, game, cpp, local))
        modes = [] if variants else [
            ("XMP02T2.MAP", "battle", "E1"), ("XMP02T2.MAP", "duel", "ADOG"),
            ("XMP02T2.MAP", "navalwar", "GGI"), ("XMP02T2.MAP", "meatgrind", "E1"),
            ("XMP10S4.MAP", "battle", "E1"), ("XMP10S4.MAP", "navalwar", "GGI")]
        for filename, mode, expected in modes:
            for start in [0, 1]:
                output = work / f"{filename}-{mode}-{start}"
                config = work / "config.json"
                lineup = [dict(bot="Moon", side=0, waypoint=start),
                          dict(bot="Cpp", side=3, waypoint=1-start)]
                if start:
                    lineup.reverse()
                config.write_text(json.dumps(dict(
                    map=filename, rules="full", gameMode=f"yr:{mode}", unitCount=0,
                    scenarioSeed=498121141, maxFrames=FRAMES, intervalFrames=16, botMs=600, repeats=1,
                    bots=dict(Moon=dict(kind="wasm", path=local.name), Cpp=dict(kind="cpp", path=str(cpp))),
                    lineup=lineup)), encoding="utf-8")
                run_result = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "own",
                                "--trace-bot", "Moon"], timeout=120, cwd=ROOT)
                # The CLI returns 2 for the intentional frame cap.
                assert run_result.returncode == 2
                row = check_output(output, mode, expected, digest, start, snapshots, filename)
                assert output in snapshots
                state = row["run"]["stateHash"]
                trial = row.pop("run")
                if start == 0:
                    evidence.append(dict(context=row, runs=[trial]))
                else:
                    assert row == evidence[-1]["context"], "conditions changed between seats"
                    evidence[-1]["runs"].append(trial)
                replays.append((output / "replays/round-1.json", state, FRAMES))
                print(filename, mode, start, expected, state, flush=True)
        local.unlink()
        for replay, state, frames in replays:
            assert not list(work.rglob("*.wasm"))
            args = [host, "verify", "--replay", replay, "--ra2-dir", game]
            output = replay.parents[1]
            engine = output / "engine" / replay.name
            target = snapshots.get(output)
            args.extend(["--config", engine])
            seek = f"{target['seat']},{target['effectiveFrame']}" if target else "0,32"
            report = subprocess.check_output([*args, "--rules-at", seek], cwd=work, timeout=120, text=True)
            manifest = json.loads((output / "manifest.json").read_bytes())
            metadata = manifest["roundHashes"][replay.stem.removeprefix("round-")]
            check_layer(host, game, work, engine, replay, manifest, metadata["effectiveMode"],
                        not variants and replay == replays[0][0])
            stock = json.loads(report.split("verified stock ")[1].splitlines()[0])
            assert stock == dict(status="timeout", winners=[], mapSha256=manifest["mapSha256"],
                                 rulesHash=metadata["rulesHash"])
            if variants:
                config = json.loads(engine.read_bytes())
                native = len(config["seats"]) - 1
                bad = subprocess.run([*args, "--rules-at", f"{native},0"], cwd=work,
                                     capture_output=True, timeout=60)
                assert bad.returncode and b"invalid rule perspective" in bad.stderr
                for field, value in (("difficulty", "hard"), ("team", 0), ("nativeAi", False)):
                    changed = json.loads(engine.read_bytes())
                    changed["seats"][native][field] = value
                    config_copy = work / "changed.json"
                    config_copy.write_text(json.dumps(changed), encoding="utf-8")
                    bad = subprocess.run([*args[:-1], config_copy], cwd=work, capture_output=True, timeout=60)
                    assert bad.returncode and b"verified stock " not in bad.stdout, field
                line = next(line for line in report.splitlines() if line.startswith("verified rules "))
                snapshot = json.loads(line.removeprefix("verified rules "))
                assert snapshot["seat"] == 0 and snapshot["effectiveFrame"] == 32
                report = report.replace(line, "restored public rules with fixed AI")
            if target:
                line = next(line for line in report.splitlines() if line.startswith("verified rules "))
                restored = json.loads(line.removeprefix("verified rules "))
                restored["typeRules"] = [{k: v for k, v in row.items() if v is not None}
                                         for row in restored["typeRules"]]
                assert restored == target, (output, restored["ruleUpdates"], target["ruleUpdates"])
                report = report.replace(line, "restored public rules at midpoint")
            assert f"verified hashes={frames} final_tick={frames} hash={state}" in report, report
            print(report.strip(), flush=True)
        if report_path:
            summary = dict(version=2, suite="mixed-opening", ranked=False, terminalVerified=False,
                           moduleSha256=digest, hostSha256=hashlib.sha256(host.read_bytes()).hexdigest(),
                           replayVerifiedWithoutModule=True, cases=evidence)
            with report_path.open("x", encoding="utf-8") as stream:
                json.dump(summary, stream, indent=2)
                stream.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arena", "host", "game", "cpp", "module"):
        parser.add_argument("--" + arg, required=True, type=Path)
    parser.add_argument("--variants", action="store_true", help="run the fixed AI suite on local plot and plot-ore maps")
    parser.add_argument("--report", type=Path, help="new JSON file for paired opening and replay evidence")
    args = vars(parser.parse_args())
    path = args.pop("report")
    if path and (args["variants"] or path.exists() or not path.parent.is_dir() or not __debug__):
        parser.error("--report requires a new path, assertions enabled and the stock suite")
    variants = args.pop("variants")
    run(variants=variants, report_path=path, **{k: v.resolve() for k, v in args.items()})
