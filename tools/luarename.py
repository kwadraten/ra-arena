#!/usr/bin/env python3
"""Scope-aware deterministic shortening of local identifiers in Lua source.

This is a binding-preserving transform validated structurally:

- A small recursive-descent parser implements the full Lua statement and
  expression grammar (precedence climbing included), tracking block scopes.
  Anything outside the grammar aborts renaming for the whole file.
- Only statement-locals (`local a, b = ...`), `local function` names and
  function parameters are renamed. for-loop control variables, function
  statement names, `self`, goto labels and all field/method names are left
  untouched — and additionally banned from the replacement alphabet.
- Any file containing goto/labels is left unrenamed (jumps into scope).
- Resolution mirrors Lua scoping: statement-locals bind after the declaring
  statement, `local function` inside its own body, parameters in their body,
  and repeat-block locals inside the `until` condition.
- Replacement names never collide with any declared name or any global/
  field name of the file; overlapping binding spans never share a name.
- try_rename verifies the result by re-parsing the renamed token stream and
  requiring an identical binding structure (same declaration positions,
  same usage positions, same global set). If verification fails the file is
  left unrenamed.

The output is deterministic for fixed input.
"""

KEYWORDS = {
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function",
    "goto", "if", "in", "local", "nil", "not", "or", "repeat", "return",
    "then", "true", "until", "while",
}

BINOP_PRI = {
    "or": (1, 1), "and": (2, 2),
    "<": (3, 3), ">": (3, 3), "<=": (3, 3), ">=": (3, 3), "~=": (3, 3), "==": (3, 3),
    "|": (4, 4), "~": (5, 5), "&": (6, 6), "<<": (7, 7), ">>": (7, 7),
    "..": (9, 8),  # right associative
    "+": (10, 10), "-": (10, 10),
    "*": (11, 11), "/": (11, 11), "//": (11, 11), "%": (11, 11),
    "^": (14, 13),  # right associative
}
UNOP_PRI = 12
UNOPS = {"not", "-", "#", "~"}

TOKEN_CHARS = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_")


def is_name(text):
    return (text and text not in KEYWORDS
            and (text[0].isalpha() or text[0] == "_")
            and all(c in TOKEN_CHARS for c in text))


def is_number(text):
    return bool(text) and (text[0].isdigit() or text[0] == ".")


def is_string(text):
    return bool(text) and text[0] in "\"'["


class RenameError(Exception):
    pass


def short_names():
    singles = [chr(c) for c in range(ord("a"), ord("z") + 1)]
    singles += [chr(c) for c in range(ord("A"), ord("Z") + 1)]
    for s in singles:
        yield s
    for a in singles:
        for b in singles:
            yield a + b


class Parser:
    def __init__(self, toks):
        self.toks = toks
        self.n = len(toks)
        self.pos = 0
        self.bindings = []   # {name, scope, decl, start, end, skip, newname}
        self.decl = {}       # token idx -> binding
        self.assign = {}     # token idx -> binding
        self.banned = set()  # names unusable as replacements
        self.has_goto = False

    # ---- scope helpers -------------------------------------------------
    def scope(self, parent):
        return {"parent": parent}

    def close_scope(self, sc, end_idx):
        for b in self.bindings:
            if b["scope"] is sc and b["end"] is None:
                b["end"] = end_idx

    def declare(self, name, sc, idx, skip=False):
        b = {"name": name, "scope": sc, "decl": idx, "start": None,
             "end": None, "skip": skip, "newname": None}
        self.bindings.append(b)
        if idx >= 0:
            self.decl[idx] = b
        return b

    def lookup(self, sc, idx, name):
        chain = set()
        s = sc
        while s is not None:
            chain.add(id(s))
            s = s["parent"]
        best = None
        for b in self.bindings:
            if b["name"] != name or b["start"] is None:
                continue
            if idx < b["start"]:
                continue
            if b["end"] is not None and idx >= b["end"]:
                continue
            if id(b["scope"]) not in chain:
                continue
            if best is None or b["decl"] > best["decl"]:
                best = b
        return best

    def use(self, sc, idx):
        text = self.toks[idx]
        b = self.lookup(sc, idx, text)
        if b is not None:
            self.assign[idx] = b
        else:
            self.banned.add(text)

    # ---- token access --------------------------------------------------
    def peek(self, ahead=0):
        i = self.pos + ahead
        return self.toks[i] if i < self.n else None

    def next(self):
        t = self.toks[self.pos] if self.pos < self.n else None
        self.pos += 1
        return t

    def expect(self, text):
        if self.peek() != text:
            raise RenameError(f"expected {text!r} at {self.pos}, got {self.peek()!r}")
        self.pos += 1

    # ---- names ---------------------------------------------------------
    def scan_name(self, sc, idx):
        """Name usage unless preceded by '.' or ':'."""
        prev = self.toks[idx - 1] if idx > 0 else ""
        text = self.toks[idx]
        if prev in (".", ":"):
            self.banned.add(text)
        else:
            self.use(sc, idx)

    # ---- expressions ---------------------------------------------------
    def parse_explist(self, sc):
        self.parse_exp(sc)
        while self.peek() == ",":
            self.next()
            self.parse_exp(sc)

    def parse_exp(self, sc, limit=0):
        if self.peek() in UNOPS:
            self.next()
            self.parse_exp(sc, UNOP_PRI)
        else:
            self.parse_simpleexp(sc)
        while True:
            t = self.peek()
            pri = BINOP_PRI.get(t)
            if pri is None or pri[0] <= limit:
                break
            self.next()
            self.parse_exp(sc, pri[1])

    def parse_simpleexp(self, sc):
        t = self.peek()
        if t in ("nil", "true", "false", "...") or is_number(t) or is_string(t):
            self.next()
            return
        if t == "function":
            self.next()
            self.parse_funcbody(sc, method=False)
            return
        if t == "{":
            self.parse_constructor(sc)
            return
        self.parse_suffixedexp(sc)

    def parse_primaryexp(self, sc):
        t = self.peek()
        if t == "(":
            self.next()
            self.parse_exp(sc)
            self.expect(")")
            return
        if is_name(t):
            idx = self.pos
            self.next()
            self.scan_name(sc, idx)
            return
        raise RenameError(f"unexpected token in primaryexp: {t!r} at {self.pos}")

    def parse_funcargs(self, sc):
        t = self.peek()
        if t == "(":
            self.next()
            if self.peek() != ")":
                self.parse_explist(sc)
            self.expect(")")
            return
        if t == "{":
            self.parse_constructor(sc)
            return
        if is_string(t) and t[0] in "\"'":
            self.next()
            return
        if is_string(t):
            # long-bracket string argument
            self.next()
            return
        raise RenameError(f"bad funcargs: {t!r} at {self.pos}")

    def parse_suffixedexp(self, sc):
        self.parse_primaryexp(sc)
        while True:
            t = self.peek()
            if t == ".":
                self.next()
                idx = self.pos
                if not is_name(self.peek()):
                    raise RenameError("expected field name")
                self.next()
                self.banned.add(self.toks[idx])
            elif t == "[":
                self.next()
                self.parse_exp(sc)
                self.expect("]")
            elif t == ":":
                self.next()
                idx = self.pos
                if not is_name(self.peek()):
                    raise RenameError("expected method name")
                self.next()
                self.banned.add(self.toks[idx])
                self.parse_funcargs(sc)
            elif t == "(" or t == "{" or (is_string(t) or t == "["):
                # call with sugar args; long-bracket strings tokenize as '['-led
                if t == "[" and not is_string(self.peek()):
                    break  # actually indexing without a dot? no — handled above
                self.parse_funcargs(sc)
            else:
                break

    def parse_constructor(self, sc):
        self.expect("{")
        while self.peek() != "}":
            t = self.peek()
            if t == "[":
                self.next()
                self.parse_exp(sc)
                self.expect("]")
                self.expect("=")
                self.parse_exp(sc)
            elif is_name(t) and self.peek(1) == "=":
                idx = self.pos
                self.next()
                self.next()  # '='
                self.banned.add(self.toks[idx])  # key name: never a reference
                self.parse_exp(sc)
            else:
                self.parse_exp(sc)
            if self.peek() in (",", ";"):
                self.next()
            elif self.peek() != "}":
                raise RenameError(f"bad constructor separator: {self.peek()!r}")
        self.expect("}")

    def parse_funcbody(self, sc, method):
        fscope = self.scope(sc)
        self.expect("(")
        params = []
        if self.peek() != ")":
            while True:
                if self.peek() == "...":
                    self.next()
                    break
                if not is_name(self.peek()):
                    raise RenameError("bad parameter list")
                idx = self.pos
                self.next()
                params.append((self.toks[idx], idx))
                if self.peek() != ",":
                    break
                self.next()
        self.expect(")")
        body_start = self.pos
        for name, idx in params:
            b = self.declare(name, fscope, idx)
            b["start"] = body_start
        if method:
            b = self.declare("self", fscope, -1, skip=True)
            b["start"] = body_start
        self.parse_block(fscope)
        self.expect("end")
        self.close_scope(fscope, self.pos)

    # ---- statements ----------------------------------------------------
    def parse_block(self, sc):
        """Parse statements until EOF or a block closer; the caller consumes
        the closer. Returns nothing."""
        while self.pos < self.n:
            t = self.peek()
            if t in ("end", "else", "elseif", "until") or t is None:
                return
            self.parse_stmt(sc)

    def parse_stmt(self, sc):
        t = self.peek()
        if t == ";":
            self.next()
            return
        if t == "if":
            self.next()
            self.parse_exp(sc)
            self.expect("then")
            inner = self.scope(sc)
            self.parse_block(inner)
            self.close_scope(inner, self.pos)
            while self.peek() == "elseif":
                self.next()
                self.parse_exp(sc)
                self.expect("then")
                inner = self.scope(sc)
                self.parse_block(inner)
                self.close_scope(inner, self.pos)
            if self.peek() == "else":
                self.next()
                inner = self.scope(sc)
                self.parse_block(inner)
                self.close_scope(inner, self.pos)
            self.expect("end")
            return
        if t == "while":
            self.next()
            self.parse_exp(sc)
            self.expect("do")
            inner = self.scope(sc)
            self.parse_block(inner)
            self.expect("end")
            self.close_scope(inner, self.pos)
            return
        if t == "do":
            self.next()
            inner = self.scope(sc)
            self.parse_block(inner)
            self.expect("end")
            self.close_scope(inner, self.pos)
            return
        if t == "for":
            self.next()
            if not is_name(self.peek()):
                raise RenameError("bad for variable")
            control = []
            idx = self.pos
            self.next()
            control.append((self.toks[idx], idx))
            while self.peek() == ",":
                self.next()
                if not is_name(self.peek()):
                    raise RenameError("bad for variable")
                idx = self.pos
                self.next()
                control.append((self.toks[idx], idx))
            if self.peek() == "=":
                self.next()
                self.parse_explist(sc)  # start, stop, step
            elif self.peek() == "in":
                self.next()
                self.parse_explist(sc)
            else:
                raise RenameError("bad for statement")
            self.expect("do")
            inner = self.scope(sc)
            body_start = self.pos
            for name, cidx in control:
                b = self.declare(name, inner, cidx, skip=True)
                b["start"] = body_start
            self.parse_block(inner)
            self.expect("end")
            self.close_scope(inner, self.pos)
            return
        if t == "repeat":
            self.next()
            inner = self.scope(sc)
            self.parse_block(inner)
            self.expect("until")
            self.parse_exp(inner)  # condition sees the block's locals
            self.close_scope(inner, self.pos)
            return
        if t == "function":
            self.next()
            # function a.b.c:m() — names are field access, only the first is
            # a (global or local) reference.
            idx = self.pos
            if not is_name(self.peek()):
                raise RenameError("bad function name")
            self.next()
            self.scan_name(sc, idx)
            method = False
            while self.peek() in (".", ":"):
                sep = self.next()
                idx = self.pos
                if not is_name(self.peek()):
                    raise RenameError("bad function name part")
                self.next()
                self.banned.add(self.toks[idx])
                if sep == ":":
                    method = True
            self.parse_funcbody(sc, method=method)
            return
        if t == "local":
            self.next()
            if self.peek() == "function":
                self.next()
                idx = self.pos
                if not is_name(self.peek()):
                    raise RenameError("bad local function name")
                self.next()
                # visible inside its own body: bind before parsing the body
                b = self.declare(self.toks[idx], sc, idx)
                b["start"] = self.pos
                self.parse_funcbody(sc, method=False)
                # scope of the local ends with the enclosing block; nothing to do
                return
            names = []
            if not is_name(self.peek()):
                raise RenameError("bad local statement")
            idx = self.pos
            self.next()
            names.append((self.toks[idx], idx))
            while self.peek() == ",":
                self.next()
                if not is_name(self.peek()):
                    raise RenameError("bad local statement")
                idx = self.pos
                self.next()
                names.append((self.toks[idx], idx))
            if self.peek() == "=":
                self.next()
                self.parse_explist(sc)
            # statement-locals bind AFTER the whole statement
            start = self.pos
            for name, nidx in names:
                b = self.declare(name, sc, nidx)
                b["start"] = start
            return
        if t == "return":
            self.next()
            t2 = self.peek()
            if t2 not in (None, "end", "else", "elseif", "until", ";"):
                self.parse_explist(sc)
            if self.peek() == ";":
                self.next()
            return
        if t == "break":
            self.next()
            return
        if t == "goto":
            self.next()
            if not is_name(self.peek()):
                raise RenameError("bad goto")
            self.next()
            self.has_goto = True
            return
        if t == "::":
            self.next()
            if not is_name(self.peek()):
                raise RenameError("bad label")
            self.next()
            self.expect("::")
            self.has_goto = True
            return
        # expression statement: function call or assignment
        self.parse_suffixedexp(sc)
        if self.peek() in ("=", ","):
            while True:
                self.next()  # '=' or ','
                if self.toks[self.pos - 1] == ",":
                    self.parse_suffixedexp(sc)
                    if self.peek() not in ("=", ","):
                        raise RenameError("bad assignment target list")
                    continue
                self.parse_explist(sc)
                break
        # else it was a plain call statement


def parse_and_bind(toks):
    p = Parser(toks)
    root = p.scope(None)
    p.parse_block(root)
    if p.pos != p.n:
        raise RenameError(f"trailing tokens at {p.pos}")
    p.close_scope(root, p.n)
    return p


def assign_names(parser):
    """Deterministically pick replacement names. Returns count of renamed
    bindings. Mutates binding['newname']."""
    decls = []
    for b in parser.bindings:
        if b["skip"] or b["decl"] < 0 or len(b["name"]) <= 1:
            continue
        uses = sum(1 for v in parser.assign.values() if v is b)
        decls.append((b, uses + 1))

    declared_names = {b["name"] for b in parser.bindings}
    pool = []
    for cand in short_names():
        if cand in KEYWORDS or cand in parser.banned or cand in declared_names:
            continue
        pool.append(cand)
        if len(pool) >= len(decls) + 4:
            break

    def span(b):
        end = b["end"] if b["end"] is not None else 10 ** 9
        return b["decl"], end

    def conflicts(b1, b2):
        s1, e1 = span(b1)
        s2, e2 = span(b2)
        # conservative: ANY overlap of visibility spans forbids sharing.
        return not (e1 <= s2 or e2 <= s1)

    decls.sort(key=lambda bc: (-bc[1] * (len(bc[0]["name"]) - 1), bc[0]["decl"]))
    renamed = 0
    for b, cnt in decls:
        if (len(b["name"]) - 1) * cnt <= 0:
            continue
        for cand in pool:
            others = [o for o in decls if o[0]["newname"] == cand]
            if not any(conflicts(b, o[0]) for o in others):
                savings = (len(b["name"]) - len(cand)) * cnt
                if savings > 0:
                    b["newname"] = cand
                    renamed += 1
                break
    return renamed


def verify_rebind(toks, renamed, parser):
    """Re-parse the renamed token stream and require the exact same binding
    structure: same declaration positions, same usage positions, same set of
    unresolved (global) names."""
    try:
        p2 = parse_and_bind(renamed)
    except RenameError:
        return False
    if sorted(p2.decl) != sorted(parser.decl):
        return False
    if sorted(p2.assign) != sorted(parser.assign):
        return False
    if len(p2.bindings) != len(parser.bindings):
        return False
    for b1, b2 in zip(parser.bindings, p2.bindings):
        if b1["decl"] != b2["decl"] or b1["start"] != b2["start"] or b1["end"] != b2["end"]:
            return False
    # usage bindings must resolve to the SAME declaration in both parses:
    # this is the core no-capture/no-loss invariant.
    order = {id(b): k for k, b in enumerate(parser.bindings)}
    order2 = {id(b): k for k, b in enumerate(p2.bindings)}
    for idx in parser.assign:
        k1 = order[id(parser.assign[idx])]
        k2 = order2[id(p2.assign[idx])]
        if k1 != k2:
            return False
    # the renamed stream must not introduce NEW unresolved globals, and every
    # previously unresolved usage must still be unresolved. (Renamed short
    # names appear in p2.banned only if something FAILED to bind, so equality
    # of unresolved usage INDEX sets is the precise check: approximate it via
    # banned-set growth — a renamed token wrongly unresolved adds its short
    # name to p2.banned.)
    extras = p2.banned - parser.banned
    for x in extras:
        if any(b["newname"] == x for b in parser.bindings):
            return False
    # every renamed decl/assign token must now carry the replacement name
    for idx, b in parser.assign.items():
        if b["newname"] and renamed[idx] != b["newname"]:
            return False
    for idx, b in parser.decl.items():
        if b["newname"] and renamed[idx] != b["newname"]:
            return False
    return True


def try_rename(toks):
    """Full pipeline. Returns renamed token texts, or None if the file is
    unsuitable (grammar outside the subset, goto/labels, verification failure)."""
    try:
        parser = parse_and_bind(toks)
    except (RenameError, IndexError):
        return None
    if parser.has_goto:
        return None
    assign_names(parser)
    if not any(b["newname"] for b in parser.bindings):
        return toks, parser  # nothing to gain but parseable: identity
    renamed = list(toks)
    for idx, b in parser.decl.items():
        if b["newname"]:
            renamed[idx] = b["newname"]
    for idx, b in parser.assign.items():
        if b["newname"]:
            renamed[idx] = b["newname"]
    try:
        if not verify_rebind(toks, renamed, parser):
            return None
    except Exception:
        return None
    return renamed, parser
