"""Unranked two-team deadline and stage verification. Same local inputs as check_modes.py."""
import argparse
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
            return output, result

        baseline, _ = play("baseline", "timeout")
        manifest = json.loads((baseline / "manifest.json").read_bytes())
        policy = dict(version=1, mapSha256=manifest["mapSha256"],
                      rulesHash=manifest["roundHashes"]["1"]["rulesHash"], team=0, deadlineFrame=48)
        room["defense"] = dict(policy, rulesHash="0"*16)
        invalid, _ = play("wrong-rules", "invalid")
        assert not (invalid / "replays/round-1.json").exists()
        cases = []
        for label, defense in [("hold", policy), ("stages", dict(policy, phaseFrame=48, deadlineFrame=96)),
                               ("attacker", dict(policy, team=1))]:
            room["defense"] = defense
            output, result = play(label, "finished")
            expected = dict(frame=defense["deadlineFrame"], stage=2 if label == "stages" else 1,
                            winningTeam=defense["team"], reason="held_until_deadline")
            assert result["decision"] == expected and result["winner"] == f"p{1+defense['team']}"
            updates = {}
            for line in (output / result["traceFiles"][0]).read_bytes().splitlines():
                info = json.loads(line).get("observation", {}).get("matchInfo")
                if info:
                    assert info["role"] == ("attacker" if label == "attacker" else "defender")
                    assert "mapSha256" not in info and "rulesHash" not in info
                    updates[info["effectiveFrame"]] = info["objectives"][0]
            assert updates[0]["deadlineFrame"] == 48
            if label == "stages":
                assert updates[0]["kind"] == "phase_transition"
                assert updates[48]["kind"] == "hold" and updates[48]["deadlineFrame"] == 96
            else:
                assert updates[0]["kind"] == ("hold" if label == "hold" else "eliminate")
            cases.append((output / "replays/round-1.json", expected, result["stateHash"]))

        local.unlink()
        for replay, expected, state in cases:
            verify = [host, "verify", "--ra2-dir", game, "--config",
                      replay.parents[1] / "engine/round-1.json", "--replay"]
            report = subprocess.check_output([*verify, replay], text=True, cwd=work, timeout=60)
            assert json.loads(report.split("verified defense ")[1].splitlines()[0]) == expected
            assert f"final_tick={expected['frame']} hash={state}" in report
            data = json.loads(replay.read_bytes())
            data["arena_defense"]["decision"]["winningTeam"] ^= 1
            altered = work / "altered.json"
            altered.write_text(json.dumps(data), encoding="utf-8")
            bad = subprocess.run([*verify, altered], capture_output=True, cwd=work, timeout=60)
            assert bad.returncode and b"defense result does not match playback" in bad.stderr, bad.stderr
            del data["arena_defense"]
            altered.write_text(json.dumps(data), encoding="utf-8")
            bad = subprocess.run([*verify, altered], capture_output=True, cwd=work, timeout=60)
            assert bad.returncode and b"expected defense policy" in bad.stderr, bad.stderr
            print("Verified decision and rejected altered winner", expected, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arena", "host", "game", "cpp", "module"):
        parser.add_argument("--" + arg, required=True, type=Path)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
