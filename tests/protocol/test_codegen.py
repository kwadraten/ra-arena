"""Check malformed definitions and output drift without writing into the checkout."""
import json
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import tomllib

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = Path("tools/protocol-codegen/generate.py")
SOURCE = Path("protocol/actions.toml")
SDK = Path("examples/cpp-sdk/ra_arena_bot.hpp")


class BaselineTests(unittest.TestCase):
    def test_sdk_entry_points(self):
        for name in ("examples/cpp-sdk/README.md", "examples/ladder/minimal-cpp-bot/README.md",
                     "docs/bot-protocol.md", "docs/vera-protocol.md", "protocol/generated/vr1.md"):
            source = ROOT / name
            links = re.findall(r"\[[^\]\n]+\]\(([^)]+)\)", source.read_text(encoding="utf-8"))
            self.assertTrue(links, name)
            for link in links:
                local = link.split("#")[0]
                if local and "://" not in local:
                    self.assertTrue((source.parent / local).exists(), (name, link))
        prompt = (ROOT / "examples/ladder/AGENT_PROMPT.md").read_text(encoding="utf-8")
        for entry in ("examples/cpp-sdk/arena.toml", "examples/cpp-sdk/README.md",
                      "examples/ladder/minimal-cpp-bot/"):
            self.assertIn(entry, prompt)
            self.assertTrue((ROOT / entry).exists())
        for name in ("protocol/profiles/cpp.md", "examples/moonbit-sdk/README.md"):
            guide = (ROOT / name).read_text(encoding="utf-8")
            for entry in ("arena.toml", "selftest.py"):
                self.assertIn(entry, guide)

    def test_worker_inventory(self):
        abi = json.loads((ROOT / "protocol/generated/wasm-abi.json").read_bytes())
        api = tomllib.loads((ROOT / "examples/moonbit-sdk/arena.toml").read_text(encoding="utf-8"))
        self.assertEqual(api["queries"], abi["queries"])
        support = abi["support"]
        for group in ("imports", "callbacks", "properties", "orders", "scopes", "name_kinds"):
            self.assertEqual(support[group].keys(), set(abi[group]))
        self.assertEqual(abi["orders"]["GuardArea"], abi["orders"]["Guard"])
        self.assertEqual(abi["orders"]["EjectBunker"], 15)
        self.assertEqual({k for k, v in support["imports"].items() if v["status"] != "blocked"},
                         {"frame", "get", "get_many", "find", "order", "random", "lookup", "name_of", "has_kind", "log"})
        self.assertEqual(support["properties"]["HealthPercent"]["source"], ["BotUnit.health"])
        for name in ("Health", "Strength"):
            self.assertEqual(support["properties"][name]["status"], "unsupported")
        self.assertEqual(support["callbacks"]["on_events"]["status"], "not_called")
        self.assertEqual(support["properties"]["GameMode"]["source"], ["GameModeInfo.modeClass"])
        self.assertEqual(support["properties"]["Placeable"]["status"], "filter_only")
        self.assertEqual(support["orders"]["TakeProduct"]["status"], "automatic")
        active = {abi["orders"][k]: (v.get("candidate"), v.get("request"), v.get("strategic"))
                  for k, v in support["orders"].items() if v["status"] == "conditional"}
        self.assertEqual(set(active), set(range(27)) - {15})
        self.assertEqual(support["orders"]["GuardArea"]["alias"], "Guard")
        self.assertEqual(support["orders"]["EjectBunker"]["status"], "refused")
        for group, rows in support.items():
            for name, row in rows.items():
                if row["status"] in {"blocked", "not_called", "unsupported", "refused"}:
                    self.assertTrue(row.get("reason"), (group, name))
        for name in ("Relation", "Visible", "ProductionQueued"):
            self.assertEqual(support["properties"][name]["status"], "filter_only")
        self.assertEqual(active[19], (None, "superweapon", None))
        self.assertEqual({n: active[n] for n in (0, 2, 3, 4, 6, 9, 12)}, {
            0: ("move", "move", "march"), 2: (None, "stop", None), 3: ("attack", None, None),
            4: ("attack_move", "attack_move", "attack_march"), 6: ("deploy", None, None),
            9: ("produce", None, None), 12: ("place", None, None),
        })

    def test_public_field_index(self):
        def spec(name):
            return tomllib.loads((ROOT / "protocol" / (name + ".toml")).read_text(encoding="utf-8"))

        fields = spec("types")["types"]["BotView"]["fields"]
        wire = spec("transport/view")
        self.assertEqual(set(wire["layout"]["BotView"]), {f["name"] for f in fields} - {"matchInfo", *wire["json_only"]["BotView"]})
        rows = (ROOT / "tests/protocol/README.md").read_text(encoding="utf-8").split("## 观测字段对照")[1]
        rows = [line.split("|") for line in rows.split("## ")[0].splitlines() if line.startswith("| `")]
        self.assertEqual([row[1].strip().strip("`") for row in rows], [f["name"] for f in fields])
        for row, field in zip(rows, fields):
            key = field["name"]
            minimum = "JSON" if key == "matchInfo" or key in wire["json_only"]["BotView"] else "VIEW" + str(wire["since"].get(key, 1))
            self.assertEqual(row[-2].strip(), minimum, key)

    def test_actor_and_wire_limits_are_independent(self):
        actions = tomllib.loads((ROOT / SOURCE).read_text(encoding="utf-8"))["parameterized"]
        wire = tomllib.loads((ROOT / "protocol/transport/vr1.toml").read_text(encoding="utf-8"))
        vectors = json.loads((ROOT / "tests/protocol/candidates.json").read_bytes())
        candidates = tomllib.loads((ROOT / SOURCE).read_text(encoding="utf-8"))["candidates"]
        self.assertCountEqual([row[0] for row in vectors], [row["name"] for row in candidates])
        self.assertEqual(len({a["name"] for a in actions}), 24)
        self.assertEqual(wire["capabilities_per_actor"], 19)
        self.assertEqual([sum(a["actor"] == kind for a in actions) for kind in ("unit", "building")], [19, 5])
        self.assertEqual({a["name"] for a in actions if a.get("terrain") == "sample_or_map"},
                         {"march", "attack_march", "march_path", "attack_march_path", "turret_fire", "fire_ground"})
        self.assertEqual({a["name"] for a in actions if a["shape"] == "path"},
                         {"march_path", "attack_march_path"})
        self.assertEqual(wire["reply"]["max_path_points"], 6)


class CodegenTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        vendor = Path("third_party/vera20k")
        abi = [vendor / file for file in (
            "crates/wasm-ext/abi/src/triggers.rs", "crates/wasm-ext/src/host.rs", "crates/wasm-ext/abi/src/lib.rs", "crates/wasm-ext/src/module.rs",
            "src/sim/command.rs", "src/sim/ext_state/mod.rs", "src/sim/ext_modules/mod.rs",
            "src/sim/ext_modules/props.rs", "src/sim/ext_modules/orders.rs", "src/skirmish_launch/bot_files.rs")]
        for file in [*abi, Path("engines/vera/host/src/view.rs"), Path("dotnet/Arena/NativeView.cs"),
                     Path("engines/vera/live-replay/src/engine.rs"), *Path("protocol").rglob("*.toml"), SDK, *SCRIPT.parent.glob("*.py"), SCRIPT.parent / "sdk.mbt.in"]:
            (self.root / file).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / file, self.root / file)

    def generate(self, *args):
        return subprocess.run([sys.executable, SCRIPT, *args], cwd=self.root, capture_output=True)

    def test_stale(self):
        self.assertEqual(self.generate().returncode, 0)
        self.assertEqual(self.generate("--check").returncode, 0)
        sdk = self.root / SDK
        original = sdk.read_bytes()
        for token in (b":march:", b"revision() const", b"build_act(const", b"std::string ready =",
                      b"inline int fail(", b"maxOrdersPerStep out of range", b"act reply exceeds"):
            changed = original.replace(token, b":stale:")
            self.assertNotEqual(changed, original)
            sdk.write_bytes(changed)
            self.assertNotEqual(self.generate("--check").returncode, 0)
            self.assertEqual(sdk.read_bytes(), changed)
            self.assertEqual(self.generate().returncode, 0)
            self.assertEqual(sdk.read_bytes(), original)

    def test_optional_field_rebuilds_all_bindings(self):
        self.assertEqual(self.generate().returncode, 0)
        by_file = {
            SDK: b"std::optional<std::int32_t> sample_count",
            Path("dotnet/Arena/BotTypes.g.cs"): b"int? SampleCount = null",
            Path("protocol/generated/rust/model.rs"): b"pub sample_count: Option<i32>",
            Path("examples/moonbit-sdk/model.mbt"): b"sample_count : Int?",
            Path("examples/cpp-sdk/arena.toml"): b'name = "sampleCount"',
        }
        original = {file: (self.root / file).read_bytes() for file in by_file}
        path = self.root / "protocol/types.toml"
        field = '  { name = "theater", type = "string" },'
        extra = '  { name = "sampleCount", type = "i32", optional = true, default = "null" },'
        path.write_text(path.read_text().replace(field, field + "\n" + extra), encoding="utf-8")
        stale = self.generate("--check")
        self.assertEqual(stale.returncode, 1, stale.stderr)
        self.assertEqual({Path(line) for line in stale.stdout.decode().splitlines()}, set(by_file))
        for file, before in original.items():
            self.assertEqual((self.root / file).read_bytes(), before)
        self.assertEqual(self.generate().returncode, 0)
        self.assertEqual(self.generate("--check").returncode, 0)
        for file, expected in by_file.items():
            self.assertIn(expected, (self.root / file).read_bytes(), file)

    def test_wasm_layout_and_signature_drift(self):
        crate = self.root / "third_party/vera20k/crates/wasm-ext"
        for file, old, new in [
            ("abi/src/lib.rs", "prop: i32, out: ptr", "prop: i64, out: ptr"),
            ("abi/src/lib.rs", '("frame", "() -> i32"),', '("frame", "() -> i32"), ("frame", "() -> i32"),'),
            ("abi/src/lib.rs", "Gone = 1,", "Gone = 0,"),
            ("abi/src/lib.rs", "target: le_i64(header, 8)", "target: le_i32(header, 8)"),
            ("abi/src/lib.rs", "owner: le_i64(header, 32)", "owner: le_i64(header, 40)"),
            ("abi/src/lib.rs", "vera:sim@1.0", "vera:sim@2.0"),
            ("src/host.rs", "bytes[8..].copy_from_slice(&next", "bytes[4..].copy_from_slice(&next"),
            ("src/host.rs", "count_out, &(total as i32)", "count_out, &(total as i64)"),
        ]:
            with self.subTest(file=file, old=old):
                path = crate / file
                original = path.read_text(encoding="utf-8")
                self.assertIn(old, original)
                path.write_text(original.replace(old, new, 1), encoding="utf-8")
                result = self.generate()
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn(b"Traceback", result.stderr)
                path.write_text(original, encoding="utf-8")

    def test_moonbit_page_buffers_follow_profile(self):
        self.assertEqual(self.generate().returncode, 0)
        policy = self.root / "protocol/profiles/wasm.toml"
        original = policy.read_text(encoding="utf-8")
        policy.write_text(original.replace("page_capacity = 32", "page_capacity = 17"), encoding="utf-8")
        stale = self.generate("--check")
        self.assertEqual(stale.returncode, 1)
        self.assertEqual(set(map(Path, stale.stdout.decode().splitlines())), {
            Path("examples/moonbit-sdk/sdk.mbt"), Path("examples/moonbit-sdk/arena.toml"),
            Path("protocol/generated/wasm-abi.json")})
        self.assertEqual(self.generate().returncode, 0)
        sdk = (self.root / "examples/moonbit-sdk/sdk.mbt").read_text(encoding="utf-8")
        self.assertEqual(sdk.count("[" + ", ".join(["0L"] * 17) + "]"), 2)
        self.assertIn("page.count <= 17", sdk)
        # Unfiltered (64 bytes) and one-clause (80 bytes) queries share one output buffer.
        for name, words in (("read_scope", 8), ("find_equal", 10), ("find_rect", 8), ("known_circle", 8), ("placement_page", 10)):
            body = sdk.split(f"fn {name}(", 1)[1].split("\n}", 1)[0]
            array = body.split("let query : FixedArray[Int64] = [", 1)[1].split("]", 1)[0]
            self.assertEqual(len(array.split(",")), words)
            self.assertIn("page_from(query)", body)
        self.assertIn("raw_find(query, query.length() * 8, out, 17, result)", sdk)
        self.assertEqual(sdk.count("raw_find(query,"), 1)
        self.assertEqual(self.generate("--check").returncode, 0)

    def test_match_fields_need_delivery_rules(self):
        path = self.root / "protocol/types.toml"
        field = '  { name = "role", type = "string" },'
        path.write_text(path.read_text(encoding="utf-8").replace(field, field + '\n  { name = "weather", type = "string" },'), encoding="utf-8")
        missing = self.generate()
        self.assertNotEqual(missing.returncode, 0)
        self.assertIn(b"MatchInfo delivery rule", missing.stderr)
        policy = self.root / "protocol/messages.toml"
        policy.write_text(policy.read_text(encoding="utf-8").replace('live = ["role"', 'live = ["weather", "role"'), encoding="utf-8")
        self.assertEqual(self.generate().returncode, 0)
        sender = self.root / "dotnet/Arena/PublicRuleCache.g.cs"
        self.assertIn("last.Weather == next.Weather", sender.read_text())

    def test_scenario_bounds_rebuild_both_readers(self):
        self.assertEqual(self.generate().returncode, 0)
        path = self.root / "protocol/transport/scenario.toml"
        path.write_text(path.read_text().replace("max_goals = 8", "max_goals = 7"), encoding="utf-8")
        stale = self.generate("--check")
        self.assertEqual(stale.returncode, 1, stale.stderr)
        self.assertEqual({Path(line) for line in stale.stdout.decode().splitlines()}, {
            Path("dotnet/Arena/ScenarioSchema.g.cs"), Path("protocol/generated/rust/scenario.rs")})
        self.assertEqual(self.generate().returncode, 0)
        self.assertIn("MaxGoals = 7", (self.root / "dotnet/Arena/ScenarioSchema.g.cs").read_text())
        self.assertIn("MAX_GOALS: usize = 7", (self.root / "protocol/generated/rust/scenario.rs").read_text())

    def test_types_and_messages(self):
        for file, old, new in [
            ("wasm/arena", "BotUnit.health", "BotUnit.cargo"),
            ("wasm/arena", "GameModeInfo.modeClass", "GameModeInfo.id"),
            ("wasm/arena", "Economy.credits", "Economy.privateCredits"),
            ("wasm/arena", "automatic = true", "automatic = false"),
            ("wasm/arena", 'request = "stop"', 'request = "missing"'),
            ("wasm/arena", "known_static_kind", "unknown_access"),
            ("wasm/arena", "[scopes]", "[other]\n[scopes]"),
            ("profiles/wasm", '"mode.modeClass" = 4252', ''),
            ("profiles/wasm", 'page_capacity = 32', 'page_capacity = true'),
            ("profiles/wasm", 'page_capacity = 32', 'page_capacity = 0'),
            ("profiles/wasm", 'arena = 4_398_046_511_104', 'arena = 1'),
            ("profiles/wasm", 'standalone = 4_000_000_000', 'standalone = -1'),
            ("profiles/wasm", 'revision = 4201', 'revision = 4998'),
            ("profiles/cpp", '"binary_grid", "binary_view"', '"binary_view", "binary_grid"'),
            ("profiles/cpp", 'current_tick', 'entire_round'),
            ("profiles/cpp", 'json_depth = 64', 'json_depth = 65'),
            ("profiles/cpp", 'actor_capabilities', 'all'),
            ("profiles/cpp", 'r:{tick}', 'r:0'),
            ("profiles/cpp", '"binary_grid", ', ''),
            ("profiles/wasm", 'revision = 4201', 'revision = 4400'),
            ("profiles/wasm", 'base = 100000\n', 'base = 500000\n'),
            ("profiles/wasm", 'deadlineFrame = 6', 'deadlineFrame = 0'),
            ("profiles/wasm", 'entries = 9', ''),
            ("profiles/wasm", '"Factory.Naval.Queued",', ''),
            ("profiles/wasm", '"random",', ''),
            ("profiles/wasm", '"random",', '"random", "random",'),
            ("profiles/wasm", 'revision = 4201', 'revision = 4200'),
            ("profiles/wasm", 'revision = 4201', 'revision = 4096'),
            ("profiles/wasm", 'revision = 4201', 'otherField = 4201'),
            ("profiles/wasm", '"currentOptions.bases" = 4232', ''),
            ("profiles/wasm", '"SeatHouse"', '"InvalidProperty"'),
            ("profiles/wasm", '"frame"', '"unknown_import"'),
            ("transport/rules", 'max_parts = 128', 'max_parts = 65536'),
            ("transport/view", 'matchInfo = "present"', 'matchInfo = "never"'),
            ("transport/view", 'human = 1', 'human = 2'),
            ("transport/view", 'endian = "little"', 'endian = "big"'),
            ("transport/view", '["tick", "frame"', '["tick", "tick"'),
            ("transport/grid", 'mask = "row_major_lsb"', 'mask = "invalid"'),
            ("transport/scenario", 'match_info_version = 1', 'match_info_version = 2'),
            ("transport/scenario", 'defense_version = 1', 'defense_version = true'),
            ("transport/scenario", 'max_goals = 8', 'max_goals = 9'),
            ("transport/scenario", '"capture"', '"script"'),
            ("transport/scenario", '"decision_frame"', '"logic_frame"'),
            ("types", 'match_info_version = 1', 'match_info_version = true'),
            ("types", 'states = "access"', 'states = "rules_state"'),
            ("types", '"partial"', '"pending"'),
            ("profiles/wasm", 'entries = 9', 'entries = true'),
            ("types", 'logic_frame', 'seconds'),
            ("types", 'model_construction', 'wire'),
            ("types", 'name = "powerDrain"', 'name = "powerOutput"'),
            ("types", 'type = "BotUnit[]"', 'type = "Unknown[]"'),
            ("types", 'type = "BotUnit[]"', 'type = "BotView[]"'),
            ("types", 'default = 1', 'default = "null"'),
            ("messages", 'expect = ["act", "error"]', 'expect = ["ready"]'),
            ("messages", 'tick = "current_observation"', 'tick = "last_completed"'),
            ("messages", 'batch_null = "protocol_error"', 'batch_null = "wait"'),
            ("messages", 'single_null = "refused"', 'single_null = "wait"'),
            ("messages", 'empty_array = "wait"', 'empty_array = "invalid"'),
            ("messages", '"ADOG", "CARRIER"', '"ADOG", "ADOG"'),
            ("messages", '"role", "currentOptions"', '"role", "role", "currentOptions"'),
            ("messages", '"map", "mode", "competitorSeats"', '"map", "mode"'),
            ("messages", 'missed_update = "full_snapshot"', 'missed_update = "delta"'),
            ("messages", 'first_revision = 1', 'first_revision = true'),
            ("messages", 'type_rules = "append_once"', 'type_rules = "replace"'),
            ("messages", 'chunk_bytes = 2048', 'chunk_bytes = 2049'),
            ("messages", 'max_parts = 512', 'max_parts = 513'),
            ("messages", 'reply_bytes = 16384', 'reply_bytes = -1'),
        ]:
            with self.subTest(file=file, old=old):
                path = self.root / f"protocol/{file}.toml"
                original = path.read_text(encoding="utf-8")
                path.write_text(original.replace(old, new, 1), encoding="utf-8")
                result = self.generate()
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn(b"Traceback", result.stderr)
                path.write_text(original, encoding="utf-8")

    def test_vr1_shared_layout(self):
        self.assertEqual(self.generate().returncode, 0)
        path = self.root / "protocol/transport/vr1.toml"
        source = path.read_text()
        path.write_text(source.replace('economy = ["p", "credits", "output", "drain"]',
                                       'economy = ["p", "credits", "drain", "output"]')
                        .replace("order = 1800", "order = 1750"))
        files = {Path("protocol/generated/vr1.md"): b"credits drain output",
                 Path("engines/vera/host/src/view.rs"): b"p\\t{credits}\\t{drain}\\t{output}",
                 Path("dotnet/Arena/NativeView.cs"): b'["p", var credits, var drain, var output]',
                 Path("dotnet/Arena/BotProtocol.g.cs"): b"int Order = 1750;"}
        stale = self.generate("--check")
        self.assertEqual(stale.returncode, 1, stale.stderr)
        self.assertEqual({Path(line) for line in stale.stdout.decode().splitlines()}, set(files))
        self.assertEqual(self.generate().returncode, 0)
        for file, token in files.items():
            self.assertIn(token, (self.root / file).read_bytes())
        self.assertEqual(self.generate("--check").returncode, 0)
        for file in files:
            target = self.root / file
            original = target.read_bytes()
            changed = original.replace(files[file], files[file].replace(b"credits", b"stale").replace(b"1750", b"1000"))
            target.write_bytes(changed)
            self.assertEqual(self.generate("--check").returncode, 1)
            self.assertEqual(target.read_bytes(), changed)
            self.assertEqual(self.generate().returncode, 0)
            self.assertEqual(target.read_bytes(), original)

    def test_vr1_order_limits(self):
        self.assertEqual(self.generate().returncode, 0)
        path = self.root / "protocol/transport/vr1.toml"
        path.write_text(path.read_text().replace("input_bytes = 16384", "input_bytes = 16385"))
        decoder = Path("engines/vera/host/src/protocol.gen.rs")
        stale = self.generate("--check")
        self.assertEqual(stale.returncode, 1, stale.stderr)
        self.assertEqual([Path(line) for line in stale.stdout.decode().splitlines()], [decoder, Path("protocol/generated/vr1.md")])
        self.assertEqual(self.generate().returncode, 0)
        self.assertIn("INPUT_CAP: u64 = 16385;", (self.root / decoder).read_text())

    def test_wire_errors(self):
        path = self.root / "protocol/transport/vr1.toml"
        original = path.read_text()
        for old, new in [('special_tail = ["type"]', 'special_tail = ["kind"]'),
                         ('"WAIT", "ORDER"', '"WAIT", "WAIT"'), ('"arg1", "arg2"', '"arg2", "arg1"'),
                         ('order = 1800', 'order = true'), ('unit = ["u"', 'unit = ["o"'),
                         ('"credits", "output"', '"credits", "credits"'), ('"veterancy"', '"unknown"'),
                         ('variant = "Move"', 'variant = "AttackMove"'),
                         ('scope = "Cell"', 'scope = "Unknown"'),
                         ('version = 6', 'version = 5'), ('name = "move"', 'name = "unknown"')]:
            with self.subTest(new=new):
                path.write_text(original.replace(old, new, 1))
                self.assertNotEqual(self.generate().returncode, 0)

    def test_invalid(self):
        original = (ROOT / SOURCE).read_text(encoding="utf-8")
        for old, new in [('schema = 1', 'schema = true'), ('"stop"', '"scatter"'),
                         ('"stop"', '"superweapon"'), ('"stop"', '"missing"'),
                         ('"self"', '"cell"'), ('"self"', '"unknown"'), ('actor =', 'other ='),
                         ('"own_building"', '"any"'), ('"sample_or_map"', '"unknown"'),
                         ('guard = "mobile"', 'guard = "offer"'), ('"current_tick"', '"any_tick"'),
                         ('"seat"', '"object"'), ('public = "force_attack"', 'public = "missing"')]:
            with self.subTest(new=new):
                (self.root / SOURCE).write_text(original.replace(old, new, 1), encoding="utf-8")
                result = self.generate()
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn(b"Traceback", result.stderr)
                self.assertFalse((self.root / "dotnet/Arena/BotProtocol.g.cs").exists())


if __name__ == "__main__":
    unittest.main()
