"""Isolated Windows mixed season. Supply the staged tests/wasm/sell-cpp fixture."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(elo, arena, host, game, cpp, toolchain, mode):
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        work = Path(tmp)
        # A legacy service may ignore unknown switches and start its default scheduler.
        # Older builds recognize --self-test. Mixed builds reject this malformed invocation first.
        probe = subprocess.run([elo, "--mixed-config", "--self-test"], cwd=work, capture_output=True, timeout=10)
        if not probe.returncode or b"Usage: --mixed-config" not in probe.stderr:
            raise RuntimeError("Build EloService with mixed season support before running this suite")
        package = work / "moon"
        stage = [sys.executable, ROOT / "tools/stage-moonbit.py", "--toolchain", toolchain,
                 "--source", ROOT / "examples/moonbit-sdk/opening/bot.mbt", "--out", package]
        moon = json.loads(subprocess.check_output(stage, cwd=ROOT, timeout=180).splitlines()[-1])
        filename = "XMP10S4.MAP" if mode == "navalwar" else "XMP02T2.MAP"
        room = dict(map=filename, rules="full", gameMode="yr:" + mode, unitCount=0,
                    scenarioSeed=498121141, maxFrames=1024, intervalFrames=16, repeats=1,
                    mcvRedeploy=False, bots=dict(Moon=moon, Cpp=dict(kind="cpp", path=str(cpp))),
                    lineup=[dict(bot="Moon", side=0, waypoint=0), dict(bot="Cpp", side=0, waypoint=1)])
        match = work / "match.json"
        match.write_text(json.dumps(room), encoding="utf-8")
        basic = [arena, "run", "--config", match, "--game", game, "--vera-host", host,
                 "--bot-wall-ms", "8000", "--trace", "none"]
        base = work / "baseline"
        subprocess.run([*basic, "--out", base], check=True, cwd=ROOT, timeout=90)
        m = json.loads((base / "manifest.json").read_bytes())
        assert not m["ranked"]
        assert m["timing"]["botCpuMs"] == 800 and m["timing"]["botCpuBankSeconds"] == 30
        assert m["timing"]["botCpuPeakMs"] == 4000
        config = work / "policy.json"
        subprocess.run([sys.executable, ROOT / "tools/mixed-policy.py", "--baseline", base / "manifest.json",
                        "--arena", arena, "--host", host, "--game", game, "--entrant", "Moon", "0", package,
                        "--entrant", "Cpp", "0", cpp, "--out", config], check=True, cwd=ROOT, timeout=30)
        original = config.read_bytes()
        policy = json.loads(original)
        assert policy["rulesHash"] == m["roundHashes"]["1"]["rulesHash"]
        cmd = [elo, "--mixed-config", config, "--out"]
        qualification = work / "trial/qualification.json"
        for label, flags in [("trial", []), ("rated", ["--ranked-mixed", qualification])]:
            root = work / label
            subprocess.run([*cmd, root, *flags], check=True, timeout=150, cwd=work)
            report = json.loads((root / "season.json").read_bytes())
            ranked = label == "rated"
            assert report["ranked"] == ranked and report["policySha256"] == digest(config)
            left, right = report["results"]
            assert left["seed"] == right["seed"] and left["bots"] == right["bots"][::-1]
            assert all(r["winner"] == "Moon" and r["status"] == "finished" for r in (left, right))
            assert (root / "qualification.json").exists() != ranked
            table_path = root / "qualification-table.json"
            assert table_path.exists() != ranked
            if ranked:
                assert report["qualificationSha256"] == digest(qualification)
                a, b = report["standings"]
                assert a["bot"] == "Moon" and a["wins"] == b["losses"] == 2 and a["elo"] > 1500 > b["elo"]
            else:
                assert not report["standings"]
                table = json.loads(table_path.read_bytes())
                assert table["format"] == "paired" and table["policySha256"] == digest(config)
                for key in ("gameMode", "mapSha256", "rulesHash", "forcedOptionsSha256"):
                    assert table[key] == policy[key]
                assert len(table["rows"]) == 4
                for row in table["rows"]:
                    leg, = row["rounds"]
                    bot, = row["bots"]
                    assert report["results"][leg - 1]["bots"][int(row["role"][1]) - 1] == bot
                    assert row["wins"] == (bot == "Moon") and row["losses"] == (bot != "Moon")
                    assert row["draws"] == row["timeouts"] == 0
        print("Isolated mixed qualification and ranked pair passed", mode, policy["rulesHash"], flush=True)
        trial = work / "trial"
        first = trial / "match-0001"
        engine = first / "run/engine/round-1.json"
        replay = first / "run/replays/round-1.json"
        verify = [host, "verify", "--ra2-dir", game, "--replay", replay, "--config"]
        altered = json.loads(engine.read_bytes())
        altered["seats"][0]["name"] = "Swapped"
        wrong = work / "wrong.json"
        wrong.write_text(json.dumps(altered), encoding="utf-8")
        mismatch = subprocess.run([*verify, wrong], capture_output=True, timeout=60)
        assert mismatch.returncode and b"expected room or seats" in mismatch.stderr, mismatch.stderr

        def reject(tag, args, reason):
            output = work / tag
            failed = subprocess.run([*args, "--out", output], cwd=work, capture_output=True, timeout=90)
            assert failed.returncode and reason.encode() in failed.stderr, (tag, failed.stderr)
            assert not (output / "qualification.json").exists()
            assert not (output / "qualification-table.json").exists()
            if tag == "short":
                audit = json.loads((output / "season.json").read_bytes())
                assert not audit["ranked"] and not audit["standings"]
                assert [r["status"] for r in audit["results"]] == ["timeout", "timeout"]
            else:
                assert not (output / "season.json").exists()
            assert not (output / "results.jsonl").exists() or not (output / "results.jsonl").stat().st_size

        pinned = [arena, "run", "--config", first / "match.json", "--game", game, "--vera-host", host,
                  "--bot-wall-ms", "8000", "--trace", "none", "--mixed-policy", config]
        for flag in ("--allow-exe-bots", "--allow-unsandboxed-cpp", "--no-cpu-limit", "--ranked-cpp"):
            reject(flag[2:], [*pinned, flag], "Mixed matches require")
        args = json.loads((first / "match.json").read_bytes())
        for name, changes in [("trust", dict(trustedBots=True)), ("cpu", dict(botMs=200)),
                              ("memory", dict(workerMemoryMb=512)), ("no-pin", {})]:
            if name == "no-pin":
                del args["bots"]["Moon"]["receiptSha256"]
            match.write_text(json.dumps(args | changes), encoding="utf-8")
            reject(name, [*basic, "--mixed-policy", config], "Mixed")
        for tag, patch, reason in [
                ("external", dict(kind="exe"), "Invalid mixed entrant"),
                ("build-pin", dict(receiptSha256="0"*64), "Mixed build or receipt changed")]:
            entrants = [item | patch if item["kind"] == "wasm" else item for item in policy["entrants"]]
            config.write_text(json.dumps(policy | dict(entrants=entrants)), encoding="utf-8")
            reject(tag, cmd[:-1], reason)
        config.write_text(json.dumps(policy | dict(maxFrames=30)), encoding="utf-8")
        reject("short", cmd[:-1], "requires a verified cross-language terminal")
        for key, reason in [("forcedOptionsSha256", "forced room options"), ("workerSha256", "prepared artifact"),
                            ("rulesHash", "Mixed rules differ"), ("mapSha256", "Mixed map")]:
            config.write_text(json.dumps(policy | {key: "0"*len(policy[key])}), encoding="utf-8")
            reject(key, cmd[:-1], reason)
        changed = "yr:navalwar" if mode == "battle" else "yr:battle"
        config.write_text(json.dumps(policy | dict(gameMode=changed)), encoding="utf-8")
        reject("stale", [*pinned, "--ranked-mixed", qualification], "another policy")
        config.write_bytes(original)
        results = first / "run/results.jsonl"
        raw = results.read_bytes()
        row = json.loads(raw)
        row["winner"] = "p2" if row["winner"] == "p1" else "p1"
        results.write_text(json.dumps(row), encoding="utf-8")
        changed = work / "wrong-winner"
        proc = subprocess.run([*cmd, changed, "--ranked-mixed", qualification], cwd=work, capture_output=True, timeout=60)
        assert proc.returncode and b"qualification archive differs" in proc.stderr and not changed.exists()
        results.write_bytes(raw)
        raw = replay.read_bytes()
        replay.write_bytes(raw + b" ")
        audit = work / "changed-replay"
        proc = subprocess.run([*cmd, audit, "--ranked-mixed", qualification], cwd=work, capture_output=True, timeout=60)
        assert proc.returncode and b"qualification archive differs" in proc.stderr and not audit.exists()
        replay.write_bytes(raw)
        summary = trial / "season.json"
        summary.write_bytes(summary.read_bytes() + b" ")
        reject("modified", [*pinned, "--ranked-mixed", qualification], "does not match")
        Path(moon["path"]).unlink()
        output = subprocess.check_output([*verify, engine], text=True, timeout=60)
        assert '"winners":["p1"]' in output
        reject("missing", cmd[:-1], "Mixed season rejected")
        print("Replay adjudication, missing module, bypass, policy and evidence rejection passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("elo", "arena", "host", "game", "cpp", "toolchain"):
        parser.add_argument("--" + key, type=Path, required=True)
    modes = ("battle", "navalwar", "duel", "meatgrind")
    parser.add_argument("--mode", choices=(*modes, "all"), default="battle")
    args = vars(parser.parse_args())
    selected = args.pop("mode")
    for mode in modes if selected == "all" else [selected]:
        run(**{k: v.resolve() for k, v in args.items()}, mode=mode)
