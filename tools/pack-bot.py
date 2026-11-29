#!/usr/bin/env python3
"""Pack a multi-file Lua bot directory into a single Lua file.

Implements the transitional packaging described in docs/multifile-bot-draft.md:
every .lua file in the bot directory becomes a module keyed by its dotted name
(a/b/c.lua -> "a.b.c", a/b/init.lua -> "a.b"), the main entry file's source is
appended verbatim, and a tiny `require` shim is prepended.

Usage:
    python tools/pack-bot.py bots/iron --out bots/iron-packed.lua [--entry main.lua]

Notes:
- File and directory names must match [A-Za-z0-9_-]+ (draft spec); others are skipped.
- Circular requires are NOT detected by the shim (same caveat as the draft).
- The packed output must stay under 128 KiB for the single-file platform limit.
"""
import argparse
import re
import sys
from pathlib import Path

NAME_RE = re.compile(r"^[A-Za-z0-9_-]+$")
LIMIT = 128 * 1024


def module_name(rel: Path, entry: str) -> str | None:
    parts = list(rel.parts)
    stem = parts[-1]
    if stem == entry and len(parts) == 1:
        return None  # entry file is not a module
    if not stem.endswith(".lua"):
        return None
    stem = stem[:-4]
    if stem == "init":
        parts = parts[:-1]
    else:
        parts = parts[:-1] + [stem]
    if not parts:
        return None
    for p in parts:
        if not NAME_RE.match(p):
            return None
    return ".".join(parts)


COMMENT_ONLY = re.compile(r"^\s*--[^\n]*$")
INDENTED_TAIL_COMMENT = re.compile(r"^(\s*[^-\s][^\n]*?)\s+--[^\n]*$")


def minify(src: str) -> str:
    """Strip comments and blank lines. Conservative: only full-line comments
    and trailing comments after code (never inside strings — the bot sources
    are scanned for `--` inside string literals before this is enabled).
    Doctrine comments are dev-time documentation; the packed artifact pays
    for every byte against the 128 KiB platform limit."""
    # For files with potentially multiline strings/comments preserve the
    # source verbatim. In ordinary code indentation is just whitespace.
    if re.search(r'\[=*\[|\\\r?\n|\\z', src):
        return src + '\n'
    out = []
    for line in src.splitlines():
        if COMMENT_ONLY.match(line):
            continue
        line = line.strip()
        if not line.strip():
            continue
        out.append(line)
    return "\n".join(out) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("botdir", type=Path)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--entry", default="main.lua")
    args = ap.parse_args()

    botdir = args.botdir
    if not botdir.is_dir():
        print(f"error: {botdir} is not a directory", file=sys.stderr)
        return 2

    entry_path = botdir / args.entry
    if not entry_path.is_file():
        print(f"error: entry {entry_path} not found", file=sys.stderr)
        return 2

    modules: dict[str, str] = {}
    skipped = []
    for path in sorted(botdir.rglob("*.lua")):
        rel = path.relative_to(botdir)
        name = module_name(rel, args.entry)
        if name is None:
            if rel.as_posix() != args.entry:
                skipped.append(str(rel))
            continue
        if name in modules:
            print(f"error: duplicate module {name} ({rel})", file=sys.stderr)
            return 2
        modules[name] = minify(path.read_text(encoding="utf-8"))
    if skipped:
        print(f"warning: skipped files with invalid module names: {skipped}", file=sys.stderr)

    out = []
    # Do not embed the checkout's absolute path: identical sources should
    # yield the same tournament fingerprint regardless of invocation cwd.
    try:
        source_label = botdir.resolve().relative_to(Path(__file__).resolve().parents[1]).as_posix()
    except ValueError:
        source_label = botdir.name
    out.append("-- packed by tools/pack-bot.py; do not edit (edit sources in %s)\n" % source_label)
    out.append("local __modules, __cache = {}, {}\n")
    out.append("local function require(name)\n")
    out.append("  local v = __cache[name]\n")
    out.append("  if v ~= nil then return v end\n")
    out.append("  local f = __modules[name] or error('module not found: ' .. name)\n")
    out.append("  __cache[name] = true\n")
    out.append("  v = f()\n")
    out.append("  if v == nil then v = true end\n")
    out.append("  __cache[name] = v\n")
    out.append("  return v\n")
    out.append("end\n\n")
    for name in sorted(modules):
        out.append(f"__modules[{name!r}] = function()\n".replace("'", '"'))
        out.append(modules[name])
        if not modules[name].endswith("\n"):
            out.append("\n")
        out.append("end\n\n")
    out.append(minify(entry_path.read_text(encoding="utf-8")))

    blob = "".join(out)
    size = len(blob.encode("utf-8"))
    # write bytes explicitly: text-mode writes on Windows expand \n to CRLF,
    # inflating the file past what the byte count reports (and past the
    # platform's 128 KiB payload limit).
    if size > LIMIT:
        print(f"error: packed size {size} exceeds 128 KiB single-file limit", file=sys.stderr)
        return 1
    args.out.write_bytes(blob.encode("utf-8"))
    print(f"packed {len(modules)} modules + entry -> {args.out} ({size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
