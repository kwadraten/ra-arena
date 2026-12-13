"""Windows local assets only. Verify WASM blind drops, redeployment and replay."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from check_worker import CASES, ROOT


def run(arena, host, game, toolchain):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        spec = json.loads(subprocess.check_output([
            sys.executable, ROOT / "tools/stage-moonbit.py", "--toolchain", toolchain,
            "--source", Path(__file__).with_name("grants.mbt"), "--out", work / "module"
        ], timeout=180))
        (work / "idle.wasm").write_bytes(CASES["idle"][0])
        fixture = work / "grants.map"
        subprocess.run([host, "retail-map", "--name", "XMP02T2.MAP", "--out", fixture,
                        "--ra2-dir", game], check=True, timeout=30)
        with fixture.open("ab") as f:
            f.write(b"\r\n[GACNST]\r\nSuperWeapon=AmericanParaDropSpecial\r\n"
                    b"[AmericanParaDropSpecial]\r\nRechargeTime=0.05\r\n")
        for enabled in (False, True):
            output = work / str(enabled)
            room = dict(map=str(fixture), gameMode="yr:battle", rules="full", unitCount=0,
                        superweapons=False, mcvRedeploy=enabled, fogOfWar=True, maxFrames=512,
                        intervalFrames=16, scenarioSeed=498121141, botMs=600, repeats=1,
                        bots=dict(Probe=spec, Idle=dict(kind="wasm", path="idle.wasm")),
                        lineup=[dict(bot=name, side=0, waypoint=i) for i, name in enumerate(("Probe", "Idle"))])
            config = work / "room.json"
            config.write_text(json.dumps(room), encoding="utf-8")
            p = subprocess.run([arena, "run", "--config", config, "--game", game, "--out", output,
                                "--vera-host", host, "--trace", "own", "--trace-bot", "Probe",
                                "--bot-wall-ms", "4000"], timeout=120)
            assert p.returncode == 2, p.returncode
            row = json.loads((output / "results.jsonl").read_bytes())
            assert row["status"] == "timeout" and not row["faults"] and not row["ranked"], row
            steps = [json.loads(line) for line in (output / row["traceFiles"][0]).read_bytes().splitlines()]
            orders = [o for step in steps for o in step.get("outcomes", [])]
            assert all(o["status"] == "admitted" for o in orders), orders
            assert any(o["id"].endswith(":superweapon:AmericanParaDropSpecial:71:118") for o in orders), orders
            assert sum(o["kind"] == "undeploy" for o in orders) == int(enabled), orders
            replay = subprocess.check_output([host, "verify", "--ra2-dir", game, "--config",
                                              output / "engine/round-1.json", "--replay",
                                              output / "replays/round-1.json"], text=True, timeout=60)
            assert f"final_tick=512 hash={row['stateHash']}" in replay, replay
            print("verified", enabled, row["ordersByKind"][0], row["stateHash"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("arena", "host", "game", "toolchain"):
        parser.add_argument("--" + field, type=Path, required=True)
    run(**{k: v.resolve() for k, v in vars(parser.parse_args()).items()})
