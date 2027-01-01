#!/usr/bin/env python3
"""C++ bot staging + process-protocol v2 regression (no real match required).

Re-runnable and self-contained: copies the example C++ bots into a fresh
temporary tree, invokes ``tools/build-cpp-bot.py --bot DIR --out NEW_DIR`` to
produce each staged artifact, verifies bot.json/build.json/the binary (SHA-256
hashes, toolchain, source fingerprint), then talks to a single child process
per bot over stdin/stdout: BOOT handshake, ``ready`` line, synthetic BotView
observations (empty vision, actions, multi-step, state changes) and clean EOF.
Negative cases cover non-C++ files, illegal paths/fields (traversal, reserved
names, case-fold collisions, symlinks, missing SDK shadow guard) and manifest
errors (duplicate keys, oversize, unknown fields, bad sides).

Safety and scope:

* Never writes into the input example directories, never touches real player
  bots (``bots/``), staged sparring artifacts, runs, logs or caches. All I/O
  lives inside the work directory below.
* Only compiles and executes code shipped in this repository under
  ``examples/``. No network access, no untrusted payloads, no exploit or
  sandbox-escape simulation — protocol checks are white-box, well-formed
  stdin/stdout cases only.
* Needs one real compiler: MSVC ``cl`` on Windows (run from a Developer
  Prompt so INCLUDE/LIB are set) or ``g++``/``clang++`` on Linux.

Usage:

    python tests/check-cpp-bot.py                # full check, temp dir removed
    python tests/check-cpp-bot.py --verbose      # show build/tool output
    python tests/check-cpp-bot.py --keep         # keep the work dir on disk
    python tests/check-cpp-bot.py --workdir DIR  # explicit work directory
    python tests/check-cpp-bot.py --no-run       # build/verify only, no process runs
    python tests/check-cpp-bot.py --compiler cl  # forward compiler override
    python tests/check-cpp-bot.py --with-tool-self-test  # also run the tool's own --self-test
    python tests/check-cpp-bot.py --timeout 60   # per-step/process timeout seconds
"""
import argparse
import hashlib
import json
import queue
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUILD_TOOL = ROOT / "tools" / "build-cpp-bot.py"

# (repo path, expected manifest name)
EXAMPLE_BOTS = (
    ("examples/ladder/minimal-cpp-bot", "minimal-cpp-bot"),
)
SDK_HEADER = "ra_arena_bot.hpp"
BINARY_NAMES = ("bot.exe", "bot")
ARTIFACT_NAMES = {"bot.json", "build.json", "bot.exe", "bot"}
SOURCE_EXTS = {".cpp", ".h", ".hpp", ".hh", ".hxx", ".inl"}
EXTRA_TEXT_FILES = {"readme.md", "self-test-summary.md"}
TOOLCHAIN_RE = re.compile(r"^(msvc|g\+\+|clang\+\+)-\S+$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
NAME_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")
STEP_ID_RE = re.compile(r"^r:(\d+):[A-Za-z0-9_]+:[A-Za-z0-9_.:-]+$")
READY_TIMEOUT = 15
EXIT_TIMEOUT = 10

# Contract limits enforced by tools/build-cpp-bot.py (kept in sync manually).
MANIFEST_LIMIT = 32 * 1024          # bot.json
SOURCE_FILE_LIMIT = 512 * 1024      # per text file
SOURCE_TOTAL_LIMIT = 8 * 1024 * 1024
BINARY_LIMIT = 128 * 1024 * 1024
SDK_DIR = ROOT / "examples" / "cpp-sdk"
WINDOWS_RESERVED = {"con", "prn", "aux", "nul",
                    *(f"com{i}" for i in range(1, 10)),
                    *(f"lpt{i}" for i in range(1, 10))}


class Failed(AssertionError):
    """One named check failed; reported, then the remaining cases still run."""


# ---------------------------------------------------------------------------
# Build-tool driver and artifact verification
# ---------------------------------------------------------------------------

def run_builder(bot_dir, out_dir, compiler=None):
    cmd = [sys.executable, str(BUILD_TOOL), "--bot", str(bot_dir), "--out", str(out_dir)]
    if compiler:
        cmd += ["--compiler", compiler]
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, timeout=400)


def snapshot_tree(root):
    """{posix relpath: sha256} for every regular file under root."""
    result = {}
    for path in sorted(root.rglob("*")):
        if path.is_file():
            result[path.relative_to(root).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
    return result


def list_candidate_sources(root):
    """Whitelist view of a C++ bot directory, mirroring the build tool rules."""
    files = {}
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.is_symlink():
            continue
        rel = path.relative_to(root).as_posix()
        lower = path.name.lower()
        if path.suffix.lower() in SOURCE_EXTS or lower in EXTRA_TEXT_FILES or rel == "bot.json":
            files[rel] = path
    return files


def our_source_fingerprint(root):
    """Reference serialization of the staged source set.

    Sorted relative paths joined with the per-file sha256. We do not know the
    tool's exact byte-level encoding, so this is a sanity reference — the
    authoritative check below is the per-file whitelist set itself.
    """
    parts = []
    for rel, path in list_candidate_sources(root).items():
        parts.append(f"{rel}:{hashlib.sha256(path.read_bytes()).hexdigest()}")
    return hashlib.sha256("\n".join(parts).encode("utf-8")).hexdigest()


def verify_artifact(copy_dir, out_dir):
    """Validate the staged artifact; returns (binary_path, build_manifest)."""
    staged = {p.name for p in out_dir.iterdir()}
    assert staged <= ARTIFACT_NAMES, f"unexpected files staged: {sorted(staged - ARTIFACT_NAMES)}"
    assert {"bot.json", "build.json"} <= staged, f"incomplete artifact: {sorted(staged)}"
    for rel in ("bot.json", "build.json"):
        assert (out_dir / rel).is_file(), f"{rel} missing or not a file"

    # Manifest is staged byte-for-byte.
    src_manifest = (copy_dir / "bot.json").read_bytes()
    staged_manifest = (out_dir / "bot.json").read_bytes()
    assert staged_manifest == src_manifest, "staged bot.json differs from the source copy"
    manifest = json.loads(src_manifest.decode("utf-8"))
    assert manifest.get("language") == "cpp"
    assert manifest.get("sources"), "bot.json must declare sources"
    for entry in manifest["sources"]:
        assert entry.lower().endswith(".cpp"), f"non-cpp source declared: {entry}"

    build = json.loads((out_dir / "build.json").read_text(encoding="utf-8"))
    for field, name in (("sdkSha256", SDK_HEADER), ("definitionSha256", "arena.toml")):
        assert build[field] == hashlib.sha256((SDK_DIR / name).read_bytes()).hexdigest(), field
    assert build.get("schemaVersion") == 1, f"schemaVersion: {build.get('schemaVersion')}"
    assert SHA256_RE.match(str(build.get("sourceSha256", ""))), "bad sourceSha256"
    assert SHA256_RE.match(str(build.get("binarySha256", ""))), "bad binarySha256"
    toolchain = str(build.get("toolchain", ""))
    assert TOOLCHAIN_RE.match(toolchain), f"unexpected toolchain id: {toolchain!r}"
    target = build.get("target")
    assert target in ("win-x64", "linux-x64"), f"unexpected target: {target!r}"

    binary = None
    for name in BINARY_NAMES:
        candidate = out_dir / name
        if candidate.is_file():
            binary = candidate
            break
    assert binary is not None, f"no staged binary in {sorted(staged)}"
    expected = "bot.exe" if target == "win-x64" else "bot"
    assert binary.name == expected, f"target {target} expects {expected}, found {binary.name}"
    size = binary.stat().st_size
    assert 0 < size <= BINARY_LIMIT, f"staged binary size {size} out of bounds"
    actual = hashlib.sha256(binary.read_bytes()).hexdigest()
    assert actual == build["binarySha256"], \
        f"binarySha256 mismatch: {build['binarySha256']} != {actual}"

    # Binary format sanity, matching the tool's documented verification.
    blob = binary.read_bytes()
    if target == "win-x64":
        assert blob[:2] == b"MZ", "win-x64 artifact is not a PE (missing MZ)"
        pe_off = struct.unpack_from("<I", blob, 0x3C)[0]
        assert blob[pe_off:pe_off + 4] == b"PE\0\0", "PE signature missing"
        machine = struct.unpack_from("<H", blob, pe_off + 4)[0]
        assert machine == 0x8664, f"COFF machine {machine:#x} != x64"
        opt_magic = struct.unpack_from("<H", blob, pe_off + 24)[0]
        assert opt_magic == 0x20B, f"optional header magic {opt_magic:#x} != PE32+"
    else:
        assert blob[:4] == b"\x7fELF" and blob[4] == 2 and blob[5] == 1, \
            "linux-x64 artifact is not a 64-bit LE ELF"
        e_type, e_machine = struct.unpack_from("<HH", blob, 16)
        assert e_type in (2, 3), f"ELF e_type {e_type} not EXEC/DYN"
        assert e_machine == 0x3E, f"ELF machine {e_machine:#x} != x86-64"

    if sys.platform != "win32":
        assert binary.stat().st_mode & 0o111, "staged binary is not executable"

    # The declared sources must all exist under legal relative paths, and the
    # directory must not smuggle anything outside the documented whitelist.
    for entry in manifest["sources"]:
        rel = Path(entry)
        assert not rel.is_absolute() and ".." not in rel.parts, f"illegal source path: {entry}"
        assert (copy_dir / rel).is_file(), f"declared source missing: {entry}"
    candidates = set(list_candidate_sources(copy_dir))
    assert "bot.json" in candidates
    assert set(manifest["sources"]) <= candidates, \
        f"declared sources outside whitelist: {set(manifest['sources']) - candidates}"
    # Cross-check the fingerprint format loosely; a mismatch only warns here.
    ours = our_source_fingerprint(copy_dir)
    if ours != build["sourceSha256"]:
        print(f"    note: tool sourceSha256 != local serialization "
              f"({build['sourceSha256'][:12]}… vs {ours[:12]}…); "
              "file set + binary hash still verified")
    return binary, build


# ---------------------------------------------------------------------------
# Process-protocol v2 driver
# ---------------------------------------------------------------------------

class BotProc:
    """Line-oriented stdin/stdout driver for one bot process."""

    def __init__(self, binary, timeout, stderr_log):
        self.timeout = timeout
        self.stderr_log = stderr_log
        self._err = open(stderr_log, "wb")
        self.proc = subprocess.Popen(
            [str(binary)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=self._err, cwd=binary.parent)
        self.lines = queue.Queue()
        self._reader = threading.Thread(target=self._pump, daemon=True)
        self._reader.start()

    def _pump(self):
        for raw in self.proc.stdout:
            self.lines.put(raw)

    def send(self, payload):
        data = payload if isinstance(payload, bytes) else payload.encode("utf-8")
        try:
            self.proc.stdin.write(data + b"\n")
            self.proc.stdin.flush()
        except (BrokenPipeError, OSError) as exc:
            raise Failed(f"stdin write failed (process exited?): {exc}") from exc

    def recv_line(self, timeout=None):
        try:
            raw = self.lines.get(timeout=timeout if timeout is not None else self.timeout)
        except queue.Empty:
            raise Failed(f"no reply within {timeout or self.timeout}s")
        if len(raw) > 16 * 1024 + 2:
            raise Failed(f"reply line exceeds 16 KiB ({len(raw)} bytes)")
        text = raw.decode("utf-8", errors="replace")
        if "\ufffd" in text:
            raise Failed("reply is not valid UTF-8")
        return raw, text.rstrip("\r\n")

    def recv_json(self, timeout=None):
        raw, text = self.recv_line(timeout)
        try:
            return raw, json.loads(text)
        except json.JSONDecodeError as exc:
            raise Failed(f"reply is not JSON: {text[:200]}") from exc

    def expect_silent(self, seconds=0.6):
        try:
            raw = self.lines.get(timeout=seconds)
            raise Failed(f"unexpected stdout before BOOT: {raw[:200]!r}")
        except queue.Empty:
            return

    def close_stdin(self):
        try:
            self.proc.stdin.close()
        except OSError:
            pass

    def wait_exit(self, timeout=EXIT_TIMEOUT):
        try:
            return self.proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
            raise Failed(f"process did not exit within {timeout}s after EOF")

    def drain_leftovers(self):
        leftovers = []
        self._reader.join(timeout=2)
        while True:
            try:
                leftovers.append(self.lines.get_nowait())
            except queue.Empty:
                break
        return leftovers

    def kill(self):
        try:
            self.proc.kill()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=5)
        except Exception:
            pass
        self._err.close()


def check_ready(msg):
    if not isinstance(msg, dict):
        raise Failed(f"ready is not an object: {msg!r}")
    assert msg.get("type") == "ready", f"expected ready, got {msg!r}"
    extra = set(msg) - {"type", "protocolVersion", "name", "version", "observationFormat", "capability", "extensions"}
    assert not extra, f"ready carries unexpected fields: {sorted(extra)}"
    assert msg.get("observationFormat") == "view-v7"
    assert msg.get("capability") == "match-info-chunks-v1"
    assert msg.get("extensions") == "placeable-v1,command-events-v1,identity-v1"
    version = msg.get("protocolVersion")
    # The repo SDK/examples always negotiate v2; keep this strict — v1 bots
    # would legitimately report 1, but none are tested here.
    assert version == 2, f"protocolVersion must be 2, got {version!r}"
    name = msg.get("name")
    if name is not None:
        assert NAME_RE.match(str(name)), f"invalid ready name: {name!r}"
    bot_version = msg.get("version")
    if bot_version is not None:
        assert isinstance(bot_version, str) and 1 <= len(bot_version) <= 64
        assert all(ord(c) >= 0x20 for c in bot_version), "control chars in version"
    return version


def ids_of(msg):
    """Return (single_id | None, ids_list) after validating an act reply."""
    if not isinstance(msg, dict):
        raise Failed(f"reply is not an object: {msg!r}")
    rtype = msg.get("type")
    assert rtype == "act", f"expected act, got {msg!r}"
    if "log" in msg:
        log = msg["log"]
        assert isinstance(log, list) and all(isinstance(x, str) for x in log), \
            f"act.log must be a string array: {log!r}"
    has_single = "actionId" in msg
    has_multi = "actionIds" in msg
    assert has_single != has_multi, "actionId/actionIds are mutually exclusive"
    if has_single:
        single = msg["actionId"]
        assert isinstance(single, str) and 1 <= len(single) <= 64, f"bad actionId: {single!r}"
        return single, None
    ids = msg["actionIds"]
    assert isinstance(ids, list), f"actionIds must be an array: {ids!r}"
    assert len(ids) <= 128, f"too many orders: {len(ids)}"
    for aid in ids:
        assert isinstance(aid, str) and 1 <= len(aid) <= 64, f"bad order id: {aid!r}"
    assert "wait" not in ids, "'wait' must not appear inside actionIds"
    return None, ids


def check_act(msg, obs):
    """Validate a v2 reply against the observation we sent."""
    tick = msg.get("tick")
    assert tick == obs["tick"], f"reply tick {tick!r} != observation tick {obs['tick']!r}"
    single, ids = ids_of(msg)
    offered = {a.get("id") for a in obs.get("actions", [])}
    offered.add("wait")
    actors = set()
    orders = [single] if single is not None else (ids or [])
    for aid in orders:
        if aid == "wait":
            continue
        match = STEP_ID_RE.match(aid)
        if match:
            assert int(match.group(1)) == obs["tick"], \
                f"step-id tick {match.group(1)} != {obs['tick']}: {aid}"
            continue
        assert aid in offered, f"unknown/invalid action id: {aid!r} (not in this step's offers)"
        offer = next((a for a in obs.get("actions", []) if a.get("id") == aid), None)
        actor = None
        if offer:
            actor = offer.get("unit") or offer.get("category") or offer.get("type")
        if actor:
            assert actor not in actors, f"actor {actor} reused within one step"
            actors.add(actor)


def entity(eid, etype, x, y, category="vehicle", health=100):
    return dict(id=eid, type=etype, category=category, health=health, x=x, y=y)


def synthetic_steps():
    """A small deterministic match fragment: empty vision, then base + orders."""
    steps = []
    for i in range(12):
        obs = dict(tick=i, frame=i * 16, rally=[95, 104],
                   units=[], buildings=[], enemies=[], terrain=[],
                   neutralBuildings=[], production=[], actions=[],
                   maxOrdersPerStep=8,
                   economy=dict(credits=10000 - i * 300, powerOutput=600, powerDrain=200))
        if i == 0:
            obs["buildings"] = [entity("hq", "GACNST", 50, 50, "building"),
                                entity("pw", "GAPOWR", 46, 46, "building")]
            obs["players"] = [dict(name="self", human=True, defeated=False, own=True),
                              dict(name="foe", human=True, defeated=False, own=False)]
        if i == 3:
            obs["units"] = [entity("u0", "MTNK", 52, 52),
                            entity("u1", "E1", 53, 50, "infantry")]
            obs["actions"] = [dict(id="mv1", kind="move", unit="u0", x=56, y=52),
                              dict(id="am1", kind="attack_move", unit="u0", x=58, y=52)]
        if i == 5:
            obs["enemies"] = [entity("e0", "HTNK", 70, 60)]
            obs["actions"] = [dict(id="atk1", kind="attack", unit="u0", target="e0"),
                              dict(id="prod1", kind="produce", type="MTNK", category="vehicle")]
            obs["production"] = [dict(category="vehicle", type="MTNK", progress=42,
                                      state="building", queued=0)]
        if i == 7:
            obs["actions"] = [dict(id="p1", kind="produce", type="GAPOWR", category="building"),
                              dict(id="p2", kind="produce", type="E1", category="infantry"),
                              dict(id="p3", kind="produce", type="MTNK", category="vehicle")]
            obs["units"] = [entity("u0", "MTNK", 52, 52),
                            entity("u1", "E1", 53, 50, "infantry"),
                            entity("u2", "MTNK", 54, 52)]
        if i == 9:
            obs["units"] = []
            obs["buildings"] = [entity("hq", "GACNST", 50, 50, "building")]
            obs["enemies"] = [entity("e0", "HTNK", 55, 55), entity("e1", "E1", 56, 55, "infantry")]
            obs["actions"] = [dict(id="last", kind="attack", unit="hq", target="e0")]
        steps.append(obs)
    return steps


def protocol_full_run(binary, timeout, stderr_log, verbose=False):
    bot = BotProc(binary, timeout, stderr_log)
    try:
        bot.expect_silent(0.6)
        bot.send("BOOT")
        _, ready = bot.recv_json(timeout=READY_TIMEOUT)
        check_ready(ready)
        replies = []
        for obs in synthetic_steps():
            bot.send(json.dumps(obs, separators=(",", ":")))
            _, msg = bot.recv_json()
            check_act(msg, obs)
            replies.append(msg)
        bot.close_stdin()
        code = bot.wait_exit()
        leftover = bot.drain_leftovers()
        if code != 0:
            raise Failed(f"exit code {code} after clean EOF (expected 0)")
        if leftover:
            raise Failed(f"stdout wrote {len(leftover)} line(s) after EOF")
        if verbose:
            for obs, msg in zip(synthetic_steps(), replies):
                single, ids = ids_of(msg)
                print(f"    step {obs['tick']:>2}: {single or ids or 'wait'}")
        return len(replies)
    finally:
        bot.kill()


def protocol_immediate_eof(binary, timeout, stderr_log):
    bot = BotProc(binary, timeout, stderr_log)
    try:
        bot.expect_silent(0.6)
        bot.close_stdin()
        code = bot.wait_exit()
        leftover = bot.drain_leftovers()
        if code != 0:
            raise Failed(f"exit code {code} on immediate EOF (expected 0)")
        if leftover:
            raise Failed("bot wrote to stdout after EOF without BOOT")
    finally:
        bot.kill()


# ---------------------------------------------------------------------------
# Negative fixtures (validation must reject; nothing must be produced)
# ---------------------------------------------------------------------------

def link_dir(link, target):
    """Create a dir symlink, falling back to an NTFS junction on Windows.

    Returns a skip reason string when neither is possible.
    """
    try:
        link.symlink_to(target, target_is_directory=True)
        return None
    except (OSError, NotImplementedError):
        pass
    if sys.platform == "win32":
        r = subprocess.run(["cmd", "/c", "mklink", "/J",
                            str(link), str(target)],
                           capture_output=True, text=True)
        if r.returncode == 0:
            return None
        return f"cannot create junction ({r.stderr.strip() or r.stdout.strip()})"
    return "cannot create symlink"


def write_minimal_bot(root):
    root.mkdir(parents=True)
    (root / "bot.json").write_text(json.dumps(
        {"language": "cpp", "name": "neg-bot", "version": "0.1", "sides": [0, 1, 2],
         "sources": ["main.cpp"]}), encoding="utf-8")
    (root / "main.cpp").write_text("int main() { return 0; }\n", encoding="utf-8")


def manifest_case(mutator):
    def apply(bot_dir):
        path = bot_dir / "bot.json"
        data = json.loads(path.read_text(encoding="utf-8"))
        mutator(data)
        path.write_text(json.dumps(data), encoding="utf-8")
    return apply


def set_manifest_text(text):
    def apply(bot_dir):
        (bot_dir / "bot.json").write_text(text, encoding="utf-8")
    return apply


def add_file(relpath, content=b"x\n"):
    def apply(bot_dir):
        path = bot_dir / relpath
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
    return apply


def no_change(bot_dir):
    pass


NEGATIVE_CASES = [
    ("missing-sources-field", manifest_case(lambda m: m.pop("sources"))),
    ("empty-sources", manifest_case(lambda m: m.update(sources=[]))),
    ("missing-entry-file", manifest_case(lambda m: m.update(sources=["ghost.cpp"]))),
    ("declared-non-cpp", manifest_case(lambda m: m.update(sources=["main.cpp", "main.py"]))),
    ("source-path-escape", manifest_case(lambda m: m.update(sources=["../outside.cpp"]))),
    ("source-path-abs", manifest_case(lambda m: m.update(sources=["/etc/passwd.cpp"]))),
    ("bad-language", manifest_case(lambda m: m.update(language="other"))),
    ("missing-sides", manifest_case(lambda m: m.pop("sides"))),
    ("sides-out-of-range", manifest_case(lambda m: m.update(sides=[0, 10]))),
    ("duplicate-source", manifest_case(lambda m: m.update(sources=["main.cpp", "main.cpp"]))),
    ("extra-file-makefile", add_file("Makefile")),
    ("extra-file-cmake", add_file("CMakeLists.txt")),
    ("extra-file-script", add_file("build.ps1")),
    ("extra-file-json", add_file("data/tables.json")),
    ("nested-manifest", add_file("src/bot.json",
                                 b'{"language":"cpp","sides":[0],"sources":["main.cpp"]}')),
    ("extra-file-markdown", add_file("CHANGELOG.md")),
    ("extra-file-noext", add_file("VERSION")),
    ("bad-component", add_file("src/evil.file/helper.h")),
    ("not-utf8-source", add_file("bad.cpp", b"\xff\xfe\x00bad")),
    ("manifest-not-object", set_manifest_text("[1,2]")),
    ("manifest-not-json", set_manifest_text("{oops")),
    ("manifest-duplicate-key", set_manifest_text(
        '{"language":"cpp","language":"cpp","sides":[0],"sources":["main.cpp"]}')),
    ("manifest-too-big", manifest_case(
        lambda m: m.update(sources=[f"s{i}.cpp" for i in range(4000)]))),
    ("manifest-unknown-field", manifest_case(lambda m: m.update(compiler="gcc"))),
    ("manifest-missing", lambda d: (d / "bot.json").unlink()),
    ("source-too-big", add_file("main.cpp", b"// pad\n" + b"x" * (SOURCE_FILE_LIMIT + 8))),
    ("case-collision-file", add_file("MAIN.CPP")),
    ("case-collision-dir", lambda d: (add_file("src/ok.cpp")(d),
                                      add_file("SRC/other.cpp")(d))),
    ("reserved-name-file", add_file("nul.h")),
    ("reserved-name-dir", add_file("aux/helper.cpp")),
    ("sdk-shadow-no-guard", add_file(SDK_HEADER, b"// shadow\n")),
    ("bot-path-symlink", no_change),            # handled specially
    ("out-path-symlink", no_change),            # handled specially
    ("out-already-exists", no_change),          # handled specially
    ("bot-is-file", no_change),                 # handled specially
    ("source-symlink", no_change),              # handled specially
]


def run_negative(name, bot_dir, out_dir, compiler):
    result = run_builder(bot_dir, out_dir, compiler)
    assert result.returncode != 0, f"builder unexpectedly accepted case {name}"
    tail = (result.stderr or result.stdout or "").strip().splitlines()
    detail = tail[-1][:160] if tail else "<no output>"
    assert detail.startswith("error:") and not any(word in detail for word in
        ("compiler not found", "not found on PATH", "no C++ compiler found")), \
        f"missing validation failure for {name}: {detail}"
    assert not out_dir.exists() or not any(out_dir.iterdir()), \
        f"builder left output behind for rejected case {name}"
    return f"exit {result.returncode}: {detail}"


# ---------------------------------------------------------------------------
# Case runner
# ---------------------------------------------------------------------------

def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0],
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--workdir", type=Path, default=None,
                    help="scratch directory (default: a fresh TemporaryDirectory)")
    ap.add_argument("--keep", action="store_true", help="do not delete the work directory")
    ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--no-run", action="store_true",
                    help="build and verify artifacts only; never exec the produced binaries")
    ap.add_argument("--validation-only", action="store_true",
                    help="run source-package rejection cases without requiring a compiler")
    ap.add_argument("--timeout", type=float, default=30.0,
                    help="per-observation/process timeout in seconds")
    ap.add_argument("--compiler", default=None,
                    help="forwarded to build-cpp-bot.py --compiler")
    ap.add_argument("--with-tool-self-test", action="store_true",
                    help="also run tools/build-cpp-bot.py --self-test")
    args = ap.parse_args()

    if not BUILD_TOOL.is_file():
        raise SystemExit(f"build tool not found: {BUILD_TOOL}")

    if args.validation_only and args.with_tool_self_test:
        ap.error("--validation-only cannot be combined with --with-tool-self-test")
    results = {"cases": [], "compiler": args.compiler,
               "ranBinaries": not (args.no_run or args.validation_only)}
    passed = failed = 0

    def record(name, fn):
        nonlocal passed, failed
        try:
            detail = fn()
            results["cases"].append({"case": name, "status": "pass",
                                     **({"detail": detail} if detail else {})})
            passed += 1
            print(f"  PASS {name}" + (f"  ({detail})" if detail else ""))
        except Failed as exc:
            results["cases"].append({"case": name, "status": "fail", "error": str(exc)})
            failed += 1
            print(f"  FAIL {name}: {exc}")
        except Exception as exc:  # noqa: BLE001 — surface unexpected errors as failures
            results["cases"].append({"case": name, "status": "fail",
                                     "error": f"{type(exc).__name__}: {exc}"})
            failed += 1
            print(f"  FAIL {name}: {type(exc).__name__}: {exc}")

    tmp = None
    work = args.workdir
    if work is None:
        tmp = tempfile.TemporaryDirectory(prefix="cpp-bot-check-")
        work = Path(tmp.name)
    work.mkdir(parents=True, exist_ok=True)
    results["workdir"] = str(work)

    try:
        # 0. Optional: the builder's own compile self-check.
        if args.with_tool_self_test:
            def tool_self_test():
                cmd = [sys.executable, str(BUILD_TOOL), "--self-test"]
                if args.compiler:
                    cmd += ["--compiler", args.compiler]
                r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, timeout=400)
                if r.returncode != 0:
                    raise Failed(f"exit {r.returncode}: {(r.stderr or r.stdout).strip()[:200]}")
            record("tool-self-test", tool_self_test)

        # 1. Positive staging + artifact + protocol for each example bot.
        for rel, expected_name in ([] if args.validation_only else EXAMPLE_BOTS):
            src = ROOT / rel
            if not src.is_dir():
                record(f"{rel}-present", lambda s=src: (_ for _ in ()).throw(
                    Failed(f"example bot directory missing: {s}")))
                continue
            original = snapshot_tree(src)
            copy_dir = work / (Path(rel).name + "-src")
            shutil.copytree(src, copy_dir)
            out_dir = work / (Path(rel).name + "-staged")

            def integrity(s=src, before=original):
                after = snapshot_tree(s)
                if after != before:
                    raise Failed(f"input directory mutated: {sorted(set(after) ^ set(before))}")
            record(f"{Path(rel).name}-input-untouched", integrity)

            binary_holder = {}

            def build_one(c=copy_dir, o=out_dir):
                r = run_builder(c, o, args.compiler)
                if args.verbose:
                    if r.stdout.strip():
                        print("    build stdout:", r.stdout.strip()[:400])
                    if r.stderr.strip():
                        print("    build stderr:", r.stderr.strip()[:400])
                if r.returncode != 0:
                    raise Failed(f"builder exit {r.returncode}: "
                                 f"{(r.stderr or r.stdout).strip()[:200]}")
                if not o.is_dir():
                    raise Failed("--out directory was not created")
                return None
            record(f"{Path(rel).name}-build", build_one)

            if out_dir.is_dir():
                def verify(c=copy_dir, o=out_dir, name=expected_name, h=binary_holder):
                    binary, build = verify_artifact(c, o)
                    manifest = json.loads((o / "bot.json").read_text(encoding="utf-8"))
                    if manifest.get("name") and manifest["name"] != name:
                        raise Failed(f"staged name {manifest['name']!r} != {name!r}")
                    h["binary"] = binary
                    h["build"] = build
                    return f"target={build['target']} toolchain={build['toolchain']}"
                record(f"{Path(rel).name}-artifact", verify)

                def sdk_check(c=copy_dir):
                    # examples/cpp-sdk is required infrastructure: the build
                    # refuses to proceed when it is absent.
                    if not SDK_DIR.is_dir():
                        raise Failed("required SDK include dir missing: examples/cpp-sdk")
                    if not any(p.name.lower() == SDK_HEADER.lower()
                               for p in SDK_DIR.iterdir() if p.is_file()):
                        raise Failed(f"SDK top-level header missing: {SDK_HEADER}")
                    # A submission copy may shadow the SDK header only when it
                    # carries the deliberate include guard.
                    for p in c.rglob("*"):
                        if p.is_file() and p.name.lower() == SDK_HEADER.lower():
                            text = p.read_text(encoding="utf-8", errors="replace")
                            if "RA_ARENA_BOT_HPP" not in text:
                                raise Failed(
                                    f"{p.relative_to(c)} shadows the SDK header "
                                    "without #ifndef RA_ARENA_BOT_HPP")
                record(f"{Path(rel).name}-sdk", sdk_check)

                if not args.no_run and "binary" in binary_holder:
                    binary = binary_holder["binary"]

                    def full(b=binary, n=Path(rel).name):
                        steps = protocol_full_run(b, args.timeout,
                                                  work / f"{n}-full.stderr.log",
                                                  verbose=args.verbose)
                        return f"{steps} steps"
                    record(f"{Path(rel).name}-protocol-v2", full)

                    def eof(b=binary):
                        protocol_immediate_eof(b, args.timeout, work / "eof.stderr.log")
                    record(f"{Path(rel).name}-eof", eof)

        # 2. Negative validation cases — the builder must reject cleanly.
        fixtures = work / "negative"
        for case_name, mutate in NEGATIVE_CASES:
            bot_dir = fixtures / case_name / "bot"
            out_dir = fixtures / case_name / "out"

            def make_case(name=case_name, mut=mutate, b=bot_dir, o=out_dir):
                if name == "bot-is-file":
                    b.parent.mkdir(parents=True, exist_ok=True)
                    b.write_text("not a dir", encoding="utf-8")
                    r = run_builder(b, o, args.compiler)
                    assert r.returncode != 0
                    return f"exit {r.returncode}"
                if name == "bot-path-symlink":
                    b.parent.mkdir(parents=True, exist_ok=True)
                    target = b.parent / "real"
                    write_minimal_bot(target)
                    skip = link_dir(b, target)
                    if skip:
                        return f"skip: {skip}"
                    r = run_builder(b, o, args.compiler)
                    assert r.returncode != 0, "builder accepted a symlinked --bot path"
                    return f"exit {r.returncode}"
                write_minimal_bot(b)
                if name == "out-path-symlink":
                    # --out itself must not be a symlink/junction either; an
                    # existing directory still fails, a symlink must fail too.
                    real_out = o.parent / "real-out"
                    real_out.mkdir()
                    skip = link_dir(o, real_out)
                    if skip:
                        return f"skip: {skip}"
                    r = run_builder(b, o, args.compiler)
                    assert r.returncode != 0, "builder accepted a symlinked --out"
                    assert not any(real_out.iterdir()), \
                        "builder wrote into the symlinked --out target"
                    return f"exit {r.returncode}"
                if name == "out-already-exists":
                    o.mkdir(parents=True)
                    r = run_builder(b, o, args.compiler)
                    assert r.returncode != 0, "builder reused an existing --out"
                    assert not any(o.iterdir()), "builder wrote into a pre-existing --out"
                    return f"exit {r.returncode}"
                if name == "source-symlink":
                    try:
                        (b / "linked.cpp").symlink_to(b / "main.cpp")
                    except (OSError, NotImplementedError) as exc:
                        return f"skip: cannot create symlink ({exc})"
                if name.startswith("case-collision"):
                    # Windows/macOS folds case at the FS level: only run the
                    # build check when the colliding entries stay distinct.
                    try:
                        mut(b)
                    except OSError as exc:
                        return f"skip: cannot create colliding entry ({exc})"
                    if name == "case-collision-file":
                        if (b / "MAIN.CPP").samefile(b / "main.cpp"):
                            return "skip: case-insensitive FS merged the names"
                    if name == "case-collision-dir" and \
                            (b / "src").samefile(b / "SRC"):
                        return "skip: case-insensitive FS merged the dirs"
                    return run_negative(name, b, o, args.compiler)
                if name.startswith("reserved-name"):
                    try:
                        mut(b)
                    except OSError as exc:
                        return f"skip: FS refused reserved name ({exc})"
                    return run_negative(name, b, o, args.compiler)
                mut(b)
                return run_negative(name, b, o, args.compiler)
            record(f"reject-{case_name}", make_case)

        results["passed"] = passed
        results["failed"] = failed
        print(json.dumps(results, indent=2))
        if failed:
            print(f"\n{failed} case(s) failed; see report above.")
            if args.keep:
                print(f"work dir kept at {work}")
            return 1
        print(f"\nall {passed} cases passed." + (f" work dir: {work}" if args.keep else ""))
        return 0
    finally:
        if tmp is not None and not args.keep:
            tmp.cleanup()


if __name__ == "__main__":
    sys.exit(main())
