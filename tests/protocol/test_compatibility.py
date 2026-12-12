"""Synthetic opening report tests. No game files or local receipts are used."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).resolve().parents[2] / "tools/wasm-compatibility.py"
MODULE = b"synthetic fixture"
SHA = hashlib.sha256(MODULE).hexdigest()


def native(target):
    return dict(version=1, suite=f"{target}-opening", moduleSha256=SHA, probeSha256="a"*64,
                frames=1600, seats=2, trained="E1", maxDeltaX=[3, 4], browserVersion="test",
                map="XMP02T2.MAP", seed=498121141)


def matrix():
    cases = []
    workers = ["wasmtime-appcontainer", "cpp-appcontainer"]
    for name, row, unit in [("battle", 1, "E1"), ("duel", 6, "ADOG"),
                            ("navalwar", 8, "GGI"), ("meatgrind", 7, "E1")]:
        for map_id in ("ab" if row in (1, 8) else "a"):
            ctx = dict(mode=f"yr:{name}", trained=unit, mapSha256=map_id*64, engine="e"*40,
                       rulesHash="f"*16, forcedOptionsSha256="c"*64,
                       timing=dict(mode="lockstep", noCpuLimit=False, botCpuMs=600),
                       effectiveMode=dict(namespace="yr", originalRow=row, unitCount=0),
                       bots=dict(Moon=dict(kind="wasm", sha256=SHA, workerKind=workers[0], workerSha256="1"*64),
                                 Cpp=dict(kind="cpp", sha256="2"*64)))
            runs = [dict(moonSeat=i+1, moonWaypoint=i, stateHash="0"*16, workers=workers if i == 0 else workers[::-1],
                         frames=2400, status="timeout", movementSeen=True, trainedTypes=[unit],
                         orders=[{}]*i + [dict(produce=1, move=1)] + [{}]*(1-i)) for i in range(2)]
            cases.append(dict(context=ctx, runs=runs))
    return dict(version=2, suite="mixed-opening", moduleSha256=SHA, hostSha256="4"*64, ranked=False,
                terminalVerified=False, replayVerifiedWithoutModule=True, cases=cases)


class Compatibility(unittest.TestCase):
    def check(self, valid=True, **sources):
        with tempfile.TemporaryDirectory() as folder:
            module = Path(folder) / "fixture.wasm"
            module.write_bytes(MODULE)
            cmd = [sys.executable, TOOL, "--module", module]
            for target, report in sources.items():
                path = Path(folder) / (target + ".json")
                path.write_text(json.dumps(report), encoding="utf-8")
                cmd.extend(["--" + target, path])
            p = subprocess.run(cmd, cwd=folder, capture_output=True, timeout=15)
            if valid:
                self.assertEqual(p.returncode, 0, p.stderr)
                summary = json.loads(p.stdout)
                self.assertFalse(summary["ratingEligible"])
                for target in ("desktop", "browser", "arena"):
                    self.assertEqual(summary["targets"][target]["status"],
                                     "passed" if target in sources else "untested")
            else:
                self.assertEqual(p.returncode, 2, p.stdout)
                self.assertFalse(p.stdout)
                self.assertNotIn(b"Traceback", p.stderr)

    def test_independent_targets(self):
        self.check(browser=native("browser"))
        self.check(desktop=native("desktop"), browser=native("browser"), arena=matrix())
        self.check(False, browser=native("desktop"))
        self.check(False, browser=native("browser"), desktop=dict(native("desktop"), moduleSha256="0"*64))
        self.check(False, desktop=dict(native("desktop"), maxDeltaX=[0, 5]))

    def test_unproven_opening(self):
        self.check(False, arena=dict(matrix(), replayVerifiedWithoutModule=False))
        self.check(False, arena=dict(matrix(), cases=matrix()["cases"][:-1]))
        for field, value in [("movementSeen", False), ("moonWaypoint", 1), ("trainedTypes", [])]:
            report = matrix()
            report["cases"][0]["runs"][0][field] = value
            self.check(False, arena=report)
        report = matrix()
        report["cases"][-1]["context"]["bots"]["Moon"]["workerSha256"] = "9"*64
        self.check(False, arena=report)


if __name__ == "__main__":
    unittest.main()
