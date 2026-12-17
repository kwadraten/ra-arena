"""Synthetic only. No game, network, commercial assets or real results."""
import contextlib
import io
from types import SimpleNamespace
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import experiment as e
import registry

FAKE = registry.parse({
    "format": 1, "registry": "b" * 64,
    "modules": ["fronts", "micro", "memory"],
    "params": [
        {"name": n, "module": None, "default": d, "min": lo, "max": hi,
         "scale": "linear", "unit": "", "doc": ""}
        for n, d, lo, hi in (("economy.reserve_calm", 1200, 0, 6000),
                             ("fronts.gate_risk_pct", 100, 0, 200),
                             ("campaign.raid_share_pct", 25, 0, 50),
                             ("campaign.push_offset", 0, -3, 6))],
    "constraints": [],
    "styles": list(e.league.STYLES),
    "planners": list(e.league.PLANNERS)})


def argv():
    return ["--train-seed", "7", "8", "--holdout-seed", "9",
            "--candidate", "safe,economy.reserve_calm=1700,fronts.gate_risk_pct=150",
            "--candidate", "plain,ablate=fronts"]


def cells(a, seeds, outcome):
    return {k: dict(outcome=outcome) for shroud in (True, False) for k in e.keys(a, seeds, shroud)}


def summary(key, i, arm, result="win"):
    return dict(**dict(zip(e.KEY[:-1], key[:-1])), index=i, outcome=result,
                planner=arm.planner, free=arm.free, style=arm.style, code=0)


def cfg(key, arm):
    name, side, enemy, foe, seed, swap, shroud = key
    wp = [1, 0] if swap else [0, 1]
    bots = {"ares": {"args": arm.flags()}}
    if foe in e.league.PLANNERS:
        bots[foe] = {"args": ["--planner", foe, "--free", "4", "--nodes", "192", "--style", "balanced"]}
    return dict(map=name, scenarioSeed=seed, intervalFrames=16, maxFrames=60000, rules="full",
                shroud=shroud, fogOfWar=False, mcvRedeploy=False, superweapons=False, shortGame=True,
                repeats=1, bots=bots, lineup=[dict(bot="ares", side=side, waypoint=wp[0]),
                                            dict(bot=foe, side=enemy, waypoint=wp[1])])


class InputTests(unittest.TestCase):
    def test_counts(self):
        a, arms = e.parse(argv() + ["--map", "PCOFDUNE.MAP", "XMP32S8.MAP", "--side", "0", "6"])
        self.assertEqual((a.frames, a.timeout), (60000, 1200))
        self.assertEqual(a.games, 128)
        self.assertEqual(arms[1].tune, (("economy.reserve_calm", 1700), ("fronts.gate_risk_pct", 150)))
        self.assertEqual(arms[2].ablate, ("fronts",))
        both = e.parse_arm("combo,ablate=micro,ablate=memory,campaign.raid_share_pct=50,"
                           "campaign.push_offset=2,nodes=0,free=8", FAKE)
        self.assertEqual(both.ablate, ("memory", "micro"))
        self.assertEqual(both.nodes, 0)

    def test_bad_fields(self):
        for spec in ("base", "a,campaign.push_offset=7", "a,campaign.push_offset=-4",
                     "a,campaign.raid_share_pct=-1", "a,economy.reserve_calm=6001",
                     "a,fronts.gate_risk_pct=201", "a,foo=1", "a,style=abc",
                     "x,ablate=micro,ablate=micro",
                     "x,campaign.push_offset=3,campaign.push_offset=4", "../x",
                     "x,planner=external", "x,ablate=xx", "x,free=9"):
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                e.parse_arm(spec, FAKE)

    def test_leakage_and_bounds(self):
        for flags in (["--holdout-seed", "8"], ["--train-seed", "1", "1"], ["--train-seed", "0"],
                      ["--candidate", "dup,fronts.gate_risk_pct=150,economy.reserve_calm=1700"],
                      ["--candidate", "dup,free=4"],
                      ["--candidate", "plain,fronts.gate_risk_pct=1"], ["--frames", "161"], ["--run"],
                      ["--run", "--allow-training", "--out", "."],
                      ["--run", "--allow-training", "--out", ".", "--judge-revision", "a"*40],
                      ["--side", *map(str, range(10)), "--enemy-side", *map(str, range(10)),
                       "--map", *e.league.MAPS]):
            with self.subTest(flags=flags), self.assertRaises(ValueError):
                e.parse(argv() + flags)

    def test_plan_only(self):
        with patch.object(e.subprocess, "run", side_effect=AssertionError), contextlib.redirect_stdout(io.StringIO()):
            e.execute(*e.parse(argv()))

    def test_flags_and_seats(self):
        a, arms = e.parse(argv() + ["--opponent", "script"])
        for shroud in (True, False):
            cmd = e.command(a, arms[1], [7], shroud, Path("unused"))
            self.assertEqual(cmd[cmd.index("--seat")+1], "both")
            self.assertIn("--shroud" if shroud else "--no-shroud", cmd)
            self.assertEqual(cmd.count("--tune"), 2)
        key = ("PCOFDUNE.MAP", 6, 0, "script", 7, True, False)
        c = cfg(key, arms[1])
        e.validate_config(c, key, arms[1], a)
        for delta in (dict(intervalFrames=8), dict(shroud=True), dict(lineup=list(reversed(c["lineup"])))):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                e.validate_config(c | delta, key, arms[1], a)
        c["bots"]["script"]["args"] += ["--tune", "fronts.gate_risk_pct=150"]
        with self.assertRaises(ValueError):
            e.validate_config(c, key, arms[1], a)

    def test_provenance(self):
        a, _ = e.parse(argv())
        a.judge_revision = "a"*40
        info = dict(sha256={k: "0"*64 for k in ("bot", "judge", "host")}, judge_revision="a"*40,
                    shroud=False, fog_of_war=False)
        ok = e.digest_manifest(info, a, False)
        self.assertNotEqual(ok, e.digest_manifest(info | dict(sha256=info["sha256"] | {"host": "1"*64}), a, False))
        for d in (dict(judge_revision=None), dict(shroud=True), dict(fog_of_war=True), dict(sha256={})):
            with self.subTest(d=d), self.assertRaises(ValueError):
                e.digest_manifest(info | d, a, False)

    def test_bad_rows(self):
        a, arms = e.parse(argv())
        keys = e.keys(a, [7], False)
        rows = [summary(k, i, arms[0]) for i, k in enumerate(sorted(keys))]
        self.assertEqual(len(e.index_rows(rows, keys, arms[0], False)), 2)
        for delta in (dict(swap=False), dict(seed=9), dict(planner="sss"), dict(outcome="oops"),
                      dict(swap=1), dict(index=0)):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                e.index_rows([rows[0], rows[1] | delta], keys, arms[0], False)
        with self.assertRaises(ValueError):
            e.index_rows(rows[:1], keys, arms[0], False)

    def test_file_limit(self):
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "data.json"
            p.write_bytes(b'{"a":1}')
            with self.assertRaises(ValueError):
                e.read(p, 6)
            self.assertEqual(e.read(p, 7), {"a": 1})


class InferenceTests(unittest.TestCase):
    def test_denominators(self):
        rows = [dict(outcome=k) for k in e.OUTCOMES]
        rows[0]["diags"] = dict(opportunities=5, submitted=2, verified=0)
        rows[-1]["diags"] = dict(verified=33)
        s = e.stats(rows)
        self.assertEqual((s["valid"], s["excluded"], s["win_rate"]), (4, 3, 0.25))
        self.assertEqual(s["diagnostics"]["verified"], dict(role="verified", total=0, reported_games=1, positive_games=0))
        self.assertNotIn("triggered", s["diagnostics"])
        self.assertEqual(s["descriptive_wilson95"], [0.0456, 0.6994])
        self.assertIsNone(e.stats(rows[4:])["win_rate"])
        with self.assertRaises(ValueError):
            e.stats([dict(outcome="win", diags=dict(verified=-1))])

    def test_event_roles(self):
        for name, role in (("spy_claim", "trigger"), ("tank_sheltered", "observed_state_change"),
                           ("evasion_offset_observed", "observed_state_change"), ("sortie_near_pad", "unclassified"),
                           ("release_unconfirmed", "interruption"), ("sortie_expired", "interruption"),
                           ("drone_contact_lost", "interruption"), ("ranked_arrival_after_spy", "unclassified")):
            self.assertEqual(e.event_role("skill_" + name), role)

    def test_paired_clusters(self):
        a, _ = e.parse(argv())
        b = cells(a, range(1, 101), "timeout")
        x = cells(a, range(1, 101), "win")
        d = e.compare(b, x)
        self.assertEqual((d["seed_clusters"], d["pairs"], d["delta_win"]), (100, 400, 1))
        self.assertAlmostEqual(d["seed_hoeffding95"][0], 0.7283797, places=5)
        k = next(iter(x))
        x[k]["outcome"] = "invalid"
        self.assertEqual(e.compare(b, x)["pairs"], 399)
        self.assertIsNone(e.compare(b, x)["seed_hoeffding95"])
        del x[k]
        with self.assertRaises(ValueError):
            e.compare(b, x)

    def test_select(self):
        a, arms = e.parse(argv())
        train = {x.name: cells(a, [7], "loss") for x in arms}
        train["plain"] = cells(a, [7], "win")
        self.assertEqual(e.choose(arms, train), (arms[1], arms[0]))
        train["safe"] = cells(a, [7], "draw")
        self.assertEqual(e.choose(arms, train), (arms[1], arms[1]))
        self.assertEqual(e.choose(arms[:1]+arms[2:], train), (arms[2], arms[0]))
        train["base"] = cells(a, [7], "error")
        with self.assertRaises(ValueError):
            e.choose(arms, train)

    def test_opponent_forfeit_exclusion_across_stats_compare_choose_and_holdout(self):
        a, arms = e.parse(argv())
        # Stats & compare track opponent_forfeits separately without distorting valid rates.
        b = cells(a, [7, 8], "loss")
        x = cells(a, [7, 8], "win")
        keys = sorted(x)
        x[keys[0]] = dict(outcome="invalid", opponent_forfeit=True)
        st = e.stats(list(x.values()))
        self.assertEqual((st["valid"], st["excluded"], st["opponent_forfeits"]), (7, 1, 1))
        self.assertEqual(st["win_rate"], 1.0)
        cmp_only_opp = e.compare(b, x)
        self.assertEqual(cmp_only_opp["pairs"], 7)
        self.assertEqual(cmp_only_opp["opponent_forfeits"], 1)
        self.assertEqual(cmp_only_opp["counts"]["opponent_forfeits"], 1)
        self.assertTrue(cmp_only_opp["excluded_only_opponent_forfeits"])

        x[keys[1]] = dict(outcome="invalid", opponent_forfeit=False)
        cmp_mixed = e.compare(b, x)
        self.assertFalse(cmp_mixed["excluded_only_opponent_forfeits"])

        # choose() drops opponent-forfeit keys across ALL arms (preserving strict pairing).
        train = {arm.name: cells(a, [7, 8], "loss") for arm in arms}
        train["safe"] = cells(a, [7, 8], "win")
        train["safe"][keys[0]] = dict(outcome="invalid", opponent_forfeit=True)
        self.assertEqual(e.choose(arms, train), (arms[1], arms[1]))

        # Non-forfeit invalid still fails closed in choose().
        train_bad = {k: dict(v) for k, v in train.items()}
        train_bad["plain"][keys[1]] = dict(outcome="invalid", opponent_forfeit=False)
        with self.assertRaises(ValueError):
            e.choose(arms, train_bad)

        # All cells opponent forfeits -> 0 valid paired cells -> fails closed.
        train_all_opp = {
            arm.name: {k: dict(outcome="invalid", opponent_forfeit=True) for k in keys}
            for arm in arms
        }
        with self.assertRaises(ValueError):
            e.choose(arms, train_all_opp)

        # execute() allows holdout with opponent forfeits as long as >= 1 valid pair remains.
        with TemporaryDirectory() as tmp:
            a.out, a.run, a.allow_training = Path(tmp) / "opp_ok", True, True
            def run_opp(args, params, seeds, stage, pinned=None):
                data = {p.name: cells(a, seeds, "loss" if p.name == "base" else "win") for p in params}
                if stage == "holdout":
                    hk = next(iter(data["base"]))
                    data[params[1].name][hk] = dict(outcome="invalid", opponent_forfeit=True)
                return data, "id"
            with contextlib.redirect_stdout(io.StringIO()):
                e.execute(a, arms, run_opp)
            hold = e.read(a.out / "holdout.json")
            self.assertTrue(hold["complete"])
            self.assertEqual(hold["results"]["all"]["safe"]["paired"]["pairs"], 3)
            self.assertTrue(hold["results"]["all"]["safe"]["paired"]["excluded_only_opponent_forfeits"])

        # execute() fails closed if ALL holdout cells are opponent forfeits (0 valid pairs).
        with TemporaryDirectory() as tmp:
            a.out, a.run, a.allow_training = Path(tmp) / "opp_zero", True, True
            def run_all_opp(args, params, seeds, stage, pinned=None):
                if stage == "holdout":
                    return {
                        p.name: {k: dict(outcome="invalid", opponent_forfeit=True)
                                 for k in cells(a, seeds, "win")}
                        for p in params
                    }, "id"
                return {p.name: cells(a, seeds, "loss" if p.name == "base" else "win") for p in params}, "id"
            with self.assertRaises(ValueError):
                e.execute(a, arms, run_all_opp)
            self.assertFalse(e.read(a.out / "holdout.json")["complete"])

        # execute() still fails closed on Ares invalid without opponent_forfeit=True.
        with TemporaryDirectory() as tmp:
            a.out, a.run, a.allow_training = Path(tmp) / "ares_bad", True, True
            def run_ares_bad(args, params, seeds, stage, pinned=None):
                data = {p.name: cells(a, seeds, "loss" if p.name == "base" else "win") for p in params}
                if stage == "holdout":
                    hk = next(iter(data["base"]))
                    data[params[1].name][hk] = dict(outcome="invalid", opponent_forfeit=False)
                return data, "id"
            with self.assertRaises(ValueError):
                e.execute(a, arms, run_ares_bad)
            self.assertFalse(e.read(a.out / "holdout.json")["complete"])

    def test_lock_before_holdout(self):
        a, arms = e.parse(argv())
        with TemporaryDirectory() as tmp:
            a.out, a.run, a.allow_training = Path(tmp) / "fresh", True, True
            def fake(args, params, seeds, phase, pinned=None):
                if phase == "train":
                    self.assertEqual(seeds, [7, 8])
                    self.assertFalse((args.out / "locked.json").exists())
                    return {x.name: cells(a, seeds, "loss" if x.name=="base" else "win") for x in params}, "id"
                self.assertEqual(pinned, "id")
                self.assertEqual(seeds, [9])
                self.assertEqual(params, arms[:2])
                self.assertTrue((args.out / "locked.json").exists())
                return {x.name: cells(a, seeds, "win" if x.name=="base" else "loss") for x in params}, "id"
            with contextlib.redirect_stdout(io.StringIO()):
                e.execute(a, arms, fake)
            self.assertEqual(e.read(a.out/"locked.json")["policy_table"][0]["options"]["name"], "safe")
            self.assertEqual(e.read(a.out/"holdout.json")["results"]["all"]["safe"]["paired"]["delta_win"], -1)
            with self.assertRaises(FileExistsError):
                e.execute(a, arms, fake)

    def test_tampered_or_incomplete_holdout(self):
        for issue in ("changed-binary", "changed-lock", "error"):
            with self.subTest(issue=issue), TemporaryDirectory() as tmp:
                a, arms = e.parse(argv())
                a.out, a.run, a.allow_training = Path(tmp) / "trial", True, True
                def run(args, params, seeds, stage, pinned=None):
                    outcome = "win"
                    if stage == "holdout":
                        if issue == "changed-lock":
                            (args.out / "locked.json").write_text("{}")
                        if issue == "error":
                            outcome = "error"
                    key = "new" if issue == "changed-binary" and stage == "holdout" else "orig"
                    return {x.name: cells(a, seeds, outcome) for x in params}, key
                with self.assertRaises(ValueError):
                    e.execute(a, arms, run)
                report = a.out / "holdout.json"
                if issue == "error":
                    self.assertFalse(e.read(report)["complete"])
                else:
                    self.assertFalse(report.exists())

    def test_reject_invalid_train_and_recover(self):
        a, arms = e.parse(argv())
        with TemporaryDirectory() as tmp:
            a.out, a.run, a.allow_training = Path(tmp) / "bad", True, True
            def bad(args, params, seeds, phase, pinned=None):
                self.assertEqual(phase, "train")
                return {x.name: cells(a, seeds, "unverified") for x in params}, "id"
            with self.assertRaises(ValueError):
                e.execute(a, arms, bad)
            self.assertTrue((a.out/"train.json").is_file())
            self.assertFalse((a.out/"locked.json").exists())
            a.run = False
            with contextlib.redirect_stdout(io.StringIO()):
                e.execute(a, arms, bad)


class IntegrationTests(unittest.TestCase):
    def test_real_league_config_fake_judge(self):
        args, arms = e.parse(argv() + ["--opponent", "script"])
        arm = e.parse_arm("combo,ablate=micro,campaign.push_offset=2,nodes=77,style=economy,free=2",
                          FAKE)
        with TemporaryDirectory() as tmp:
            home = Path(tmp)
            args.judge = home / "RaArena.exe"
            args.judge_revision = "d"*40
            (home / "commit.txt").write_text("e"*40, encoding="ascii")
            with self.assertRaises(ValueError):
                e.preflight(args)
            (home / "commit.txt").write_text("d"*40, encoding="ascii")
            args.out = home
            def pretend_league(cmd, **kwargs):
                with patch.object(e.sys, "argv", cmd[2:]), patch.object(e.league, "ROOT", home), \
                        patch.object(e.league.registry, "load", return_value=FAKE):
                    opts = e.league.cli()
                opts.out.mkdir(parents=True)
                name = args.map[0]
                opts.maps = {name: {"source": "sample", "rules": "fixture"}}
                e.league.write(opts.out / (name + ".json"), opts.maps[name])
                e.league.write(opts.out / "inputs.json", dict(seat=opts.seat, interval=16,
                    nodes=opts.nodes, ablate=opts.ablate, tune=opts.tune, max_frames=opts.frames,
                    judge_revision=args.judge_revision, shroud=opts.shroud, fog_of_war=opts.fog,
                    sha256={k: "1"*64 for k in ("judge", "host", "bot")}))
                def pretend_judge(command, **kwargs):
                    output = Path(command[command.index("--out")+1])
                    output.mkdir()
                    e.league.write(output / "results.jsonl", dict(status="finished", reason="mock",
                        winner="p1", bots={"p1": "ares", "p2": "script"}, frames=[128], ordersByKind=[{}]))
                    return SimpleNamespace(returncode=0)
                with patch.object(e.subprocess, "run", side_effect=pretend_judge):
                    rows = [e.league.play(opts, (i, (name, opts.side[0], opts.enemy_side[0], "script",
                        opts.seed[0], bool(i), opts.planner[0], opts.free[0], opts.style[0]))) for i in range(2)]
                e.league.write(opts.out / "summary.json", dict(rows=rows))
                return SimpleNamespace(returncode=0)
            args.out = home / "runs"
            args.out.mkdir()
            with patch.object(e.subprocess, "run", side_effect=pretend_league), contextlib.redirect_stdout(io.StringIO()):
                data, _ = e.collect(args, [arms[0], arm], [7], "mock")
            self.assertEqual(e.report(data)["all"]["combo"]["paired"]["pairs"], 4)


if __name__ == "__main__":
    unittest.main()
