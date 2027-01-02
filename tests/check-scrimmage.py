"""Integration test. Pass --bot STAGED_DIR after building RaArena, VERA and the Season 2 template.

The raw exe seat takes a JSON v2 bot. Supply --opponent-exe or compile the
repository's JSON fixture automatically with CXX.
"""
import argparse
from contextlib import chdir
from hashlib import sha256
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def check_local_maps(folder):
    opponent = runpy.run_path(str(ROOT / "tools/scrimmage.py"))["rust_opponent"]
    with chdir(folder):
        name, source = "Ice.map", "0" * 64
        maps = Path("runtime/nexgen-maps")
        maps.mkdir(parents=True)
        Path("ini").mkdir()
        for file in ("rulesmd.ini", "artmd.ini"):
            Path("ini", file).write_bytes(file.encode())
        args = name, Path("runtime/maps"), 1234, source
        assert "--atlas" not in opponent("buro", *args)[1]
        pair = dict(source=source, rules=sha256(b"rulesmd.ini").hexdigest())
        (maps / "ICE.MAP.atlas.json").write_text(json.dumps(dict(pair, name=name)))
        for rival in ("buro", "nexgen"):
            try:
                opponent(rival, *args)
                raise AssertionError("accepted partial map")
            except ValueError as exc:
                assert "prepare" in str(exc)
        tiles = dict(pair, art_sha256=sha256(b"artmd.ini").hexdigest())
        (maps / "ICE.MAP.terrain.json").write_text(json.dumps(tiles))
        buro = opponent("buro", *args)[1]
        nexgen = opponent("nexgen", *args)[1]
        assert buro[buro.index("--atlas"):] == nexgen[nexgen.index("--atlas"):]
        assert "--identity" in nexgen and "--match-info" in buro
        try:
            opponent("nexgen", *args[:-1], "1" * 64)
            raise AssertionError("accepted stale terrain and atlas")
        except ValueError as exc:
            assert "stale" in str(exc)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bot", type=Path, required=True)
    parser.add_argument("--opponent-exe", type=Path, help="trusted JSON v2 executable")
    parser.add_argument("--allow-unsandboxed-cpp", action="store_true", help="trusted Linux test builds only")
    parser.add_argument("--game", type=Path, default=ROOT / "runtime/yr")
    args = parser.parse_args()
    bot = args.bot.resolve()
    base = [sys.executable, "tools/scrimmage.py", "battle", "--bot", bot,
            "--game", args.game.resolve(), "--enemy", "0", "--trace", "--frames", "320"]
    if args.allow_unsandboxed_cpp:
        base.append("--allow-unsandboxed-cpp")
    with tempfile.TemporaryDirectory(dir=ROOT / "runtime") as tmp:
        check_local_maps(tmp)

        # Only the packaged C++ seat can request VIEW7. Exercise the raw
        # executable path with a separate fixture that speaks JSON.
        if args.opponent_exe:
            exe = args.opponent_exe.resolve()
        else:
            exe = Path(tmp) / ("opponent.exe" if sys.platform == "win32" else "opponent")
            compiler = os.environ.get("CXX", "clang++" if sys.platform == "win32" else "g++")
            subprocess.run([compiler, "-std=c++20", "-O1", "-Iexamples/cpp-sdk",
                            "tests/bots/json-opponent.cpp", "-o", exe], cwd=ROOT, check=True)

        def play(label, *options):
            path = Path(tmp) / label
            proc = subprocess.run([*base, "--out", path, "--waypoints", "1", "3", *options],
                                  cwd=ROOT, timeout=120)
            assert proc.returncode == 2  # A frame-limited timeout is a completed practice round.
            result = json.loads((path / "results.jsonl").read_bytes())
            timing = json.loads((path / "manifest.json").read_bytes())["timing"]
            assert timing["botCpuMs"] == 800 and timing["botCpuBankSeconds"] == 30
            assert timing["botCpuPeakMs"] == 4000
            assert not timing["noCpuLimit"] and timing["mode"] == "lockstep"
            assert (timing["botWallMs"], timing["botFirstWallMs"], timing["botHardWallMs"]) == (8000, 16000, 32000)
            assert result["status"] == "timeout"
            assert result["waypoints"] == ({"p1": 3, "p2": 1} if "--swap" in options else {"p1": 1, "p2": 3})
            assert len(result["traceFiles"]) == 1
            rows = (path / result["traceFiles"][0]).read_bytes().splitlines()
            obs = [r["observation"] for r in map(json.loads, rows) if r["type"] == "step"]
            assert obs and not obs[0]["enemies"]
            return path, obs

        plain, before = play("plain", "--opponent-exe", exe, "--no-review")
        assert not (plain / "review").exists()
        rival, after = play("rival", "--opponent-exe", exe)
        assert before == after
        bundle = rival / "review/round-1"
        assert {r["player"] for r in map(json.loads, (bundle / "orders.jsonl").read_bytes().splitlines())} == {"p1", "p2"}
        native, _ = play("native", "native-brutal", "--swap")
        for key, name, mode, pair in [
            ("ice", "XMP32S8.MAP", "yr:battle", [1, 3]),
            ("egypt", "TOUROFEGYPT.MAP", "yr:battle", [1, 4]),
            ("tsunami", "XTsunami.MAP", "yr:navalwar", [0, 2]),
            ("depth", "XMP10S4.MAP", "yr:navalwar", [1, 3]),
        ]:
            cmd = [*base[:2], key, "native-brutal", *base[3:], "--no-review"]
            bad = subprocess.run([*cmd, "--waypoints", "0", "1"], cwd=ROOT, capture_output=True)
            assert bad.returncode and b"diagonal" in bad.stderr
            out = Path(tmp) / key
            game = subprocess.run([*cmd, "--out", out, "--swap", "--waypoints", *map(str, pair)],
                                  cwd=ROOT, timeout=120)
            assert game.returncode == 2
            config = json.loads(out.with_suffix(".json").read_bytes())
            assert (config["map"], config["gameMode"]) == (name, mode)
            result = json.loads((out / "results.jsonl").read_bytes())
            assert result["status"] == "timeout" and result["waypoints"] == {"p1": pair[1], "p2": pair[0]}
        for path in (native, rival):
            snapshots = path / "review/round-1/snapshots.jsonl"
            with snapshots.open("rb") as f:
                assert json.loads(f.readline())["players"]["p2"]["objects"]
            cmd = [sys.executable, "examples/cpp-sdk/review.py", "--run", path, "--player", "p2"]
            summary = json.loads(subprocess.check_output(cmd, cwd=ROOT))
            assert summary["timeline"][-1]["frame"] == 320
            assert all(set(row["players"]) == {"p2"} for row in summary["timeline"])
            snapshots.write_bytes(b" " + snapshots.read_bytes())
            bad = subprocess.run(cmd, cwd=ROOT, capture_output=True)
            assert bad.returncode and b"mismatched" in bad.stderr
        for pair in (("1", "1"), ("0", "8")):
            proc = subprocess.run([*base, "native-medium", "--waypoints", *pair, "--out", Path(tmp) / "bad"],
                                  cwd=ROOT, capture_output=True)
            assert proc.returncode and b"two different waypoints" in proc.stderr
    print("Scrimmage checks passed")


if __name__ == "__main__":
    main()
