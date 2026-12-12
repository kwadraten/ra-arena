"""Compare negotiated rule parts with legacy packets and Arena's public projection.
Use a private temporary copy of the organizer's own retail map. No assets are committed.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from check_worker import ROOT, CASES


def run(arena, host, game, cpp=None):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        local = work / "LARGE.MAP"
        subprocess.run([host, "retail-map", "--name", "XMP02T2.MAP", "--out", local,
                        "--ra2-dir", game], check=True, timeout=30, capture_output=True)
        # Inflate the public projection with repeated, already public group labels.
        with local.open("ab") as stream:
            for code in ("MTNK", "LTNK", "E1", "GGI", "E2"):
                stream.write((f"\r\n[{code}]\r\nPrerequisite=" + ",".join(["POWER"] * 32) + "\r\n").encode())
        room = dict(map=str(local), rules="full", unitCount=0, maxFrames=32, intervalFrames=16)
        config = work / "room.json"
        seats = [dict(name=name, country=i, startWaypoint=i, color=i) for i, name in enumerate(("First", "Second"))]
        packets = {}
        for chunks in (False, True):
            config.write_text(json.dumps(room | dict(seed=12648430, stockMode=1, seats=seats, ruleChunks=chunks)),
                              encoding="utf-8")
            output = subprocess.check_output([host, "run", "--config", config, "--replay-out",
                                              work / f"trial-{chunks}.json", "--ra2-dir", game,
                                              "--controller", "stdio"], input=b"WAIT 0\nWAIT 1\n"*2, timeout=60)
            lines = iter(line for line in output.splitlines() if line.startswith(b"RULE"))
            for seat in (0, 1):
                header = next(lines)
                if not chunks:
                    tag, index, packets[seat] = header.split(b" ", 2)
                    assert tag == b"RULES" and int(index) == seat
                    continue
                tag, index, length, count, digest = header.split()
                assert tag == b"RULESET" and int(index) == seat and 2 <= int(count) <= 128
                body = bytearray()
                for n in range(int(count)):
                    part, owner, ordinal, payload = next(lines).split()
                    assert (part, int(owner), int(ordinal)) == (b"RULEPART", seat, n)
                    body.extend(bytes.fromhex(payload.decode()))
                assert len(body) == int(length) and body == packets[seat]
                assert hashlib.sha256(body).hexdigest() == digest.decode()
            assert not list(lines)

        (work / "idle.wasm").write_bytes(CASES["idle"][0])
        output = work / "round"
        bots = {s["name"]: dict(kind="wasm", path="idle.wasm") for s in seats}
        lineup = [dict(bot=s["name"], side=i, waypoint=i) for i, s in enumerate(seats)]
        config.write_text(json.dumps(room | dict(gameMode="yr:battle", scenarioSeed=12648430,
                                                  bots=bots, lineup=lineup)), encoding="utf-8")
        result = subprocess.run([arena, "run", "--config", config, "--game", game, "--vera-host", host,
                                 "--out", output, "--trace", "own", "--trace-bot", "First"],
                                cwd=ROOT, timeout=90, capture_output=True)
        assert result.returncode == 2, result.stderr
        assert json.loads((output / "manifest.json").read_bytes())["ruleChunks"]
        row = json.loads((output / "results.jsonl").read_bytes())
        assert row["status"] == "timeout" and not row["faults"], row
        steps = [json.loads(line) for line in (output / row["traceFiles"][0]).read_bytes().splitlines()[1:3]]
        assert steps[0]["observationParts"] == (steps[0]["observationBytes"] + 2047) // 2048 > 1
        assert "observationParts" not in steps[1] and "matchInfo" not in steps[1]["observation"]
        opening = steps[0]["observation"]
        projected = opening["matchInfo"]["typeRules"]
        expected = json.loads(packets[0])["types"]
        assert projected == [{k: v for k, v in record.items() if v is not None} for record in expected]
        print("Both seats reassembled exactly and Arena projected", len(projected), "public types")
        if cpp:
            bots["First"] = dict(kind="cpp", path=str(cpp))
            config.write_text(json.dumps(room | dict(gameMode="yr:battle", scenarioSeed=12648430,
                                                      bots=bots, lineup=lineup)), encoding="utf-8")
            output = work / "cpp"
            proc = subprocess.run([arena, "run", "--config", config, "--game", game, "--vera-host", host,
                                   "--out", output, "--trace", "own", "--trace-bot", "First"],
                                  cwd=ROOT, timeout=90, capture_output=True)
            assert proc.returncode == 2, proc.stderr
            row = json.loads((output / "results.jsonl").read_bytes())
            assert row["status"] == "timeout" and not row["faults"], row
            first = json.loads((output / row["traceFiles"][0]).read_bytes().splitlines()[1])
            assert first["observationParts"] == steps[0]["observationParts"]
            assert first["observation"] == opening
            print("C++ and Wasm received identical opening observations in", first["observationParts"], "parts")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("arena", "host", "game"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--cpp", type=Path, help="staged tests/wasm/sell-cpp with match_chunks enabled")
    run(**{key: value.resolve() if value else None for key, value in vars(parser.parse_args()).items()})
