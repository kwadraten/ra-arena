"""Windows unranked terminal checks. Supply the staged tests/wasm/sell-cpp fixture."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from check_worker import ROOT, CASES


def check_viewer(viewer, game, replay, ticks, hz):
    # Cross the old local GameExit timer in both directions.
    frames = [256, 16, 128, 256]
    commands = [dict(cmd="open", replay=str(replay))]
    commands.extend(dict(cmd="seek", frame=f) for f in frames)
    commands.extend([
        dict(cmd="seek", frame=16),
        dict(cmd="view", player=2),
        dict(cmd="render", format="raw", path="seat.bgra"),
        dict(cmd="view", player="observer"),
        dict(cmd="render", format="raw", path="observer.bgra"),
        dict(cmd="play", fps=hz, until_frame=19, out="clip.bgra"),
        dict(cmd="quit"),
    ])
    script = "".join(json.dumps(command | dict(id=i)) + "\n" for i, command in enumerate(commands))
    proc = subprocess.run([viewer, "--arena-control", "stdin", "--offscreen", "--resolution", "1280x720",
                           "--ra2-dir", game], input=script.encode(), cwd=replay.parent,
                          capture_output=True, timeout=180)
    replies = list(map(json.loads, proc.stdout.splitlines()))
    assert proc.returncode == 0 and len(replies) == len(commands), (replies, proc.stderr[-500:])
    for i, reply in enumerate(replies):
        assert reply["id"] == i and reply["ok"], reply
    for frame, reply in zip(frames, replies[1:1 + len(frames)], strict=True):
        status = reply["result"]
        assert status["state_hash"] == status["recorded_hash"] == f"{ticks[frame-1]['state_hash']:016x}"
    for reply in (replies[-7], replies[-6], replies[-4]):
        assert reply["result"]["state_hash"] == f"{ticks[15]['state_hash']:016x}", reply
    clip = replies[-2]["result"]
    assert clip["frames_written"] == 3 and clip["end"]["state_hash"] == f"{ticks[18]['state_hash']:016x}"
    size = 1280 * 720 * 4
    seat, observer, video = [(replay.parent / f"{stem}.bgra").read_bytes()
                             for stem in ("seat", "observer", "clip")]
    assert len(seat) == len(observer) == size and seat != observer
    assert len(video) == 3 * size and video[:size] == observer
    print("Viewer verified", frames, "seat and observer views, three video frames", flush=True)


def run(arena, host, game, cpp, viewer):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        idle = work / "idle.wasm"
        idle.write_bytes(CASES["idle"][0])
        config = work / "config.json"
        room = dict(map="XMP02T2.MAP", rules="full", gameMode="yr:battle", unitCount=0,
                    shortGame=True, mcvRedeploy=False, scenarioSeed=498121141, maxFrames=512,
                    intervalFrames=16, botMs=600, repeats=1,
                    bots=dict(Sell=dict(kind="cpp", path=str(cpp)), Idle=dict(kind="wasm", path=idle.name)),
                    lineup=[dict(bot="Sell", side=0, team=0, waypoint=0),
                            dict(bot="Idle", side=0, team=1, waypoint=1)])
        cases = []

        def play(label, winners, reason=None, expected_frame=None, **changes):
            config.write_text(json.dumps(room | changes), encoding="utf-8")
            output = work / label
            proc = subprocess.run([arena, "run", "--config", config, "--out", output, "--game", game,
                                   "--vera-host", host, "--bot-wall-ms", "4000", "--trace", "none"],
                                  cwd=ROOT, timeout=90)
            result = json.loads((output / "results.jsonl").read_bytes())
            frame = result["gameTimeFrames"]
            seats = result.get("winners") or ([result["winner"]] if result["winner"] else [])
            print(label, frame, seats, result.get("decision"), result["reason"], flush=True)
            assert proc.returncode == 0 and result["status"] == "finished" and not result["ranked"]
            assert seats == winners
            if reason:
                team = None if not seats else int(seats[0] == "p2")
                expected = dict(frame=frame, stage=1, winningTeam=team, reason=reason)
                assert result["decision"] == expected
                assert frame == (expected_frame or changes["defense"]["deadlineFrame"])
            if "fixedAi" in room:
                standings = json.loads((output / "standings.json").read_bytes())
                assert {r["bot"] for r in standings} == {"Idle", "Sell"}
                score = next(r for r in standings if r["bot"] == "Idle")
                assert (score["wins"], score["losses"], score["points"]) == (2, 0, 6)
                assert result["nativeAiProof"]["difficulty"] == "easy"
            manifest = json.loads((output / "manifest.json").read_bytes())
            assert manifest["veraVersion"] == "0.5.0" and manifest["veraPatch"] == "arena-3"
            assert manifest["veraSubtreeCommit"] == "f13dd5b215f15ef6f887d689600f1a4b94aff509"
            assert manifest["veraReplayVersion"] == 7 and manifest["veraStartupVersion"] == 6
            assert "VR1 v6" in manifest["hostVersion"]
            cases.append((output, result, winners))
            return result, dict(version=1, mapSha256=manifest["mapSha256"],
                                rulesHash=manifest["roundHashes"]["1"]["rulesHash"], team=0)

        baseline, policy = play("stock", ["p2"])
        end = baseline["gameTimeFrames"]
        play("early", ["p1"], "held_until_deadline", defense=policy | dict(deadlineFrame=end-1))
        play("exact", ["p2"], "defenders_lost", defense=policy | dict(deadlineFrame=end))
        play("stage", ["p2"], "defenders_lost", defense=policy | dict(version=2, deadlineFrame=end,
             stages=[dict(untilFrame=end, require="any", goals=[dict(kind="hold")])]))
        play("both", [], "mutual_loss", defense=policy | dict(deadlineFrame=end),
             lineup=[room["lineup"][0], room["lineup"][1] | dict(bot="Sell")])

        # Only the fixed Soviet AI deploys a yard. Exclude its yard from
        # Short Game survival on a private, temporary copy of the map.
        local = work / "NATIVE.MAP"
        subprocess.run([host, "retail-map", "--name", "XMP10S4.MAP", "--out", local,
                        "--ra2-dir", game], check=True, timeout=30, capture_output=True)
        with local.open("ab") as stream:
            stream.write(b"\r\n[NACNST]\r\nInsignificant=yes\r\nDontScore=yes\r\n")
        room.update(map=str(local), lineup=[seat | dict(bot="Idle", team=0) for seat in room["lineup"]],
                    fixedAi=[dict(slot=3, side=6, team=1, difficulty="easy")])
        fixed, policy = play("native", ["p1", "p2"])
        assert fixed["gameTimeFrames"] < 100
        # Swap the objective owner to prove the AI is actually out at that
        # frame, independently of the delayed survival check.
        play("native-defender", ["p1", "p2"], "defenders_lost", expected_frame=fixed["gameTimeFrames"],
             defense=policy | dict(team=1, deadlineFrame=256))
        play("wait", ["p1", "p2"], "held_until_deadline", defense=policy | dict(deadlineFrame=256))
        idle.unlink()
        for output, result, winners in cases:
            replay = output / "replays/round-1.json"
            data = json.loads(replay.read_bytes())
            frame = result["gameTimeFrames"]
            defense = result.get("decision")
            ticks = data["ticks"]
            assert len(ticks) == frame + int(not defense)
            assert ticks[-1]["tick"] == frame and bool(ticks[-1].get("arena_score_tail")) == (not defense)
            assert bool(data["startup"].get("arena_defense")) == bool(defense)
            verify = [host, "verify", "--ra2-dir", game, "--config", output / "engine/round-1.json", "--replay"]
            report = subprocess.check_output([*verify, replay], cwd=work, text=True, timeout=60)
            assert f"verified hashes={len(ticks)} final_tick={frame} hash={result['stateHash']}" in report
            if defense:
                assert json.loads(report.split("verified defense ")[1].splitlines()[0]) == defense
            else:
                stock = json.loads(report.split("verified stock ")[1].splitlines()[0])
                assert stock["status"] == "finished" and stock["winners"] == winners

            def reject(changed):
                bad = work / "changed.json"
                bad.write_text(json.dumps(changed), encoding="utf-8")
                proc = subprocess.run([*verify, bad], capture_output=True, cwd=work, timeout=60)
                assert proc.returncode and b"verified " not in proc.stdout

            if defense:
                stripped = work / "stripped.json"
                stripped.write_text(json.dumps({k: v for k, v in data.items() if k != "arena_defense"}),
                                    encoding="utf-8")
                plain = [host, "verify", "--ra2-dir", game, "--replay"]
                proc = subprocess.run([*plain, stripped], cwd=work, capture_output=True, timeout=60)
                assert proc.returncode and b"missing Arena defense proof" in proc.stderr
                if output.name == "wait":
                    if viewer:
                        check_viewer(viewer, game, replay, ticks, data["header"]["tick_hz"])
                    assert subprocess.check_output([*plain, replay], cwd=work, text=True, timeout=60) == report
                reject(data | dict(arena_engine=data["arena_engine"].replace("arena-3", "arena-2")))
                reject(data | dict(startup=data["startup"] | dict(arena_defense=False)))
                reject(data | dict(ticks=ticks + [ticks[-1]]))
            else:
                reject(data | dict(ticks=ticks[:-1]))
                reject(data | dict(ticks=ticks[:-2] + [ticks[-1]]))
            print("Verified terminal and rejected altered timeline", output.name, flush=True)



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game", "cpp"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--viewer", type=Path, help="also check offscreen playback and backward seeks")
    run(**{k: v.resolve() if v else None for k, v in vars(parser.parse_args()).items()})
