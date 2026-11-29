#!/usr/bin/env python3
"""Pack a multi-file Lua bot directory into a single Lua file.

Implements the transitional packaging described in docs/multifile-bot-draft.md:
every .lua file in the bot directory becomes a module keyed by its dotted name
(a/b/c.lua -> "a.b.c", a/b/init.lua -> "a.b"), the main entry file's source is
appended verbatim, and a tiny `require` shim is prepended.

Usage:
    python tools/pack-bot.py bots/iron --out bots/iron-packed.lua [--entry main.lua]
        [--compact] [--rename-locals]

Notes:
- File and directory names must match [A-Za-z0-9_-]+ (draft spec); others are skipped.
- Circular requires are NOT detected by the shim (same caveat as the draft).
- The packed output must stay under 128 KiB for the single-file platform limit.
- Minification is lexical: comments and redundant whitespace are stripped by a
  real Lua tokenizer; junction spaces are decided by greedy re-lexing, and every
  source newline is re-emitted in default mode so error line numbers in the
  packed artifact match the edited sources. Anything the lexer cannot handle
  falls back to the verbatim file.
- --compact merges the parser-invisible gap newlines and writes
  <out>.map.json mapping packed lines back to source lines.
- --rename-locals (tools/luarename.py) deterministically shortens unambiguous
  local identifiers through a recursive-descent scope analysis, re-parses the
  result to verify identical binding structure, and falls back per file on
  goto/labels or any grammar outside the subset.
"""
import argparse
import json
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


# Multi-character Lua operators, longest first so prefix matching is greedy.
MULTI_OPS = ["...", "..", "//", "==", "~=", "<=", ">=", "::", "<<", ">>"]
SINGLE_OPS = "+-*/%^#(){}[];:,=<>."
LONG_BRACKET_OPEN = re.compile(r"\[(=*)\[")
# Mirrors the reference read_numeral greediness: digits/dots, one optional
# exponent letter with one optional sign, then any trailing alphanumerics.
NUMBER_GREEDY = re.compile(r"[0-9.]+(?:[eEpP][+-]?)?[A-Za-z0-9_]*")
# Well-formed numerals (decimal and hexadecimal, integer/float/exponent).
VALID_NUMBER = re.compile(
    r"(?:0[xX](?:[0-9a-fA-F]+(?:\.[0-9a-fA-F]*)?|\.[0-9a-fA-F]+)(?:[pP][+-]?[0-9]+)?"
    r"|(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)\Z")


def lex(src: str):
    """Tokenize Lua source (5.2 superset: also accepts 5.3/5.4-only operators,
    which the Lua-CSharp grammar rejects downstream anyway).

    Returns (tokens, trailing_newlines) where each token is
    (text, newlines_before_it): every newline of the source is attributed
    exactly once, either to the token that follows it or to trailing_newlines.
    Newlines inside long-bracket strings (or backslash-continued quoted
    strings) are attributed to the token AFTER the string, so re-emitting
    every counted newline keeps token line numbers identical to the source
    for runtime error diagnostics.

    Raises ValueError on anything unusual (unterminated string/comment,
    stray characters, shebang input); callers fall back to verbatim output.
    """
    toks = []
    i, n = 0, len(src)
    pending_nl = 0
    while i < n:
        c = src[i]
        if c in " \t\x0b\x0c\r":
            i += 1
            continue
        if c == "\n":
            pending_nl += 1
            i += 1
            continue
        if c == "#":
            # '#' is the length operator, but at offset 0 it means shebang
            # input, which runners strip differently: refuse conservatively.
            if i == 0:
                raise ValueError("shebang input")
            toks.append(("#", pending_nl))
            pending_nl = 0
            i += 1
            continue
        if c == "-" and src.startswith("--", i):
            # comment: long-bracket form or line comment
            j = i + 2
            ls = LONG_BRACKET_OPEN.match(src, j)
            if ls:
                eq = ls.group(1)
                close = "]" + eq + "]"
                k = src.find(close, ls.end())
                if k < 0:
                    raise ValueError("unterminated long comment")
                pending_nl += src.count("\n", i, k + len(close))
                i = k + len(close)
            else:
                while i < n and src[i] != "\n":
                    i += 1
            continue
        if c.isalpha() or c == "_":
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            toks.append((src[i:j], pending_nl))
            pending_nl = 0
            i = j
            continue
        if c.isdigit() or (c == "." and i + 1 < n and src[i + 1].isdigit()):
            # Numbers: the reference lexer consumes digits, letters and dots
            # greedily, plus ONE sign right after an exponent letter — so
            # '1e+2' is one token but '1 and' is also lexed as the malformed
            # token '1and' by the real lexer, not as two tokens. Matching
            # that greediness exactly is what makes junction decisions safe;
            # anything malformed falls back to verbatim output below.
            m = NUMBER_GREEDY.match(src, i)
            j = m.end()
            body = src[i:j]
            if not VALID_NUMBER.match(body):
                raise ValueError(f"malformed number {body!r}")
            toks.append((body, pending_nl))
            pending_nl = 0
            i = j
            continue
        if c in "\"'":
            q = c
            j = i + 1
            closed = False
            while j < n:
                d = src[j]
                if d == "\\":
                    j += 2
                    continue
                if d == q:
                    closed = True
                    j += 1
                    break
                if d == "\n":
                    break  # unterminated (line continuation needs a backslash)
                j += 1
            if not closed:
                raise ValueError("unterminated string")
            # String tokens are emitted verbatim, so any newlines they contain
            # (backslash continuations) ride along inside the token text and
            # must NOT be attributed to the following gap as well.
            toks.append((src[i:j], pending_nl))
            pending_nl = 0
            i = j
            continue
        if c == "[":
            ls = LONG_BRACKET_OPEN.match(src, i)
            if ls:
                eq = ls.group(1)
                close = "]" + eq + "]"
                k = src.find(close, ls.end())
                if k < 0:
                    raise ValueError("unterminated long string")
                end = k + len(close)
                # Same rule as quoted strings: internal newlines are carried
                # by the verbatim token text, not double-counted into the gap.
                toks.append((src[i:end], pending_nl))
                pending_nl = 0
                i = end
                continue
            toks.append(("[", pending_nl))
            pending_nl = 0
            i += 1
            continue
        matched = None
        for op in MULTI_OPS:
            if src.startswith(op, i):
                matched = op
                break
        if matched is None and c in SINGLE_OPS:
            matched = c
        if matched is None:
            raise ValueError(f"unexpected char {c!r} at offset {i}")
        toks.append((matched, pending_nl))
        pending_nl = 0
        i += len(matched)
    return toks, pending_nl


def relex_check(pair) -> bool:
    """True if the two token texts can be written back-to-back without a
    separating space, i.e. greedy re-lexing of the concatenation yields
    exactly the original two tokens. Covers every hazardous junction
    (name+name, number+'.', '..' + '.', '-' + '--comment', sign after 'e',
    keyword boundaries) without a hand-maintained operator table."""
    joined = pair[0] + pair[1]
    try:
        toks, _ = lex(joined)
    except ValueError:
        return False
    return len(toks) == 2 and toks[0][0] == pair[0] and toks[1][0] == pair[1]


def minify_mapped(src: str, compact: bool = False, rename: bool = False):
    """Lexically strip comments and redundant whitespace; returns
    (text, lines) where lines[i] is the 1-based source line of the first
    token on output line i+1 (None for output lines without tokens).

    Default mode re-emits every source newline exactly once (the ones inside
    multiline long strings ride inside the verbatim token text and are not
    duplicated), so runtime error line numbers in the packed artifact still
    match the edited sources. Tokens are concatenated with a single space
    only where greedy re-lexing of the pair would merge or shift them;
    comments are dropped entirely.

    With compact=True, all gap newlines are merged away (they are pure
    whitespace to the Lua parser): tokens join with a space only where
    re-lexing the junction would merge or shift them, and a newline is
    emitted only to keep output lines under ~160 characters. In that mode
    line_map[i] is a list of [srcLine, tokenCount] pairs describing exactly
    which source lines the tokens of output line i+1 came from, so packed
    error lines can still be resolved to source lines via the map file.

    Anything the lexer cannot handle (shebang input, unterminated strings —
    which are invalid Lua anyway) falls back to the verbatim source."""
    try:
        toks, trailing_nl = lex(src)
    except ValueError:
        return src + "\n", [[1, 1]]
    if rename and toks:
        try:
            import luarename
        except ImportError:
            sys.path.insert(0, str(Path(__file__).resolve().parent))
            import luarename
        result = luarename.try_rename([t for t, _ in toks])
        if result is not None:
            renamed_toks, _parser = result
            # keep newline attribution untouched; only token texts change
            toks = [(text, nls) for text, (_, nls) in zip(renamed_toks, toks)]
    cache = {}

    def need_space(a: str, b: str) -> bool:
        key = (a, b)
        hit = cache.get(key)
        if hit is None:
            hit = not relex_check(key)
            cache[key] = hit
        return hit

    out = []
    line_map = []
    out_line = 1     # current 1-based output line
    line_len = 0     # characters on the current output line
    src_line = 1     # current 1-based source line
    prev = None

    def record(srcline):
        while len(line_map) < out_line:
            line_map.append([])
        entry = line_map[out_line - 1]
        if entry and entry[-1][0] == srcline:
            entry[-1][1] += 1
        else:
            entry.append([srcline, 1])

    for text, nls in toks:
        src_line += nls
        if compact:
            if prev is not None:
                sep_needed = need_space(prev, text)
                if line_len > 160:
                    out.append("\n")
                    out_line += 1
                    line_len = 0
                elif sep_needed:
                    out.append(" ")
                    line_len += 1
        else:
            if nls > 0:
                out.append("\n" * nls)
                out_line += nls
                line_len = 0
            elif prev is not None and need_space(prev, text):
                out.append(" ")
                line_len += 1
        record(src_line)
        out.append(text)
        inner = text.count("\n")
        if inner:
            # multiline string token: it ends on a later line of both files.
            src_line += inner
            out_line += inner
            line_len = len(text) - (text.rfind("\n") + 1)
        else:
            line_len += len(text)
        prev = text
    if compact:
        if prev is not None and not out[-1].endswith("\n"):
            out.append("\n")
    else:
        if trailing_nl > 0:
            out.append("\n" * trailing_nl)
        elif prev is not None:
            out.append("\n")
    return "".join(out), line_map


def minify(src: str, compact: bool = False, rename: bool = False) -> str:
    return minify_mapped(src, compact, rename)[0]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("botdir", type=Path)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--entry", default="main.lua")
    ap.add_argument("--compact", action="store_true",
                    help="merge all whitespace-separable newlines (they are pure "
                         "whitespace to the Lua parser), keeping output lines near 160 "
                         "chars, and write a <out>.map.json mapping packed lines back "
                         "to source lines")
    ap.add_argument("--rename-locals", action="store_true",
                    help="deterministically shorten unambiguous local identifiers; the "
                         "transform is scope-resolved, re-parse verified, and falls back "
                         "per file when the grammar subset is exceeded")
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
    module_maps: dict[str, tuple[str, list]] = {}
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
        text, line_map = minify_mapped(path.read_text(encoding="utf-8"), args.compact, args.rename_locals)
        modules[name] = text
        module_maps[name] = (rel.as_posix(), line_map)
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
    packed_lines = "".join(out).count("\n") + 1
    source_map = {}
    entry_text, entry_map = minify_mapped(entry_path.read_text(encoding="utf-8"), args.compact, args.rename_locals)
    for name in sorted(modules):
        out.append(f"__modules[{name!r}] = function()\n".replace("'", '"'))
        packed_lines += 1
        module_maps[name] += (packed_lines,)
        out.append(modules[name])
        packed_lines += modules[name].count("\n")
        if not modules[name].endswith("\n"):
            out.append("\n")
            packed_lines += 1
        out.append("end\n\n")
        packed_lines += 2
    for name, (path, line_map, start) in sorted(module_maps.items()):
        source_map[name] = [path, line_map, start]
    source_map["entry"] = [args.entry, entry_map, packed_lines]
    out.append(entry_text)

    blob = "".join(out)
    size = len(blob.encode("utf-8"))
    # write bytes explicitly: text-mode writes on Windows expand \n to CRLF,
    # inflating the file past what the byte count reports (and past the
    # platform's 128 KiB payload limit).
    if size > LIMIT:
        print(f"error: packed size {size} exceeds 128 KiB single-file limit", file=sys.stderr)
        return 1
    args.out.write_bytes(blob.encode("utf-8"))
    if args.compact:
        map_path = args.out.parent / (args.out.name + ".map.json")
        map_path.write_text(json.dumps(source_map), encoding="utf-8")
        print(f"packed {len(modules)} modules + entry -> {args.out} ({size} bytes), map -> {map_path}")
    else:
        print(f"packed {len(modules)} modules + entry -> {args.out} ({size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
