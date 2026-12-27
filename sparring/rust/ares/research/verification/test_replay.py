"""Synthetic replay coverage. A tiny fake bot stands in for ares-bot."""
import contextlib
import gzip
import io
import json
import os
import shlex
from pathlib import Path
from tempfile import TemporaryDirectory
import sys
import unittest
from unittest.mock import patch

import replay


RUNS = replay.league.ROOT / "runs"


def temp_run_dir():
    RUNS.mkdir(exist_ok=True)
    return TemporaryDirectory(dir=RUNS, prefix="replay-test-")


FAKE = r"""import json,sys
if "--describe" in sys.argv:
    print(json.dumps({
        "format": 1,
        "registry": "0" * 64,
        "modules": ["fronts", "micro"],
        "params": [],
        "constraints": [],
        "styles": ["balanced"],
        "planners": ["asymmetric"],
    }))
    sys.exit(0)
sys.stdout.reconfigure(newline="")
for line in sys.stdin:
    line=line.strip()
    if line=="BOOT":
        print('{"type":"ready"}',flush=True)
        continue
    v=json.loads(line)
    actions=["a%d"%v["tick"]]
    if "--diverge" in sys.argv and v["tick"]==5:
        actions=["OTHER"]
    if "--ablate" in sys.argv and "fronts" in sys.argv and v["tick"]==3:
        actions=["NO_FRONTS"]
    if "--crash" in sys.argv and v["tick"]==7:
        sys.stderr.write("boom\n")
        sys.exit(3)
    print(json.dumps({"type":"act","tick":v["tick"],"actionIds":actions}),flush=True)
    if "--extra" in sys.argv and v["tick"]==9:
        print(json.dumps({"type":"act","tick":10,"actionIds":["extra1"]}),flush=True)
        print(json.dumps({"type":"act","tick":11,"actionIds":["extra2"]}),flush=True)
"""


def make_run(tmp, frames=9, gz=False):
    run = Path(tmp)
    game = run / "0000"
    game.mkdir(parents=True)
    impl = run / "ares-impl.py"
    impl.write_text(FAKE)
    if os.name == "nt":
        bot = run / "ares-bot.bat"
        bot.write_text(f'@echo off\n"{sys.executable}" "%~dp0ares-impl.py" %*\nexit /b %errorlevel%\n')
    else:
        bot = run / "ares-bot.sh"
        bot.write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(impl))} "$@"\n')
        bot.chmod(0o700)
    static = run / "rulesmd.ini"
    static.write_text("x")
    atlas = run / "atlas.json"
    atlas.write_text("{}")
    inputs = ["BOOT"] + [json.dumps({"tick": i, "frame": i * 16}) for i in range(1, frames + 1)]
    outputs = ['{"type":"ready"}'] + [
        json.dumps({"type": "act", "tick": i, "actionIds": [f"a{i}"]}) for i in range(1, frames + 1)]
    in_bytes = ("\n".join(inputs) + "\n").encode()
    out_bytes = ("\n".join(outputs) + "\n").encode()
    if gz:
        for suffix, data in (("in", in_bytes), ("out", out_bytes)):
            with gzip.open(game / f"ares.tap.{suffix}.gz", "wb") as f:
                f.write(data)
    else:
        (game / "ares.tap.in").write_bytes(in_bytes)
        (game / "ares.tap.out").write_bytes(out_bytes)
    cfg = dict(bots={"ares": {"args": ["--rules", str(static), "--atlas", str(atlas), "k",
                                     "--diagnostics", str(game / "diag.jsonl"),
                                     "--metrics", str(game / "m.tsv"),
                                     "--tap", str(game / "ares.tap"),
                                     "--planner", "asymmetric"]}},
               map="PCOFDUNE.MAP")
    (game / "config.json").write_text(json.dumps(cfg))
    (run / "inputs.json").write_text(json.dumps(dict(sha256={
        str(static.resolve()): replay.league.sha(static)})))
    return game, bot


def check_cmd(game, bot):
    import contextlib, io
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        code = replay.main(["check", str(game), "--bot", str(bot)])
    return code, json.loads(buf.getvalue())


class CheckTests(unittest.TestCase):
    def test_byte_exact_ok_and_arg_stripping(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            code, report = check_cmd(game, bot)
            self.assertEqual((code, report["ok"], report["steps"]), (0, True, 10))
        stripped = replay.strip_args([
            "--rules", "r.ini",
            "--diagnostics", "d.jsonl",
            "--metrics", "m.tsv",
            "--tap", "t",
            "--learn-log", "l.jsonl",
            "--planner", "asymmetric",
        ])
        self.assertEqual(stripped, ["--rules", "r.ini", "--planner", "asymmetric"])

    def test_default_bot_discovery_without_exe(self):
        with temp_run_dir() as tmp:
            game, _ = make_run(tmp)
            unix_bot = Path(tmp) / "ares-bot"
            unix_bot.write_text("#!/bin/sh\n")
            binary, _, _, _ = replay.load(game, None)
            self.assertEqual(binary, unix_bot)
            win_bot = Path(tmp) / "ares-bot.exe"
            win_bot.write_text("exe")
            self.assertEqual(replay._default_bot(Path(tmp), nt=False), unix_bot)
            self.assertEqual(replay._default_bot(Path(tmp), nt=True), win_bot)

    def test_gzipped_tap(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp, gz=True)
            code, report = check_cmd(game, bot)
            self.assertTrue(report["ok"])

    def test_mismatch_reports_first_line_and_frame(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            lines = (game / "ares.tap.out").read_bytes().splitlines()
            lines[5] = b'{"type":"act","tick":5,"actionIds":["broken"]}'
            (game / "ares.tap.out").write_bytes(b"\n".join(lines) + b"\n")
            code, report = check_cmd(game, bot)
            self.assertEqual(code, 1)
            self.assertEqual((report["ok"], report["reply_index"], report["tick"], report["frame"]),
                             (False, 5, 5, 80))

    def test_missing_tap_and_missing_static_input(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            (game / "ares.tap.in").unlink()
            with self.assertRaises(ValueError):
                check_cmd(game, bot)
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            Path(Path(tmp) / "rulesmd.ini").unlink()
            with self.assertRaises(ValueError):
                check_cmd(game, bot)

    def test_sha256_mismatch_fails(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            (Path(tmp) / "rulesmd.ini").write_text("tampered")
            with self.assertRaisesRegex(ValueError, "static input changed"):
                check_cmd(game, bot)


class DivergeTests(unittest.TestCase):
    def test_divergence_tick_frame_and_kill(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out = Path(tmp) / "div.json"
            code = replay.main(["diverge", str(game), "--bot", str(bot),
                                "--variant", "alt=--diverge", "--variant", "same=",
                                "--out", str(out)])
            doc = json.loads(out.read_text())
            by = {v["name"]: v for v in doc["variants"]}
            self.assertEqual(code, 0)
            self.assertTrue(doc["base_check"]["ok"])
            self.assertEqual(by["alt"]["first_divergence"],
                             dict(reply_index=5, tick=5, frame=80))
            self.assertIsNone(by["same"]["first_divergence"])
            self.assertGreater(by["same"]["steps_compared"], by["alt"]["steps_compared"])

    def test_full_counts_off_policy_differences(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out = Path(tmp) / "div.json"
            replay.main(["diverge", str(game), "--bot", str(bot),
                         "--variant", "alt=--diverge", "--full", "--out", str(out)])
            row = json.loads(out.read_text())["variants"][0]
            self.assertEqual(row["differing_steps"], 1)
            self.assertEqual(row["steps_compared"], 10)

    def test_crash_records_exit_and_stderr(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out = Path(tmp) / "div.json"
            replay.main(["diverge", str(game), "--bot", str(bot),
                         "--variant", "bad=--crash", "--out", str(out)])
            row = json.loads(out.read_text())["variants"][0]
            self.assertEqual(row["exit"], 3)
            # Short stream diverges at the first missing reply; not a kill.
            self.assertEqual(row["first_divergence"],
                             dict(reply_index=7, tick=None, frame=112))
            self.assertFalse(row["killed"])

    def test_summarize_across_games(self):
        with temp_run_dir() as tmp:
            files = []
            for name in ("a", "b"):
                game, bot = make_run(Path(tmp) / name / "run")
                out = Path(tmp) / name / "div.json"
                replay.main(["diverge", str(game), "--bot", str(bot),
                             "--variant", "alt=--diverge", "--out", str(out)])
                files.append(str(out))
            total = Path(tmp) / "sum.json"
            replay.main(["summarize", *files, "--out", str(total)])
            row = json.loads(total.read_text())["variants"]["alt"]
            self.assertEqual((row["games"], row["diverged"], row["first_frame_median"]), (2, 2, 80))

    def test_ablate_each(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out = Path(tmp) / "div.json"
            with contextlib.redirect_stdout(io.StringIO()):
                code = replay.main(["diverge", str(game), "--bot", str(bot),
                                    "--ablate-each", "--out", str(out)])
            self.assertEqual(code, 0)
            doc = json.loads(out.read_text())
            by = {v["name"]: v for v in doc["variants"]}
            self.assertEqual(set(by), {"fronts", "micro"})
            self.assertEqual(by["fronts"]["flags"], ["--ablate", "fronts"])
            self.assertEqual(by["fronts"]["first_divergence"],
                             dict(reply_index=3, tick=3, frame=48))
            self.assertIsNone(by["micro"]["first_divergence"])

    def test_full_truncation_after_earlier_mismatch(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out = Path(tmp) / "div.json"
            with contextlib.redirect_stdout(io.StringIO()):
                replay.main(["diverge", str(game), "--bot", str(bot),
                             "--variant", "both=--diverge --crash", "--full", "--out", str(out)])
            row = json.loads(out.read_text())["variants"][0]
            self.assertEqual(row["first_divergence"], dict(reply_index=5, tick=5, frame=80))
            self.assertEqual(row["steps_compared"], 7)
            self.assertEqual(row["differing_steps"], 4)
            self.assertEqual(row["exit"], 3)
            self.assertFalse(row["killed"])
            self.assertIn("boom", row["stderr_tail"])

    def test_trailing_extra_stdout_lines(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out_kill = Path(tmp) / "kill.json"
            out_full = Path(tmp) / "full.json"
            with contextlib.redirect_stdout(io.StringIO()):
                replay.main(["diverge", str(game), "--bot", str(bot),
                             "--variant", "extra=--extra", "--out", str(out_kill)])
                replay.main(["diverge", str(game), "--bot", str(bot),
                             "--variant", "extra=--extra", "--full", "--out", str(out_full)])
            row_kill = json.loads(out_kill.read_text())["variants"][0]
            self.assertEqual(row_kill["first_divergence"], dict(reply_index=10, tick=10, frame=None))
            self.assertEqual(row_kill["steps_compared"], 11)
            self.assertTrue(row_kill["killed"])
            row_full = json.loads(out_full.read_text())["variants"][0]
            self.assertEqual(row_full["first_divergence"], dict(reply_index=10, tick=10, frame=None))
            self.assertEqual(row_full["steps_compared"], 12)
            self.assertEqual(row_full["differing_steps"], 2)
            self.assertFalse(row_full["killed"])

    def test_duplicate_variants_and_bad_out_rejected_before_run(self):
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            existing = Path(tmp) / "existing.json"
            existing.write_text("keep")
            outside = Path(tmp).parent.parent / "outside.json"
            missing_dir = Path(tmp) / "no-such-dir" / "div.json"
            fresh = Path(tmp) / "fresh.json"
            with patch.object(replay, "replay", side_effect=AssertionError("should not run")), \
                    patch.object(replay, "divergence", side_effect=AssertionError("should not run")):
                for argv in (
                    ["diverge", str(game), "--bot", str(bot), "--variant", "a=", "--out", str(existing)],
                    ["diverge", str(game), "--bot", str(bot), "--variant", "a=", "--out", str(outside)],
                    ["diverge", str(game), "--bot", str(bot), "--variant", "a=", "--out", str(missing_dir)],
                    ["diverge", str(game), "--bot", str(bot), "--variant", "a=", "--variant", "a=", "--out", str(fresh)],
                    ["diverge", str(game), "--bot", str(bot), "--variant", "fronts=", "--ablate-each", "--out", str(fresh)],
                ):
                    with self.subTest(argv=argv), self.assertRaises(ValueError):
                        replay.main(argv)
            self.assertEqual(existing.read_text(), "keep")
            self.assertFalse(fresh.exists())

    def test_windows_backslash_flags(self):
        with patch.object(replay.os, "name", "nt"):
            self.assertEqual(
                replay.split_flags(r'--params D:\foo\bar.json'),
                ["--params", r"D:\foo\bar.json"],
            )
            self.assertEqual(
                replay.split_flags(r'--params "D:\foo bar\baz.json"'),
                ["--params", r"D:\foo bar\baz.json"],
            )
            self.assertEqual(
                replay.split_flags(r"--params 'D:\foo bar\baz.json'"),
                ["--params", r"D:\foo bar\baz.json"],
            )
        with temp_run_dir() as tmp:
            game, bot = make_run(tmp)
            out = Path(tmp) / "win.json"
            # On POSIX an unquoted backslash escapes the following letter.
            path = r"D:\foo\bar.json"
            flags = path if os.name == "nt" else shlex.quote(path)
            with contextlib.redirect_stdout(io.StringIO()):
                replay.main(["diverge", str(game), "--bot", str(bot),
                             "--variant", "p=--params " + flags, "--out", str(out)])
            row = json.loads(out.read_text())["variants"][0]
            self.assertEqual(row["flags"], ["--params", r"D:\foo\bar.json"])


if __name__ == "__main__":
    unittest.main()
