"""Check malformed definitions and output drift without writing into the checkout."""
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
    def test_public_field_index(self):
        def spec(name):
            return tomllib.loads((ROOT / "protocol" / (name + ".toml")).read_text(encoding="utf-8"))

        fields = spec("types")["types"]["BotView"]["fields"]
        wire = spec("transport/view")
        self.assertEqual(set(wire["layout"]["BotView"]), {f["name"] for f in fields} - {"matchInfo"})
        rows = (ROOT / "tests/protocol/README.md").read_text(encoding="utf-8").split("## 观测字段对照")[1]
        rows = [line.split("|") for line in rows.split("## ")[0].splitlines() if line.startswith("| `")]
        self.assertEqual([row[1].strip().strip("`") for row in rows], [f["name"] for f in fields])
        for row, field in zip(rows, fields):
            key = field["name"]
            minimum = "JSON" if key == "matchInfo" else "VIEW" + str(wire["since"].get(key, 1))
            self.assertEqual(row[-2].strip(), minimum, key)

    def test_actor_and_wire_limits_are_independent(self):
        actions = tomllib.loads((ROOT / SOURCE).read_text(encoding="utf-8"))["parameterized"]
        wire = tomllib.loads((ROOT / "protocol/transport/vr1.toml").read_text(encoding="utf-8"))
        self.assertEqual(len({a["name"] for a in actions}), 19)
        self.assertEqual(wire["capabilities_per_actor"], 17)
        self.assertEqual([sum(a["actor"] == kind for a in actions) for kind in ("unit", "building")], [15, 4])
        self.assertEqual({a["name"] for a in actions if a.get("terrain") == "sample_or_map"},
                         {"march", "attack_march"})


class CodegenTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        vendor = Path("third_party/vera20k")
        abi = [vendor / file for file in (
            "crates/wasm-ext/abi/src/lib.rs", "crates/wasm-ext/src/module.rs",
            "src/sim/ext_state/mod.rs", "src/sim/ext_modules/mod.rs",
            "src/sim/ext_modules/orders.rs", "src/skirmish_launch/bot_files.rs")]
        for file in [*abi, *Path("protocol").rglob("*.toml"), SDK, *SCRIPT.parent.glob("*.py")]:
            (self.root / file).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / file, self.root / file)
        (self.root / "dotnet/Arena").mkdir(parents=True)
        (self.root / "engines/vera/host/src").mkdir(parents=True)

    def generate(self, *args):
        return subprocess.run([sys.executable, SCRIPT, *args], cwd=self.root, capture_output=True)

    def test_stale(self):
        self.assertEqual(self.generate().returncode, 0)
        self.assertEqual(self.generate("--check").returncode, 0)
        sdk = self.root / SDK
        changed = sdk.read_bytes().replace(b":march:", b":stale:")
        sdk.write_bytes(changed)
        self.assertNotEqual(self.generate("--check").returncode, 0)
        self.assertEqual(sdk.read_bytes(), changed)

    def test_types_and_messages(self):
        for file, old, new in [
            ("profiles/wasm", 'arena = 4_398_046_511_104', 'arena = 1'),
            ("profiles/wasm", 'standalone = 4_000_000_000', 'standalone = -1'),
            ("profiles/wasm", 'revision = 4201', 'revision = 4998'),
            ("profiles/cpp", '"binary_grid", "binary_view"', '"binary_view", "binary_grid"'),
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
            ("transport/view", 'human = 1', 'human = 2'),
            ("transport/view", 'endian = "little"', 'endian = "big"'),
            ("transport/view", '["tick", "frame"', '["tick", "tick"'),
            ("transport/grid", 'mask = "row_major_lsb"', 'mask = "invalid"'),
            ("types", 'name = "powerDrain"', 'name = "powerOutput"'),
            ("types", 'type = "BotUnit[]"', 'type = "Unknown[]"'),
            ("types", 'type = "BotUnit[]"', 'type = "BotView[]"'),
            ("types", 'default = 1', 'default = "null"'),
            ("messages", 'expect = ["act", "error"]', 'expect = ["ready"]'),
            ("messages", 'empty_array = "wait"', 'empty_array = "invalid"'),
            ("messages", '"ADOG", "CARRIER"', '"ADOG", "ADOG"'),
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

    def test_wire_errors(self):
        path = self.root / "protocol/transport/vr1.toml"
        original = path.read_text()
        for old, new in [('variant = "Move"', 'variant = "AttackMove"'),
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
                         ('"seat"', '"object"'), ('public = "force_attack"', 'public = "missing"')]:
            with self.subTest(new=new):
                (self.root / SOURCE).write_text(original.replace(old, new, 1), encoding="utf-8")
                result = self.generate()
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn(b"Traceback", result.stderr)
                self.assertFalse((self.root / "dotnet/Arena/BotProtocol.g.cs").exists())


if __name__ == "__main__":
    unittest.main()
