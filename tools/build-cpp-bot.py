#!/usr/bin/env python3
"""build-cpp-bot.py -- controlled C++ bot builder for RA Arena.

Usage:
    python tools/build-cpp-bot.py --bot DIR --out NEW_DIR [--compiler PATH_OR_NAME]
    python tools/build-cpp-bot.py --self-test [--compiler PATH_OR_NAME]

Builds a submitted C++20 bot directory into a staged artifact directory:

    NEW_DIR/
      bot.json     byte-identical copy of the input manifest
      bot.exe      target win-x64 (MSVC cl); named "bot" on linux-x64 (g++/clang++)
      build.json   {"schemaVersion":1,"target":"win-x64"|"linux-x64",
                    "sourceSha256":"<64hex>","binarySha256":"<64hex>",
                    "toolchain":"<msvc|g++|clang++>-<version>",
                    "sdkSha256":"<64hex>","definitionSha256":"<64hex>"}

Compiler: MSVC `cl` produces the win-x64 artifact with
`/nologo /std:c++20 /O2 /MT /EHsc /utf-8 /Zc:__cplusplus` (static CRT, so
bot.exe runs without the VC++ redistributable; /utf-8 makes source decoding
independent of the host code page; /Zc:__cplusplus makes the __cplusplus
macro honest). Each listed .cpp is compiled separately into .obj/N.obj and
then linked, so same-basename sources in different directories cannot
collide. `g++` / `clang++` produce the linux-x64 artifact with
`-std=c++20 -O2`. `--compiler` accepts an absolute path or a
PATH-resolvable name and overrides discovery; otherwise Windows looks for
`cl` (an activated MSVC environment with INCLUDE/LIB is required) and Linux
tries `g++` then `clang++`.

SDK: `examples/cpp-sdk` (repo-relative) is REQUIRED -- a build fails if it
is missing. Its top-level headers are added to the include path. A
submission file whose name case-insensitively matches an SDK header is
rejected as an attempt to override the official header, unless it carries
that header's own include-guard macro (a deliberate drop-in
self-implementation; functionally different replacements must simply use a
different name).

Compilation runs on a byte-for-byte snapshot copied into the output tree,
via subprocess with an argument list (never a shell), a fixed flag set, and
a per-command timeout. The manifest cannot inject flags, defines, or
build-script options: unknown manifest fields, duplicate JSON keys and
every non-source file are rejected, and path components may never start
with '-' or be Windows device names. Environment filtering is not
isolation: only an allow-list of variables (PATH, INCLUDE, LIB, LIBPATH,
TMP, TEMP, TMPDIR, SystemRoot, SYSTEMROOT, WINDIR) is forwarded to the
compiler, so option-injection variables such as CL, _CL_, LINK, _LINK_,
CFLAGS, CXXFLAGS, CPPFLAGS and LIBRARY_PATH cannot reach it; LC_ALL=C is
forced for deterministic diagnostics.

Output verification: the produced file is checked to be a PE32+ (win-x64)
or 64-bit little-endian ET_EXEC/ET_DYN ELF (linux-x64) targeting x86-64,
and must not exceed 128 MiB.

SECURITY: this script performs NO sandboxing. Compiling untrusted code runs
a full compiler on it, and the produced binary is arbitrary native code that
executes with the invoking user's rights, able to read/write anything that
user can. For production evaluation builds use an offline, disposable
(one-shot) build VM with no credentials or secrets; environment filtering
above is hygiene, not containment. --self-test compiles and runs a tiny
built-in probe through the same sanitized path; use it only to check that
the toolchain works.

Exit codes: 2 usage error, 1 validation/compile failure (stderr `error:`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

# ---------------------------------------------------------------------------
# Limits
# ---------------------------------------------------------------------------

MAX_FILE_BYTES = 512 * 1024          # single file (room for embedded weights)
MAX_TOTAL_BYTES = 8 * 1024 * 1024    # whole submission
MAX_BINARY_BYTES = 128 * 1024 * 1024
WINDOWS_STACK_RESERVE_BYTES = 8 * 1024 * 1024
MAX_FILE_COUNT = 256
MAX_MANIFEST_BYTES = 32 * 1024       # matches the bot.json size contract
MAX_PATH_BYTES = 240                 # relative path, ASCII
COMPILE_TIMEOUT_S = 300              # per compiler invocation
PROBE_TIMEOUT_S = 30
SELFTEST_RUN_TIMEOUT_S = 10

ALLOWED_SOURCE_EXTS = {".cpp", ".h", ".hpp", ".hh", ".hxx", ".inl"}
ALLOWED_DOC_NAMES = {"README.md", "self-test-summary.md"}  # case-sensitive
MANIFEST_NAME = "bot.json"
MANIFEST_FIELDS = {"language", "name", "version", "sides", "sources"}
COMPONENT_RE = re.compile(r"^[A-Za-z0-9_-]+$")
NAME_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")
MAX_VERSION_UNITS = 64
SNAPSHOT_DIRNAME = ".build-snapshot"
OBJ_DIRNAME = ".obj"

# Windows device names are reserved regardless of extension or host OS.
WINDOWS_RESERVED_NAMES = {
    "con", "prn", "aux", "nul",
    *(f"com{i}" for i in range(1, 10)),
    *(f"lpt{i}" for i in range(1, 10)),
}

REPO_ROOT = Path(__file__).resolve().parent.parent
SDK_INCLUDE = REPO_ROOT / "examples" / "cpp-sdk"

# Environment allow-list. Everything else is dropped, in particular the
# option-injection variables (CL, _CL_, LINK, _LINK_, CFLAGS, CXXFLAGS, ...).
ENV_WHITELIST = (
    "PATH",
    "INCLUDE",
    "LIB",
    "LIBPATH",
    "TMP",
    "TEMP",
    "TMPDIR",
    "SystemRoot",
    "SYSTEMROOT",
    "WINDIR",
)


class BuildError(Exception):
    """Validation or compile failure; reported as `error: <msg>` on stderr."""


# ---------------------------------------------------------------------------
# Path and file validation
# ---------------------------------------------------------------------------


def _is_reparse_or_link(path: Path) -> bool:
    """True if path is a symlink, junction, or other Windows reparse point."""
    if os.path.islink(path):
        return True
    try:
        st = path.lstat()
    except OSError:
        return True
    # FILE_ATTRIBUTE_REPARSE_POINT covers junctions and other reparse tags
    # that islink() does not catch on Windows.
    return bool(getattr(st, "st_file_attributes", 0) & 0x400)


def _reject_reparse_chain(path: Path) -> None:
    """Reject if path or any ancestor up to a filesystem root is a link.

    The walk uses lstat() on every existing parent so nothing is silently
    resolved: a junction or symlink anywhere above the bot directory must
    not let the scan escape to a different tree. abspath() normalizes '.'
    and '..' lexically without resolving links.
    """
    p = Path(os.path.abspath(path))
    while True:
        if os.path.lexists(p) and _is_reparse_or_link(p):
            raise BuildError(
                f"path or ancestor is a link/reparse point: {path}")
        parent = p.parent
        if parent == p:
            break
        p = parent


def _check_relpath(rel: str) -> list[str]:
    """Validate separators/shape of a POSIX-style relative path.

    Returns the path components. Does not check component characters beyond
    '.'/'..' and a leading '-' (which would inject compiler options).
    """
    if not rel:
        raise BuildError("empty relative path")
    if "\\" in rel:
        raise BuildError(f"path uses backslash separators: {rel!r}")
    if rel.startswith("/") or re.match(r"^[A-Za-z]:", rel):
        raise BuildError(f"absolute path not allowed: {rel!r}")
    try:
        raw = rel.encode("ascii")
    except UnicodeEncodeError:
        raise BuildError(f"path is not ASCII: {rel!r}")
    if len(raw) > MAX_PATH_BYTES:
        raise BuildError(f"path exceeds {MAX_PATH_BYTES} bytes: {rel!r}")
    parts = rel.split("/")
    for part in parts:
        if part in (".", "..") or not part:
            raise BuildError(f"dot or empty path component not allowed: {rel!r}")
        if part.startswith("-"):
            raise BuildError(f"path component may not start with '-': {rel!r}")
    return parts


def _check_name_component(name: str) -> None:
    """Directory names and file stems: [A-Za-z0-9_-]+, not a device name."""
    if not COMPONENT_RE.match(name):
        raise BuildError(f"invalid name component: {name!r}")
    if name.casefold() in WINDOWS_RESERVED_NAMES:
        raise BuildError(f"reserved device name not allowed: {name!r}")


def _check_file_stem(name: str) -> None:
    """The part before the last '.' must be [A-Za-z0-9_-]+ (no extra dots)."""
    _check_name_component(name.rsplit(".", 1)[0])


def _classify_file(rel: str, is_top_level: bool) -> None:
    """Enforce the file whitelist for a scanned file (rel already checked)."""
    name = rel.rsplit("/", 1)[-1]
    lower = name.lower()
    if Path(name).suffix.lower() in ALLOWED_SOURCE_EXTS:
        _check_file_stem(name)
    elif name in ALLOWED_DOC_NAMES:
        pass
    elif lower == MANIFEST_NAME:
        if not is_top_level:
            raise BuildError(
                f"bot.json is only allowed at the top level: {rel}")
    else:
        raise BuildError(
            f"file not allowed (only plain-text C++ sources and "
            f"{', '.join(sorted(ALLOWED_DOC_NAMES))}): {rel}"
        )


def _scan_bot_dir(bot_dir: Path) -> tuple[dict[str, Path], dict[str, str]]:
    """Walk the bot tree; enforce file/path/link/size rules.

    Returns ({posix rel path: absolute Path}, {rel: decoded UTF-8 text})
    for every accepted file. Also rejects casefold collisions across full
    relative paths (two files or directories differing only by case would
    silently merge on a case-insensitive build host).
    """
    _reject_reparse_chain(bot_dir)
    if not bot_dir.is_dir():
        raise BuildError(f"--bot is not a plain directory: {bot_dir}")

    files: dict[str, Path] = {}
    texts: dict[str, str] = {}
    folded: dict[str, str] = {}
    total = 0
    stack = [bot_dir]
    while stack:
        current = stack.pop()
        try:
            with os.scandir(current) as it:
                entries = sorted(it, key=lambda e: e.name)
        except OSError as exc:
            raise BuildError(f"cannot list {current}: {exc}")
        for entry in entries:
            p = Path(entry.path)
            rel = p.relative_to(bot_dir).as_posix()
            if _is_reparse_or_link(p) or entry.is_symlink():
                raise BuildError(
                    f"links and reparse points are not allowed: {rel}")
            parts = _check_relpath(rel)

            fold = rel.casefold()
            other = folded.get(fold)
            if other is not None and other != rel:
                raise BuildError(
                    f"case-insensitive path collision: {rel!r} vs {other!r}")
            folded[fold] = rel

            if entry.is_dir(follow_symlinks=False):
                for part in parts:
                    _check_name_component(part)
                stack.append(p)
                continue
            if not entry.is_file(follow_symlinks=False):
                raise BuildError(f"not a regular file: {rel}")

            for part in parts[:-1]:
                _check_name_component(part)
            _classify_file(rel, is_top_level=(current == bot_dir))

            size = entry.stat(follow_symlinks=False).st_size
            if size > MAX_FILE_BYTES:
                raise BuildError(f"file exceeds {MAX_FILE_BYTES} bytes: {rel}")
            total += size
            files[rel] = p

    if len(files) > MAX_FILE_COUNT:
        raise BuildError(f"more than {MAX_FILE_COUNT} files")
    if total > MAX_TOTAL_BYTES:
        raise BuildError(f"submission exceeds {MAX_TOTAL_BYTES} bytes total")

    # Every accepted file must be decodable UTF-8 text without NUL bytes.
    for rel, p in sorted(files.items()):
        try:
            data = p.read_bytes()
        except OSError as exc:
            raise BuildError(f"cannot read {rel}: {exc}")
        if b"\x00" in data:
            raise BuildError(f"binary content (NUL byte) in {rel}")
        try:
            texts[rel] = data.decode("utf-8")
        except UnicodeDecodeError:
            raise BuildError(f"not valid UTF-8 text: {rel}")

    if MANIFEST_NAME not in files:
        raise BuildError(f"missing {MANIFEST_NAME} in {bot_dir}")
    return files, texts


# ---------------------------------------------------------------------------
# SDK: required include dir; no same-name header overrides
# ---------------------------------------------------------------------------


def _sdk_headers() -> dict[str, str]:
    """{casefolded basename: include-guard macro} for top-level SDK headers."""
    if not SDK_INCLUDE.is_dir() or _is_reparse_or_link(SDK_INCLUDE):
        raise BuildError(
            f"required SDK include directory missing: {SDK_INCLUDE}")
    headers: dict[str, str] = {}
    with os.scandir(SDK_INCLUDE) as it:
        for entry in sorted(it, key=lambda e: e.name):
            if entry.is_dir(follow_symlinks=False):
                continue
            name = entry.name
            if Path(name).suffix.lower() not in (
                    ALLOWED_SOURCE_EXTS - {".cpp"}):
                continue
            p = Path(entry.path)
            if _is_reparse_or_link(p):
                raise BuildError(f"SDK header is a link: {p}")
            try:
                text = p.read_text(encoding="utf-8", errors="replace")
            except OSError as exc:
                raise BuildError(f"cannot read SDK header {name}: {exc}")
            m = re.search(
                r"#\s*ifndef\s+([A-Za-z_][A-Za-z0-9_]*)", text)
            headers[name.casefold()] = m.group(1) if m else ""
    if not headers:
        raise BuildError(f"no headers found in SDK directory: {SDK_INCLUDE}")
    return headers


def _check_sdk_shadowing(texts: dict[str, str]) -> None:
    """Reject submission files shadowing an SDK header by name.

    A file carrying the SDK header's own include-guard macro is a deliberate
    self-implementation and is allowed; a different same-name file would
    silently replace the official API contract and is rejected.
    """
    sdk = _sdk_headers()
    for rel, text in texts.items():
        if rel == MANIFEST_NAME:
            continue
        guard = sdk.get(Path(rel).name.casefold())
        if guard is None:
            continue
        if guard and re.search(
                r"#\s*ifndef\s+" + re.escape(guard) + r"\b", text):
            continue
        raise BuildError(
            f"{rel} shadows SDK header {Path(rel).name!r} without its "
            "include guard; rename it, or keep the guard for a deliberate "
            "self-implementation")


# ---------------------------------------------------------------------------
# Manifest
# ---------------------------------------------------------------------------


def _object_no_dupes(pairs: list[tuple[str, object]]) -> dict:
    obj: dict[str, object] = {}
    for key, value in pairs:
        if key in obj:
            raise BuildError(f"duplicate JSON key in manifest: {key!r}")
        obj[key] = value
    return obj


def _validate_manifest(manifest_path: Path) -> dict:
    """Parse and strictly validate bot.json."""
    try:
        data = manifest_path.read_bytes()
    except OSError as exc:
        raise BuildError(f"cannot read bot.json: {exc}")
    if len(data) > MAX_MANIFEST_BYTES:
        raise BuildError(f"bot.json exceeds {MAX_MANIFEST_BYTES} bytes")
    try:
        manifest = json.loads(
            data.decode("utf-8"), object_pairs_hook=_object_no_dupes)
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise BuildError(f"bot.json is not valid UTF-8 JSON: {exc}")
    if not isinstance(manifest, dict):
        raise BuildError("bot.json must be a JSON object")

    unknown = set(manifest) - MANIFEST_FIELDS
    if unknown:
        raise BuildError(
            f"bot.json has unsupported field(s): {', '.join(sorted(unknown))} "
            "(build-script options are not accepted)"
        )

    if manifest.get("language") != "cpp":
        raise BuildError('bot.json "language" must be "cpp"')

    name = manifest.get("name")
    if name is not None:
        if not isinstance(name, str) or not NAME_RE.match(name):
            raise BuildError(
                'bot.json "name" must match [A-Za-z0-9_-]{1,32} when present'
            )

    version = manifest.get("version")
    if version is not None:
        if not isinstance(version, str):
            raise BuildError(
                'bot.json "version" must be a string when present')
        units = len(version.encode("utf-16-le", "surrogatepass")) // 2
        if units > MAX_VERSION_UNITS:
            raise BuildError(
                f'bot.json "version" exceeds {MAX_VERSION_UNITS} UTF-16 units')
        if any(ord(c) < 0x20 or ord(c) == 0x7F for c in version):
            raise BuildError('bot.json "version" contains control characters')

    sides = manifest.get("sides")
    if not isinstance(sides, list) or not sides:
        raise BuildError('bot.json "sides" must be a non-empty array')
    for s in sides:
        if isinstance(s, bool) or not isinstance(s, int) or not (0 <= s <= 9):
            raise BuildError('bot.json "sides" entries must be integers 0-9')
    if len(set(sides)) != len(sides):
        raise BuildError('bot.json "sides" must not contain duplicates')

    sources = manifest.get("sources")
    if not isinstance(sources, list) or not sources:
        raise BuildError('bot.json "sources" must be a non-empty array')
    seen: set[str] = set()
    for src in sources:
        if not isinstance(src, str):
            raise BuildError('bot.json "sources" entries must be strings')
        parts = _check_relpath(src)
        for part in parts[:-1]:
            _check_name_component(part)
        fname = parts[-1]
        if Path(fname).suffix != ".cpp":
            raise BuildError(f"source is not a .cpp file: {src!r}")
        _check_file_stem(fname)
        key = src.casefold()
        if key in seen:
            raise BuildError(f"duplicate source listed: {src!r}")
        seen.add(key)
    return manifest


def _resolve_sources(manifest: dict, files: dict[str, Path]) -> list[str]:
    """Return the actual (case-preserved) rel paths of manifest sources."""
    by_lower = {rel.casefold(): rel for rel in files}
    resolved: list[str] = []
    for src in manifest["sources"]:
        actual = by_lower.get(src.casefold())
        if actual is None:
            raise BuildError(f"listed source does not exist: {src!r}")
        resolved.append(actual)
    return resolved


# ---------------------------------------------------------------------------
# Hashing / snapshot
# ---------------------------------------------------------------------------


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _source_sha256(files: dict[str, Path]) -> str:
    """Deterministic digest over relative path + content of every file."""
    h = hashlib.sha256()
    for rel in sorted(files):
        h.update(rel.encode("ascii"))
        h.update(b"\x00")
        h.update(_sha256_file(files[rel]).encode("ascii"))
        h.update(b"\n")
    return h.hexdigest()


def _materialize_snapshot(files: dict[str, Path], snap: Path) -> None:
    for rel, src in files.items():
        dst = snap / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dst)


# ---------------------------------------------------------------------------
# Binary verification
# ---------------------------------------------------------------------------


def _verify_binary(binary: Path, target: str) -> None:
    """Check the produced file's format, machine type, and 128 MiB cap."""
    try:
        size = binary.stat().st_size
    except OSError as exc:
        raise BuildError(f"cannot stat output binary: {exc}")
    if size > MAX_BINARY_BYTES:
        raise BuildError(f"binary exceeds {MAX_BINARY_BYTES} bytes")
    try:
        with open(binary, "rb") as fh:
            data = fh.read(1024 * 1024)
    except OSError as exc:
        raise BuildError(f"cannot read output binary: {exc}")

    if target == "win-x64":
        if len(data) < 0x40 or data[:2] != b"MZ":
            raise BuildError("output is not a PE file (missing MZ header)")
        pe_off = struct.unpack_from("<I", data, 0x3C)[0]
        if pe_off + 112 > len(data) or data[pe_off:pe_off + 4] != b"PE\x00\x00":
            raise BuildError("output is not a PE file (missing PE signature)")
        machine = struct.unpack_from("<H", data, pe_off + 4)[0]
        magic = struct.unpack_from("<H", data, pe_off + 24)[0]
        if machine != 0x8664 or magic != 0x20B:
            raise BuildError(
                f"PE is not PE32+ for x64 (machine=0x{machine:04x}, "
                f"optional magic=0x{magic:03x})")
        if struct.unpack_from("<H", data, pe_off + 20)[0] < 88:
            raise BuildError("PE32+ optional header is missing stack information")
        reserve, commit = struct.unpack_from("<QQ", data, pe_off + 96)
        if max(reserve, commit) > WINDOWS_STACK_RESERVE_BYTES:
            raise BuildError("PE main thread stack exceeds 8 MiB")
        return

    if len(data) < 0x40 or data[:4] != b"\x7fELF":
        raise BuildError("output is not an ELF file")
    if data[4] != 2 or data[5] != 1:
        raise BuildError("ELF is not 64-bit little-endian")
    e_type, e_machine = struct.unpack_from("<HH", data, 16)
    if e_type not in (2, 3):
        raise BuildError(f"ELF is not an executable (e_type={e_type})")
    if e_machine != 0x3E:
        raise BuildError(f"ELF is not x86-64 (e_machine=0x{e_machine:04x})")


# ---------------------------------------------------------------------------
# Compiler
# ---------------------------------------------------------------------------


def _resolve_compiler(spec: str | None) -> Path:
    # Keep the driver name. Linux g++ often links to a target-prefixed
    # binary, and clang++ selects C++ linking based on argv[0].
    if spec:
        p = Path(spec)
        if p.is_file():
            return p.absolute()
        found = shutil.which(spec)
        if found:
            return Path(found).absolute()
        raise BuildError(f"compiler not found: {spec!r}")

    if os.name == "nt":
        found = shutil.which("cl")
        if not found:
            raise BuildError(
                "MSVC 'cl' not found on PATH; run from an activated "
                "Developer/Build Tools environment or pass --compiler"
            )
        return Path(found).resolve()

    for cand in ("g++", "clang++"):
        found = shutil.which(cand)
        if found:
            return Path(found).absolute()
    raise BuildError(
        "no C++ compiler found (tried g++, clang++); pass --compiler")


def _family_of(compiler: Path) -> str:
    name = compiler.name.lower()
    if name in ("cl", "cl.exe"):
        return "cl"
    if name.startswith("clang++"):
        return "clang++"
    if name.startswith("g++") or name.startswith("gcc"):
        return "g++"
    raise BuildError(
        f"unsupported compiler {compiler.name!r}; expected cl, g++, or clang++"
    )


def _sanitized_env() -> dict[str, str]:
    env: dict[str, str] = {}
    for key, value in os.environ.items():
        if key.upper() in ENV_WHITELIST:
            env[key] = value
    if "TMPDIR" in env and not os.path.isdir(env["TMPDIR"]):
        del env["TMPDIR"]
    env["LC_ALL"] = "C"
    return env


def _run_quiet(argv: list[str], env: dict[str, str], timeout: int,
               cwd: Path | None = None) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(
            argv,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            env=env,
            cwd=cwd,
            timeout=timeout,
            shell=False,
        )
    except subprocess.TimeoutExpired:
        raise BuildError(f"command timed out after {timeout}s: {argv[0]}")
    except OSError as exc:
        raise BuildError(f"cannot execute {argv[0]}: {exc}")


def _toolchain_id(compiler: Path, family: str,
                  env: dict[str, str]) -> tuple[str, str]:
    """Return (toolchain id, target triple); verifies an x64 toolchain."""
    if family == "cl":
        proc = _run_quiet([str(compiler)], env, PROBE_TIMEOUT_S)
        text = proc.stdout.decode("utf-8", "replace")
        m = re.search(r"(\d+\.\d+\.\d+(?:\.\d+)?)", text)
        if not m:
            raise BuildError("could not parse cl version banner")
        if "x64" not in text:
            raise BuildError("cl is not an x64-targeting compiler")
        return f"msvc-{m.group(1)}", "win-x64"

    proc = _run_quiet([str(compiler), "--version"], env, PROBE_TIMEOUT_S)
    first = proc.stdout.decode("utf-8", "replace").splitlines()
    version = None
    if first:
        m = re.search(r"(\d+\.\d+(?:\.\d+)?)", first[0])
        if m:
            version = m.group(1)
    if version is None:
        raise BuildError(f"could not parse {family} --version output")

    machine = _run_quiet(
        [str(compiler), "-dumpmachine"], env, PROBE_TIMEOUT_S
    ).stdout.decode("ascii", "replace").strip().lower()
    if "x86_64" not in machine and "amd64" not in machine:
        raise BuildError(
            f"{family} does not target x64 "
            f"(dumpmachine: {machine or 'unavailable'})"
        )
    return f"{family}-{version}", "linux-x64"


def _snapshot_sdk(directory: Path) -> dict[str, str]:
    # Compile against the exact header bytes recorded in this receipt, even
    # when a generator is refreshing the live SDK during a multi-file build.
    if set(_sdk_headers()) != {"ra_arena_bot.hpp"}:
        raise BuildError("Expected the standalone RA Arena SDK header")
    header = directory / "ra_arena_bot.hpp"
    definition = SDK_INCLUDE / "arena.toml"
    if not definition.is_file() or _is_reparse_or_link(definition):
        raise BuildError("Expected a regular C++ SDK arena.toml")
    shutil.copyfile(SDK_INCLUDE / header.name, header)
    return dict(sdkSha256=_sha256_file(header), definitionSha256=_sha256_file(definition))


def _compile(compiler: Path, family: str, sources: list[str],
             out_binary: Path, cwd: Path, env: dict[str, str], sdk: Path) -> None:
    """Compile inside the snapshot dir; raise BuildError on any failure."""
    if family == "cl":
        if not (os.environ.get("INCLUDE") and os.environ.get("LIB")):
            raise BuildError(
                "MSVC environment incomplete: INCLUDE and LIB must be set "
                "(run from a Developer/Build Tools prompt)"
            )
        obj_dir = Path(OBJ_DIRNAME)
        (cwd / obj_dir).mkdir(exist_ok=True)
        objs: list[str] = []
        base = [str(compiler), "/nologo", "/std:c++20", "/O2", "/MT",
                "/EHsc", "/utf-8", "/Zc:__cplusplus"]
        base.append(f"/I{sdk}")
        for i, src in enumerate(sources):
            # Forward slashes avoid a trailing-backslash quoting edge in /Fo.
            obj = f"{OBJ_DIRNAME}/{i}.obj"
            argv = base + ["/c", src, f"/Fo{obj}"]
            proc = _run_quiet(argv, env, COMPILE_TIMEOUT_S, cwd=cwd)
            if proc.returncode != 0:
                tail = proc.stdout.decode("utf-8", "replace")[-4000:]
                raise BuildError(
                    f"compile failed for {src} "
                    f"(exit {proc.returncode}):\n{tail}")
            objs.append(obj)
        argv = [str(compiler), "/nologo"] + objs + [
            f"/Fe{out_binary.name}", "/link", f"/STACK:{WINDOWS_STACK_RESERVE_BYTES}"]
        proc = _run_quiet(argv, env, COMPILE_TIMEOUT_S, cwd=cwd)
    else:
        argv = [str(compiler), "-std=c++20", "-O2"]
        argv += ["-I", str(sdk)]
        argv += list(sources)
        argv += ["-o", str(out_binary)]
        proc = _run_quiet(argv, env, COMPILE_TIMEOUT_S, cwd=cwd)

    if proc.returncode != 0:
        tail = proc.stdout.decode("utf-8", "replace")[-4000:]
        raise BuildError(f"compile failed (exit {proc.returncode}):\n{tail}")
    if not out_binary.is_file():
        raise BuildError("compiler reported success but produced no binary")


# ---------------------------------------------------------------------------
# Build
# ---------------------------------------------------------------------------


def build(bot_dir: Path, out_dir: Path, compiler_spec: str | None) -> dict:
    files, texts = _scan_bot_dir(bot_dir)
    manifest = _validate_manifest(files[MANIFEST_NAME])
    sources = _resolve_sources(manifest, files)
    _check_sdk_shadowing(texts)

    if out_dir.exists():
        raise BuildError(f"--out already exists: {out_dir}")
    _reject_reparse_chain(out_dir)
    # The compiler runs inside the snapshot, not the caller's directory.
    out_dir = out_dir.absolute()

    compiler = _resolve_compiler(compiler_spec)
    env = _sanitized_env()
    family = _family_of(compiler)
    toolchain, target = _toolchain_id(compiler, family, env)
    binary_name = "bot.exe" if target == "win-x64" else "bot"

    snap = out_dir / SNAPSHOT_DIRNAME
    out_dir.mkdir(parents=True)
    try:
        _materialize_snapshot(files, snap)
        snap_files, snap_texts = _scan_bot_dir(snap)
        snap_manifest = _validate_manifest(snap_files[MANIFEST_NAME])
        sources = _resolve_sources(snap_manifest, snap_files)
        _check_sdk_shadowing(snap_texts)
        source_sha = _source_sha256(snap_files)
        shutil.copyfile(snap_files[MANIFEST_NAME], out_dir / MANIFEST_NAME)
        with tempfile.TemporaryDirectory(prefix="ra-arena-sdk-") as temp:
            sdk = Path(temp)
            fingerprints = _snapshot_sdk(sdk)
            _compile(compiler, family, sources, snap / binary_name, snap, env, sdk)
        _verify_binary(snap / binary_name, target)
        binary_sha = _sha256_file(snap / binary_name)

        shutil.move(str(snap / binary_name), str(out_dir / binary_name))
        build_json = {
            "schemaVersion": 1,
            "target": target,
            "sourceSha256": source_sha,
            "binarySha256": binary_sha,
            **fingerprints,
            "toolchain": toolchain,
        }
        with open(out_dir / "build.json", "w",
                  encoding="utf-8", newline="\n") as fh:
            json.dump(build_json, fh, indent=2)
            fh.write("\n")
    except BaseException:
        shutil.rmtree(out_dir, ignore_errors=True)
        raise
    shutil.rmtree(snap, ignore_errors=True)
    return build_json


# ---------------------------------------------------------------------------
# Self test
# ---------------------------------------------------------------------------

_SELFTEST_SRC = r"""#include <iostream>
int main() {
    std::cout << "cpp-selftest-ok" << std::endl;
    return 42;
}
"""


def _self_test(compiler_spec: str | None) -> int:
    compiler = _resolve_compiler(compiler_spec)
    env = _sanitized_env()
    family = _family_of(compiler)
    toolchain, target = _toolchain_id(compiler, family, env)
    _sdk_headers()  # SDK must exist, same as a real build

    work = Path(tempfile.mkdtemp(prefix="cpp-bot-selftest-"))
    try:
        (work / "probe.cpp").write_text(_SELFTEST_SRC, encoding="utf-8")
        binary = work / ("probe.exe" if target == "win-x64" else "probe")

        if family == "cl":
            argv = [str(compiler), "/nologo", "/std:c++20", "/O2", "/MT",
                    "/EHsc", "/utf-8", "/Zc:__cplusplus",
                    "/c", "probe.cpp", "/Foprobe.obj"]
            proc = _run_quiet(argv, env, COMPILE_TIMEOUT_S, cwd=work)
            if proc.returncode == 0:
                argv = [str(compiler), "/nologo", "probe.obj",
                        f"/Fe{binary.name}", "/link", f"/STACK:{WINDOWS_STACK_RESERVE_BYTES}"]
                proc = _run_quiet(argv, env, COMPILE_TIMEOUT_S, cwd=work)
        else:
            argv = [str(compiler), "-std=c++20", "-O2", "probe.cpp",
                    "-o", str(binary)]
            proc = _run_quiet(argv, env, COMPILE_TIMEOUT_S, cwd=work)

        if proc.returncode != 0 or not binary.is_file():
            tail = proc.stdout.decode("utf-8", "replace")[-2000:]
            raise BuildError(
                f"self-test compile failed (exit {proc.returncode}):\n{tail}")

        _verify_binary(binary, target)
        proc = _run_quiet([str(binary)], env, SELFTEST_RUN_TIMEOUT_S)
        out = proc.stdout.decode("utf-8", "replace")
        if proc.returncode != 42 or "cpp-selftest-ok" not in out:
            raise BuildError(
                f"self-test probe returned {proc.returncode}, "
                f"output: {out.strip()!r}")
    finally:
        shutil.rmtree(work, ignore_errors=True)

    print(f"self-test ok: target={target} toolchain={toolchain}")
    return 0


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------


def _parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Controlled C++ bot builder for RA Arena "
                    "(performs no sandboxing)."
    )
    parser.add_argument("--bot",
                        help="submitted bot directory containing bot.json")
    parser.add_argument("--out",
                        help="new output directory (must not exist)")
    parser.add_argument("--compiler",
                        help="compiler path or PATH-resolvable name "
                             "(overrides discovery)")
    parser.add_argument("--self-test", action="store_true",
                        help="compile and run a built-in probe; "
                             "ignores --bot/--out")
    args = parser.parse_args(argv)
    if not args.self_test and (not args.bot or not args.out):
        parser.error("--bot and --out are required (unless --self-test)")
    return args


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(sys.argv[1:] if argv is None else argv)
    try:
        if args.self_test:
            return _self_test(args.compiler)
        result = build(Path(args.bot), Path(args.out), args.compiler)
    except BuildError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    except OSError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(
        f"built {result['target']} bot: {args.out} "
        f"(toolchain={result['toolchain']}, "
        f"sourceSha256={result['sourceSha256'][:16]}...)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
