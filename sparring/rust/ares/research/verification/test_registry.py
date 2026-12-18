"""Synthetic registry fixtures only. No binary is started."""
import contextlib
import copy
import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import league
import offline
import registry


def fixture():
    return {
        "format": 1,
        "registry": "a" * 64,
        "modules": ["fronts", "micro", "specials"],
        "params": [
            {"name": "fronts.push_min", "module": "fronts", "default": 2, "min": 1,
             "max": 12, "scale": "linear", "unit": "count", "doc": "low"},
            {"name": "fronts.push_max", "module": "fronts", "default": 6, "min": 1,
             "max": 12, "scale": "linear", "unit": "count", "doc": "high"},
            {"name": "economy.reserve_calm", "module": None, "default": 1200,
             "min": 0, "max": 6000, "scale": "linear", "unit": "credits", "doc": "floor"},
        ],
        "constraints": [["fronts.push_min", "fronts.push_max"]],
        "styles": ["balanced", "control"],
        "planners": ["script"],
    }


class ParseTests(unittest.TestCase):
    def test_roundtrip(self):
        reg = registry.parse(fixture())
        self.assertEqual(reg.digest, "a" * 64)
        self.assertEqual(reg.bounds("fronts.push_min"), (1, 12))
        self.assertEqual(reg.default("economy.reserve_calm"), 1200)
        reg.check_ablate(["fronts"])
        reg.check_tune(["fronts.push_min=5", "fronts.push_max=8"])

    def test_schema_rejections(self):
        for delta in (
            lambda d: d.update(format=2),
            lambda d: d.update(registry="x"),
            lambda d: d["params"].append(d["params"][0]),
            lambda d: d["params"][0].update(default=99),
            lambda d: d["params"][0].update(min=5),
            lambda d: d["params"][0].update(scale="warp"),
            lambda d: d["params"][0].update(module="ghost"),
            lambda d: d["constraints"].append(["fronts.push_min", "fronts.push_min"]),
            lambda d: d["constraints"].append(["fronts.push_min", "missing"]),
            lambda d: d.update(params="x"),
        ):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                doc = copy.deepcopy(fixture())
                delta(doc)
                registry.parse(doc)

    def test_tune_validation(self):
        reg = registry.parse(fixture())
        for pairs in (
            ["ghost.param=1"],
            ["fronts.push_min=0"],
            ["fronts.push_min=13"],
            ["fronts.push_min=abc"],
            ["fronts.push_min=2", "fronts.push_min=3"],
            ["fronts.push_min=8"],
            ["fronts.push_max=1"],
            [("fronts.push_min", "x")],
        ):
            with self.subTest(pairs=pairs), self.assertRaises(ValueError):
                reg.check_tune(pairs)
        values = reg.check_tune([("fronts.push_min", 4)])
        self.assertEqual(values["fronts.push_min"], 4)
        self.assertEqual(values["fronts.push_max"], 6)
        with self.assertRaises(ValueError):
            reg.check_ablate(["ghost"])


class LeagueParamsTests(unittest.TestCase):
    def test_read_params_strictness(self):
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "params.json"
            # Valid 256 UTF-8 bytes note (128 two-byte chars) is accepted.
            p.write_bytes(json.dumps({"params": {"economy.reserve_calm": 100},
                                      "note": "é" * 128}, ensure_ascii=False).encode("utf-8"))
            self.assertEqual(league.read_params(p), {"economy.reserve_calm": 100})

            # UTF-8 BOM, duplicate keys, and >256 UTF-8 byte notes are rejected.
            for raw in (
                b"\xef\xbb\xbf" + b'{"params":{}}',
                b'{"params":{"a":1,"a":2}}',
                b'{"params":{},"params":{}}',
                json.dumps({"params": {}, "note": "a" * 257}).encode("utf-8"),
                json.dumps({"params": {}, "note": "中" * 86}, ensure_ascii=False).encode("utf-8"),
            ):
                p.write_bytes(raw)
                with self.subTest(raw=raw), self.assertRaises(ValueError):
                    league.read_params(p)

    def test_cli_merged_tune_params_and_baseline_guards(self):
        reg = registry.parse(fixture())
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "runs" / "trial"
            params = root / "p.json"

            def run_cli(extra):
                argv = ["league.py", "--out", str(out), *extra]
                with patch.object(sys, "argv", argv), \
                        patch.object(league, "ROOT", root), \
                        patch.object(league.registry, "load", return_value=reg), \
                        contextlib.redirect_stderr(io.StringIO()):
                    return league.cli()

            # Valid merged --tune and --params passes.
            params.write_bytes(b'{"params":{"fronts.push_max":6}}')
            parsed = run_cli(["--tune", "fronts.push_min=4", "--params", str(params)])
            self.assertEqual(parsed.tune, ["fronts.push_min=4"])

            # Conflicting duplicate key across --tune and --params is rejected.
            params.write_bytes(b'{"params":{"economy.reserve_calm":300}}')
            with self.assertRaises(SystemExit):
                run_cli(["--tune", "economy.reserve_calm=400", "--params", str(params)])

            # Constraint violation across --tune and --params is rejected.
            params.write_bytes(b'{"params":{"fronts.push_max":5}}')
            with self.assertRaises(SystemExit):
                run_cli(["--tune", "fronts.push_min=6", "--params", str(params)])

            # Baseline planner rejects --params, non-adaptive --focus, --tap, --learn-log, --director-tau, --director-seed.
            params.write_bytes(b'{"params":{}}')
            for extra in (
                ["--planner", "baseline", "--params", str(params)],
                ["--planner", "baseline", "--focus", "power"],
                ["--planner", "baseline", "--tap"],
                ["--planner", "baseline", "--learn-log"],
                ["--planner", "baseline", "--director-tau", "500"],
                ["--planner", "baseline", "--director-seed", "42"],
                ["--director-tau", "100001"],
                ["--director-seed", "-1"],
            ):
                with self.subTest(extra=extra), self.assertRaises(SystemExit):
                    run_cli(extra)

            parsed_exp = run_cli(["--learn-log", "--director-tau", "500", "--director-seed", "7"])
            self.assertTrue(parsed_exp.learn_log)
            self.assertEqual(parsed_exp.director_tau, 500)
            self.assertEqual(parsed_exp.director_seed, 7)
            self.assertEqual((parsed_exp.frames, parsed_exp.timeout), (60000, 1200))

    def test_play_abnormal_exit_reports_returncode_and_log_tail(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            args = SimpleNamespace(
                out=out, waypoints=None, maps={}, game=out, judge=out / "judge", host=out / "host",
                terrain=None, rules=out / "rules", art=out / "art", frames=160, units=0, credits=10000,
                shroud=True, nodes=192, tune=[], mode=None, timeout=10, trace=False, ablate=[],
                params=None, tap=False, learn_log=True, director_tau=500, director_seed=9,
                entry="adaptive", focus="adaptive", diagnostics=False, record_economy=False,
                public=True, public_defender=False, layer=[], redeploy=False, superweapons=False,
                crates=False, short_game=True, fog=False, fixture=None,
            )
            task = (0, ("PCOFDUNE.MAP", 6, 0, "native-brutal", 42, False, "asymmetric", 4, "balanced"))

            def fake_run(cmd, cwd, timeout, stdout, stderr):
                stdout.write("judge fatal: worker exited 101\n")
                stdout.flush()
                return SimpleNamespace(returncode=2)

            with patch.object(league.subprocess, "run", side_effect=fake_run), \
                    contextlib.redirect_stdout(io.StringIO()):
                info = league.play(args, task)

            self.assertEqual(info["outcome"], "error")
            self.assertIn("returncode=2", info["error"])
            self.assertIn("worker exited 101", info["error"])
            cfg = json.loads((out / "0000" / "config.json").read_text())
            ares_args = cfg["bots"]["ares"]["args"]
            self.assertIn("--learn-log", ares_args)
            self.assertIn("--director-tau", ares_args)
            self.assertIn("--director-seed", ares_args)

    def test_offline_validate_rejects_director_exploration_leak(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "match").mkdir()
            case = SimpleNamespace(
                map="PCOFDUNE.MAP", own=6, enemy=0, opponent="native-brutal",
                seats=(0, 1), seed=42, shroud=True, frames=160, units=0, credits=10000,
            )
            arm = SimpleNamespace(style="balanced", nodes=192, planner="asymmetric", free=4, tune=())
            base_args = ["--style", "balanced", "--nodes", "192", "--planner", "asymmetric", "--free", "4"]
            for extra in (["--director-tau", "500"], ["--director-seed", "1"]):
                (folder / "config.json").write_text(json.dumps({
                    "bots": {"ares": {"args": base_args + extra}},
                    "intervalFrames": 16, "scenarioSeed": 42, "shroud": True, "rules": "full",
                    "maxFrames": 160, "unitCount": 0, "startingCredits": 10000, "shortGame": True,
                    "mcvRedeploy": True, "fogOfWar": False, "superweapons": False,
                    "gameMode": "yr:battle", "crates": False,
                }))
                (folder / "match/results.jsonl").write_text("{}")
                (folder / "match/manifest.json").write_text(json.dumps({
                    "settings": {"lineup": [
                        {"bot": "ares", "side": 6, "waypoint": 0},
                        {"bot": "native-brutal", "side": 0, "waypoint": 1},
                    ]}
                }))
                with self.subTest(extra=extra), self.assertRaisesRegex(ValueError, "parameter leak"):
                    offline.validate(folder, case, False, arm, {}, {"maps": {"PCOFDUNE.MAP": "h"}})

    def test_is_opponent_forfeit_totals_and_exit_code(self):
        good = dict(status="forfeit", timingFault=False, faults={"p2": "process_exited"},
                    winner="p1", bots={"p1": "ares", "p2": "opponent-bot"})
        self.assertTrue(league.is_opponent_forfeit(good, "opponent-bot"))
        self.assertTrue(league.is_opponent_forfeit(good))
        self.assertEqual(league.verdict(good, "opponent-bot"), "invalid")

        for bad in (
            dict(good, faults={"p1": "invalid_action"}, winner="p2"),
            dict(good, faults={"p1": "invalid_action", "p2": "invalid_action"}),
            dict(good, timingFault=True),
            dict(good, winner="p2"),
            dict(good, status="finished"),
            dict(good, bots={"p1": "ares", "p2": "other"}),
        ):
            with self.subTest(bad=bad):
                self.assertFalse(league.is_opponent_forfeit(bad, "opponent-bot"))

        rows = [
            dict(outcome="win", opponent_forfeit=False),
            dict(outcome="loss", opponent_forfeit=False),
            dict(outcome="invalid", opponent_forfeit=True),
        ]
        summary = league.totals(rows)
        self.assertEqual(summary["valid"], 2)
        self.assertEqual(summary["opponent_forfeits"], 1)
        self.assertEqual(summary["win_interval_95"], league.interval(1, 2))

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "runs" / "forfeit_run"
            out.mkdir(parents=True)
            args = SimpleNamespace(
                out=out, waypoints=None, maps={}, game=root, judge=root / "judge", host=root / "host",
                terrain=None, rules=root / "rules", art=root / "art", frames=160, units=0, credits=10000,
                shroud=True, nodes=192, tune=[], mode=None, timeout=10, trace=False, ablate=[],
                params=None, tap=False, learn_log=False, director_tau=0, director_seed=0,
                entry="adaptive", focus="adaptive", diagnostics=False, record_economy=False,
                public=True, public_defender=False, layer=[], redeploy=False, superweapons=False,
                crates=False, short_game=True, fog=False, fixture=None, stage=root,
            )

            def run_forfeit(cmd, cwd, timeout, stdout, stderr):
                match_dir = Path(cmd[cmd.index("--out") + 1])
                match_dir.mkdir(parents=True)
                league.write(match_dir / "results.jsonl", {
                    **good, "reason": "opponent crashed", "frames": [120], "ordersByKind": [{}],
                })
                return SimpleNamespace(returncode=2)

            with patch.object(league.subprocess, "run", side_effect=run_forfeit), \
                    contextlib.redirect_stdout(io.StringIO()):
                info = league.play(args, (0, ("PCOFDUNE.MAP", 6, 0, "opponent-bot", 42, False, "asymmetric", 4, "balanced")))
            self.assertEqual(info["outcome"], "invalid")
            self.assertEqual(info["faults"], {"p2": "process_exited"})
            self.assertTrue(info["opponent_forfeit"])

        # Verify main() exits 0 when only opponent forfeits occur, and exits 1 on Ares fault.
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for label, row, should_fail in (
                ("opp", dict(outcome="invalid", opponent_forfeit=True), False),
                ("ares", dict(outcome="invalid", opponent_forfeit=False), True),
            ):
                out = root / "runs" / label
                fake_args = SimpleNamespace(
                    out=out, seat="normal", swap=False, roster={}, map=["PCOFDUNE.MAP"],
                    side=[6], enemy_side=[0], opponent=["opponent-bot"], seed=[42],
                    planner=["asymmetric"], free=[4], style=["balanced"],
                    judge=root / "judge", host=root / "host", bot=root / "bot",
                    baseline=root / "base", rules=root / "rules", art=root / "art",
                    layer=[], terrain=None, fixture=None, public=True, params=None,
                    registry=None, waypoints=None, tune=[], ablate=[], mode=None,
                    entry="adaptive", record_economy=False, public_defender=False,
                    focus="adaptive", tap=False, learn_log=False, director_tau=0,
                    director_seed=0, nodes=192, frames=160, superweapons=False,
                    short_game=True, credits=10000, units=0, redeploy=False, crates=False,
                    shroud=True, fog=False, jobs=1,
                )
                for p in (fake_args.judge, fake_args.host, fake_args.bot):
                    p.write_bytes(b"bin")
                with patch.object(league, "cli", return_value=fake_args), \
                        patch.object(league, "ROOT", root), \
                        patch.object(league, "play", return_value=row), \
                        contextlib.redirect_stdout(io.StringIO()):
                    if should_fail:
                        with self.assertRaises(SystemExit):
                            league.main()
                    else:
                        league.main()


if __name__ == "__main__":
    unittest.main()
