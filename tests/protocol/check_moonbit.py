"""Verify the standalone kit. Pass --worker PATH to also compile and execute it."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

root = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--worker", type=Path)
args = parser.parse_args()
with tempfile.TemporaryDirectory() as tmp:
    kit = Path(tmp)
    subprocess.run([sys.executable, root / "tools/protocol-codegen/generate.py",
                    "--package-moonbit", kit], check=True)
    hashes = json.loads((kit / "sha256.json").read_bytes())
    assert set(hashes) == {"selftest.py", "rules/moon.pkg", "rules/bot.mbt", "README.md", "moon.mod", "moon.pkg", "abi.mbt", "sdk.mbt", "arena.toml",
                           "minimal/moon.pkg", "minimal/bot.mbt", "opening/moon.pkg", "opening/bot.mbt", "bot.json", "observation.json", "modes.json", "defense.json", "expected.json"}
    for name, digest in hashes.items():
        assert hashlib.sha256((kit / name).read_bytes()).hexdigest() == digest
    api = tomllib.loads((kit / "arena.toml").read_text(encoding="utf-8"))
    model = tomllib.loads((root / "protocol/types.toml").read_text(encoding="utf-8"))
    for section in ("units", "states"):
        assert api[section] == model[section]
    assert api["profile"]["module"] == "vera:sim@1.0"
    assert api["profile"]["page_capacity"] == 32
    assert api["sizes"]["find_result"] == 16 and api["offsets"]["find_result"] == {"count": 0, "next": 8}
    assert api["properties"]["SeatHouse"] == 240
    for name in ("minimal", "opening", "rules"):
        config = (kit / name / "moon.pkg").read_text(encoding="utf-8")
        assert '"kind": "foreign_library"' in config and '"export-memory-name": "memory"' in config
    assert not set(api["imports"]).intersection({"set", "action", "var_get", "send_notify"})
    if args.worker:
        subprocess.run([sys.executable, kit / "selftest.py", "--worker", args.worker.resolve()],
                       check=True, timeout=150)
        wasm = kit / json.loads((kit / "bot.json").read_bytes())["path"]
        result = subprocess.run([args.worker.resolve(), wasm], cwd=kit, check=True, timeout=15,
                                input=b"BOOT\n" + (kit / "observation.json").read_bytes(), stdout=subprocess.PIPE)
        ready, act = map(json.loads, result.stdout.splitlines())
        assert ready["type"] == "ready" and ready["protocolVersion"] == 2
        assert act == json.loads((kit / "expected.json").read_bytes())
        from observation_chunks import check_parts
        check_parts([args.worker.resolve(), wasm], kit)
        sample = json.loads((kit / "observation.json").read_bytes())
        blocked = dict(sample, actions=[dict(kind="wait", id="wait")])
        data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in [blocked, dict(sample, tick=1, frame=1, actions=[dict(kind="deploy", id="a1_0", unit="u1")])])
        guarded = subprocess.run([args.worker.resolve(), wasm], cwd=kit, check=True, timeout=15,
                                 input=data, stdout=subprocess.PIPE)
        assert [json.loads(row)["actionIds"] for row in guarded.stdout.splitlines()[1:]] == [[], ["a1_0"]]
        print("Deployment passed", hashlib.sha256(wasm.read_bytes()).hexdigest())

        strategy = kit / "_build/wasm/release/build/opening/opening.wasm"
        options = dict(startingCredits=10000, unitCount=0, bases=True, techLevel=10, shortGame=True,
                       superWeapons=False, mcvRedeploy=False, allyChangeAllowed=False, buildOffAlly=True,
                       shroud=True, fogOfWar=False)
        for mode, row, dx in [("duel", 6, 5), ("navalwar", 8, -5), (None, None, 5)]:
            first = json.loads((kit / "observation.json").read_bytes())
            yard = dict(id="b1", x=10, y=10, type="GACNST", category="building")
            power = dict(yard, id="b2", type="GAPOWR", x=7)
            barracks = dict(yard, id="b3", type="GAPILE", y=6)
            unit = dict(id="u2", x=9, y=6, type="E1", category="infantry", capabilities=["move"])
            build = dict(first, tick=1, frame=16, units=[], buildings=[yard],
                         actions=[dict(id="a1_0", kind="produce", type="GAPOWR", category="building")])
            place = dict(build, tick=2, frame=528,
                         production=[dict(type="GAPOWR", category="building", state="ready", progress=100, queued=0)],
                         actions=[dict(id="a2_0", kind="place", type="GAPOWR", category="building", x=7, y=10)])
            move = dict(first, tick=3, frame=1024, units=[unit], buildings=[yard, power, barracks], actions=[])
            if mode:
                first["matchInfo"] = dict(revision=1, effectiveFrame=0, competitorSeats=2, role="competitor",
                    map=dict(name="XMP02T2.MAP", width=42, height=42, theater="SNOW", coordinates="rx-ry"),
                    mode=dict(domain="yr", id=mode, modeClass="ManBattle", originalRow=row),
                    initialOptions=options, currentOptions=options, rulesState="unknown", typeRules=[],
                    objectiveState="none", objectives=[])
            data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in [first, build, place, move])
            run = subprocess.run([args.worker.resolve(), strategy], input=data, stdout=subprocess.PIPE,
                                 check=True, timeout=15, cwd=kit)
            ready, *replies = map(json.loads, run.stdout.splitlines())
            assert ready["capability"] == "match-info-chunks-v1"
            expected = ["a0_0", "a1_0", "a2_0", f"r:3:move:u2:{9+dx}:6"]
            assert replies == [dict(type="act", tick=i, actionIds=[a]) for i, a in enumerate(expected)], replies
            if mode == "navalwar":
                # The five-cell destination is beach. Step back to known land,
                # or wait when the seat has no dry destination in either direction.
                for cells, ids in [("mngggg", ["r:3:move:u2:5:6"]), ("mffffg", [])]:
                    shore = dict(move, exploredTerrain=[dict(x=4, y=6, cells=cells)])
                    data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in [first, build, place, shore])
                    run = subprocess.run([args.worker.resolve(), strategy], input=data, stdout=subprocess.PIPE,
                                         check=True, timeout=15, cwd=kit)
                    assert json.loads(run.stdout.splitlines()[-1])["actionIds"] == ids, run.stdout
        examples = json.loads((kit / "modes.json").read_bytes())
        assert len(examples) == 4
        for sample, choice in zip(examples, (0, 1, 2, 0), strict=True):
            train = dict(sample, tick=1, frame=832, buildings=[yard, power, barracks], units=[],
                         actions=[dict(id=f"a1_{i}", kind="produce", type=code, category="infantry")
                                  for i, code in enumerate(("E1", "ADOG", "GGI"))])
            if sample["matchInfo"]["rulesState"] == "partial":
                train["matchInfo"] = dict(sample["matchInfo"], revision=2, baseRevision=1,
                                          effectiveFrame=832, typeRules=[], stockPrerequisitesMet=["ADOG", "E1", "GGI"])
            else:
                del train["matchInfo"]
            data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in [sample, train])
            run = subprocess.run([args.worker.resolve(), strategy], input=data, stdout=subprocess.PIPE,
                                 check=True, timeout=15, cwd=kit)
            _, deploy, trained = map(json.loads, run.stdout.splitlines())
            assert deploy["actionIds"] == ["a0_0"] and trained["actionIds"] == [f"a1_{choice}"], trained
        print("Strategy passed", hashlib.sha256(strategy.read_bytes()).hexdigest())

        probe = kit / "exploration"
        probe.mkdir()
        (probe / "moon.pkg").write_bytes((kit / "minimal/moon.pkg").read_bytes())
        (probe / "bot.mbt").write_bytes(Path(__file__).with_name("exploration.mbt").read_bytes())
        subprocess.run(["moon", "build", "--target", "wasm", "--release"], cwd=kit, check=True)
        explorer = kit / "_build/wasm/release/build/exploration/exploration.wasm"
        report = json.loads(subprocess.check_output([args.worker.resolve(), explorer, "--check"], timeout=15))
        assert report["module"] == api["profile"]["module"]
        assert "on_frame" in report["callbacks"] and set(report["imports"]) <= api["imports"].keys()
        assert not report["ignoredFunctionExports"]
        support = json.loads(subprocess.check_output([args.worker.resolve(), "--capabilities"], timeout=15))
        assert support["queries"] == api["queries"]
        for group, rows in api["support"].items():
            for row in rows:
                assert support["support"][group][row["name"]] == {k:v for k,v in row.items() if k != "name"}
        # Synthetic observations only. No assumption about stock launch support.
        for frame, mode in enumerate(("navalwar", "duel", "megawealth", "landrush", "future.mode", None), 800):
            item = dict(examples[1], frame=frame)
            if mode is None:
                del item["matchInfo"]
            else:
                item["matchInfo"] = dict(item["matchInfo"], effectiveFrame=frame,
                                         mode=dict(domain="example", id=mode, modeClass="ManBattle"))
            run = subprocess.run([args.worker.resolve(), explorer], input=b"BOOT\n" + json.dumps(item).encode() + b"\n",
                                 stdout=subprocess.PIPE, check=True, timeout=15, cwd=kit)
            assert json.loads(run.stdout.splitlines()[1])["actionIds"] == ["a0_0"], (mode, run.stdout)
        print("Shared class, open mode identifiers and missing extension passed")
        sample = json.loads((kit / "observation.json").read_bytes())
        sample["units"][0]["capabilities"] = ["stop"]
        sample["maxOrdersPerStep"] = 2
        data = b"BOOT\n" + b"".join(json.dumps(dict(sample, frame=f, tick=i)).encode() + b"\n"
                                  for i, f in enumerate((806, 807)))
        run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                             check=True, timeout=15, cwd=kit)
        _, conflict, recovered = map(json.loads, run.stdout.splitlines())
        assert conflict == dict(type="error", category="invalid_action", message="order_batch"), conflict
        assert recovered == dict(type="act", tick=1, actionIds=["r:1:stop:u1"]), recovered
        print("Conflicting actor batch rejected and next decision reset passed")
        sw = dict(sample, frame=808, tick=9, terrain=[], enemies=[dict(id="e1", x=1, y=1, owner="B")],
                  players=[dict(name="A", own=True, defeated=False, human=False, country="Americans"),
                           dict(name="B", own=False, defeated=False, human=True, country="British")],
                  superweapons=[dict(type="AmericanParaDropSpecial", target="cell")],
                  superweaponTimers=[dict(type="AmericanParaDropSpecial", state="ready", framesRemaining=0)])
        sw["units"][0]["capabilities"] = ["scatter"]
        data = b"BOOT\n" + json.dumps(sw).encode() + b"\n"
        run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                             check=True, timeout=15, cwd=kit)
        assert json.loads(run.stdout.splitlines()[1])["actionIds"] == [
            "r:9:superweapon:AmericanParaDropSpecial:110:73", "r:9:scatter:u1"], run.stdout
        print("Own grant lookup, timer, unseen destination and scatter passed")
        for cells, expected in [("i"*32 + "0fi", ["a0_0"]), ("2"*32 + "0f2", ["a0_0"]), ("f"*35, [])]:
            sample = json.loads((kit / "observation.json").read_bytes())
            sample["exploredTerrain"] = [dict(x=2, y=5, cells=cells)]
            data = b"BOOT\n" + json.dumps(sample).encode() + b"\n"
            run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                                 check=True, timeout=15, cwd=kit)
            assert len(run.stdout.splitlines()) == 2 and json.loads(run.stdout.splitlines()[1]).get("actionIds") == expected, run.stdout
        sample.update(tick=40, frame=640, exploredTerrain=[dict(x=2, y=5, cells="i22f202f2fi"),
                                                         dict(x=6, y=6, cells="222")],
                      actions=[dict(id="a40_0", kind="deploy", unit="u1")])
        run = subprocess.run([args.worker.resolve(), explorer], input=b"BOOT\n" + json.dumps(sample).encode() + b"\n",
                             stdout=subprocess.PIPE, check=True, timeout=15, cwd=kit)
        assert json.loads(run.stdout.splitlines()[1])["actionIds"] == ["a40_0"], run.stdout
        print("Known terrain pagination, water connectivity and batch reads passed")

        sample.update(tick=41, frame=656, actions=[dict(id="a41_0", kind="deploy", unit="u1")],
                      production=[
                          dict(category="defense", type="GAPILL", state="ready", progress=100, queued=0),
                          dict(category="infantry", type="E1", state="building", progress=48, queued=2),
                          dict(category="infantry", type="GGI", state="queued", progress=0, queued=3),
                          dict(category="vehicle", type="MTNK", state="paused", progress=37, queued=1),
                          dict(category="naval", type="DEST", state="building", progress=12, queued=0),
                          dict(category="aircraft", type="ORCA", state="queued", progress=0, queued=2)])
        run = subprocess.run([args.worker.resolve(), explorer], input=b"BOOT\n" + json.dumps(sample).encode() + b"\n",
                             stdout=subprocess.PIPE, check=True, timeout=15, cwd=kit)
        assert json.loads(run.stdout.splitlines()[1])["actionIds"] == ["a41_0"], run.stdout
        print("All six production categories passed")
        lit = dict(sample, tick=42, frame=672, actions=[dict(id="a42_0", kind="deploy", unit="u1")],
                   exploredTerrain=[dict(x=1, y=1, cells="g"), dict(x=511, y=511, cells="g")],
                   terrain=[dict(x=511, y=511, kind=5, gems=True, object="TREE", overlay="BRIDGE")])
        dark = dict(lit, tick=43, frame=688, actions=[dict(id="a43_0", kind="deploy", unit="u1")],
                    exploredTerrain=[dict(x=511, y=511, cells="0")], terrain=[])
        for hidden in (dark, dict(dark, terrain=lit["terrain"])):
            data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in [lit, hidden])
            run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                                 check=True, timeout=15, cwd=kit)
            assert [json.loads(line)["actionIds"] for line in run.stdout.splitlines()[1:]] == [
                ["a42_0"], ["a43_0"]], run.stdout
        print("Per-cell sight and dynamic sample expiry passed")

        for sample in examples:
            seq = [sample]
            if sample["matchInfo"]["rulesState"] == "partial":
                unlocked = dict(sample["matchInfo"], revision=2, baseRevision=1, effectiveFrame=16,
                                currentOptions=dict(sample["matchInfo"]["currentOptions"], mcvRedeploy=True),
                                typeRules=[], stockPrerequisitesMet=["E1"])
                seq.append(dict(sample, tick=1, frame=16, matchInfo=unlocked, buildings=[barracks],
                                actions=[dict(id="a1_0", kind="deploy", unit="u1")]))
            data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in seq)
            run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                                 check=True, timeout=15, cwd=kit)
            assert [json.loads(line)["actionIds"] for line in run.stdout.splitlines()[1:]] == [
                [f"a{i}_0"] for i in range(len(seq))], run.stdout
            if len(seq) == 2:
                # The skipped decision's metadata is included in a full replacement.
                restored = dict(unlocked, revision=3, effectiveFrame=32, typeRules=sample["matchInfo"]["typeRules"])
                del restored["baseRevision"]
                resumed = dict(seq[1], tick=2, frame=32, matchInfo=restored,
                               actions=[dict(id="a2_0", kind="deploy", unit="u1")])
                delta = dict(unlocked, revision=4, baseRevision=3, effectiveFrame=48)
                after = dict(resumed, tick=3, frame=48, matchInfo=delta,
                             actions=[dict(id="a3_0", kind="deploy", unit="u1")])
                data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in [sample, resumed, after])
                result = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                                        check=True, timeout=15, cwd=kit)
                assert [json.loads(line)["actionIds"] for line in result.stdout.splitlines()[1:]] == [
                    ["a0_0"], ["a2_0"], ["a3_0"]], result.stdout
        print("Room options, base price and live prerequisites passed")
        stages = json.loads((kit / "defense.json").read_bytes())
        data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in stages)
        run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                             check=True, timeout=15, cwd=kit)
        _, phase, hold = map(json.loads, run.stdout.splitlines())
        assert phase["actionIds"] == ["a0_0"] and hold["actionIds"] == ["a1_0"], run.stdout
        root = stages[0]["matchInfo"]["objectives"][0]
        stages[0]["matchInfo"]["objectives"] = [
            dict(root, id="s1", kind="any"), dict(root, id="s1g1", kind="score", publicTarget="150"),
            dict(root, id="s1g2", kind="capture", publicTarget="site1")]
        data = b"BOOT\n" + b"".join(json.dumps(v).encode() + b"\n" for v in stages)
        run = subprocess.run([args.worker.resolve(), explorer], input=data, stdout=subprocess.PIPE,
                             check=True, timeout=15, cwd=kit)
        _, phase, hold = map(json.loads, run.stdout.splitlines())
        assert phase["actionIds"] == ["a0_0"] and hold["actionIds"] == ["a1_0"], run.stdout
        print("Defense objective transition and compound goal reset passed")
