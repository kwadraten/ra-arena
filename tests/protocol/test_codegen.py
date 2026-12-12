"""Check malformed definitions and output drift without writing into the checkout."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = Path("tools/protocol-codegen/generate.py")
SOURCE = Path("protocol/actions.toml")
SDK = Path("examples/cpp-sdk/ra_arena_bot.hpp")


class CodegenTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for file in [SOURCE, SDK, Path("protocol/transport/vr1.toml"), *SCRIPT.parent.glob("*.py")]:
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
