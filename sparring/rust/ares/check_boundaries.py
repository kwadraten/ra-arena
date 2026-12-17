"""Run python check_boundaries.py from this workspace. Requires Python 3.11+ and Cargo.

Checks the Cargo graph and forbidden source inclusions, plus registry integrity:
every MODULES name must appear as a string literal in non-test Rust outside
options.rs (an ablation gate nobody consults is an inert switch), and every
P:: variant declared in the params.rs registry table must be read in non-test
source outside params.rs (a parameter nobody reads is dead)."""
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent


def check():
    result = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--format-version", "1"], cwd=ROOT
    )
    graph = json.loads(result)
    if Path(graph["workspace_root"]).resolve() != ROOT:
        yield "unexpected workspace root"
    for pkg in graph["packages"]:
        if pkg["name"].startswith("vera20k"):
            yield f"engine dependency: {pkg['name']}"
        if pkg["source"] is not None:
            if not pkg["source"].startswith("registry+"):
                yield f"non-registry dependency: {pkg['name']}"
            continue
        if not Path(pkg["manifest_path"]).resolve().is_relative_to(ROOT):
            yield f"external local package: {pkg['name']}"
        for target in pkg["targets"]:
            if not Path(target["src_path"]).resolve().is_relative_to(ROOT):
                yield f"external target: {target['name']}"
            if "custom-build" in target["kind"]:
                yield f"workspace build script: {pkg['name']}"
    for path in (ROOT / "crates").rglob("*"):
        if path.suffix not in {".rs", ".toml"}:
            continue
        text = path.read_text(encoding="utf-8").replace("\\", "/")
        if not path.resolve().is_relative_to(ROOT) or re.search(
            r"(?i)(?:sparring/|[.][.]/+)cpp/|#\s*\[\s*link\s*\(|\binclude(?:_str|_bytes)?!\s*\(",
            text,
        ):
            yield f"review forbidden source inclusion or native link: {path.relative_to(ROOT)}"
    yield from registry_checks()


def non_test_source():
    """Text of production .rs, indexed by file name. Inline `mod tests { }`
    blocks plus tests.rs / tests/ files are excluded; `mod tests;` file
    declarations are harmless to keep."""
    files = {}
    for path in (ROOT / "crates").rglob("*.rs"):
        if path.name == "tests.rs" or "tests" in path.relative_to(ROOT).parts:
            continue
        files[path.relative_to(ROOT).as_posix()] = strip_test_modules(
            path.read_text(encoding="utf-8"))
    return files


def strip_test_modules(text):
    pattern = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:pub\s+)?mod\s+\w+\s*{")
    while match := pattern.search(text):
        depth, i = 1, match.end()
        while depth and i < len(text):
            depth += (text[i] == "{") - (text[i] == "}")
            i += 1
        text = text[:match.start()] + text[i:]
    return text


def registry_checks():
    files = non_test_source()
    options = Path(ROOT / "crates/cli/src/options.rs").read_text(encoding="utf-8")
    modules = re.search(r"MODULES[^=]*=\s*&?\s*\[(.*?)\]", options, re.S)
    if not modules:
        yield "cannot parse MODULES in options.rs"
        return
    outside_options = "".join(text for name, text in files.items()
                              if name != "crates/cli/src/options.rs")
    for name in re.findall(r'"([a-z][a-z0-9-]+)"', modules.group(1)):
        if f'"{name}"' not in outside_options:
            yield f"module name never consulted in production code: {name}"
    params = Path(ROOT / "crates/cli/src/params.rs").read_text(encoding="utf-8")
    declared = re.findall(r"\(([A-Z][A-Za-z0-9]*)\s*,\s*\"", params)
    referenced = set(re.findall(r"P::([A-Z][A-Za-z0-9]*)",
                                "".join(text for name, text in files.items()
                                        if name != "crates/cli/src/params.rs")))
    for variant in declared:
        if variant not in referenced:
            yield f"registry parameter never read in production code: P::{variant}"


if __name__ == "__main__":
    failures = list(check())
    if failures:
        sys.exit("\n".join(failures))
    print("Ares workspace and source boundaries OK")
