"""Run python check_boundaries.py from this workspace. Requires Python 3.11+ and Cargo."""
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


if __name__ == "__main__":
    failures = list(check())
    if failures:
        sys.exit("\n".join(failures))
    print("Ares workspace and source boundaries OK")
