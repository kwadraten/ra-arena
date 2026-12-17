"""Open-loop replay of a tapped Ares game (offline; no engine involved).

A `league.py --tap` run leaves `ares.tap.in[.gz]` and `ares.tap.out[.gz]` in each
game folder `NNNN/`. Because Ares is a deterministic function of (args, static
input files, stdin bytes), the recorded stdin can be re-fed to any binary.

    python replay.py check RUN/0000 [--bot BIN]
        Replay the recorded args; the produced stdout must equal .out exactly.
    python replay.py diverge RUN/0000 [--bot BIN] \
        (--variant 'name=--flags ...' ... | --ablate-each) [--full] [--jobs N] \
        --out RUNS/FILE.json
        Re-run per variant (recorded args + extra flags), compare reply lines
        to .out. Default kills at the first divergence; --full counts every
        differing reply (off-policy after the first). --ablate-each uses the
        binary's own registry modules.
    python replay.py summarize FILE.json ... --out RUNS/FILE.json
        Per-variant divergence statistics across games.

Bot args come from config.json -> bots.ares.args minus the output-creating
flags (--diagnostics, --metrics, --tap). The default binary is the run's frozen
ares-bot.exe in the parent directory. Static input files referenced by the args
must still exist; paths covered by the run's inputs.json sha256 map are verified.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import contextlib
import gzip
import json
import os
from pathlib import Path
import re
import shlex
import statistics
import subprocess
import sys
import threading
import time

import league
import registry

ROOT = league.ROOT
STRIP = {"--diagnostics", "--metrics", "--tap", "--learn-log"}
FILES1 = {"--rules", "--art", "--terrain", "--layer", "--params"}


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def tap(game, suffix):
    for name in (f"ares.tap.{suffix}", f"ares.tap.{suffix}.gz"):
        path = game / name
        if path.is_file():
            if name.endswith(".gz"):
                with gzip.open(path, "rb") as f:
                    return f.read()
            return path.read_bytes()
    raise ValueError(f"missing tap {suffix} in {game}")


def strip_args(args):
    """Drop flags that create_new their own output paths."""
    out = []
    i = 0
    while i < len(args):
        if args[i] in STRIP:
            i += 2
        else:
            out.append(args[i])
            i += 1
    return out


def static_inputs(game, args):
    """Every file flag value must exist; inputs.json sha256 entries are verified."""
    manifest = game.parent / "inputs.json"
    hashes = json.loads(manifest.read_text(encoding="utf-8-sig")).get("sha256", {}) \
        if manifest.is_file() else {}
    i = 0
    while i < len(args):
        if args[i] == "--atlas":
            check(i + 1 < len(args) and Path(args[i + 1]).is_file(),
                  f"missing static input {args[i + 1] if i + 1 < len(args) else '?'}")
            verify(hashes, args[i + 1])
            i += 3  # --atlas PATH KEY
        elif args[i] in FILES1:
            check(i + 1 < len(args) and Path(args[i + 1]).is_file(),
                  f"missing static input {args[i + 1] if i + 1 < len(args) else '?'}")
            verify(hashes, args[i + 1])
            i += 2
        else:
            i += 1


def verify(hashes, name):
    expected = hashes.get(str(Path(name).resolve()), hashes.get(name))
    if expected is not None:
        check(league.sha(Path(name)) == expected, f"static input changed: {name}")


def _default_bot(parent: Path, nt: bool = os.name == "nt") -> Path:
    primary = parent / ("ares-bot.exe" if nt else "ares-bot")
    fallback = parent / ("ares-bot" if nt else "ares-bot.exe")
    return primary if primary.is_file() or not fallback.is_file() else fallback


def load(game, bot):
    game = Path(game)
    cfg = json.loads((game / "config.json").read_bytes().decode("utf-8-sig"))
    args = strip_args(list(cfg["bots"]["ares"]["args"]))
    binary = Path(bot) if bot else _default_bot(game.parent)
    check(binary.is_file(), f"bot binary missing: {binary}")
    static_inputs(game, args)
    return binary, args, tap(game, "in"), tap(game, "out")


def field(line, key):
    try:
        return json.loads(line).get(key)
    except (ValueError, TypeError):
        return None


def _kill(proc):
    try:
        proc.kill()
    except OSError:
        pass


@contextlib.contextmanager
def _run_proc(binary, args, in_bytes, timeout):
    with subprocess.Popen([str(binary), *args], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
        err = []

        def read_err():
            try:
                err.append(proc.stderr.read())
            except (OSError, ValueError):
                pass

        def feed():
            try:
                proc.stdin.write(in_bytes)
                proc.stdin.close()
            except (BrokenPipeError, OSError, ValueError):
                pass

        err_t = threading.Thread(target=read_err, daemon=True)
        feed_t = threading.Thread(target=feed, daemon=True)
        err_t.start()
        feed_t.start()
        timer = threading.Timer(timeout, _kill, args=(proc,))
        timer.start()
        try:
            yield proc, err
        except BaseException:
            _kill(proc)
            raise
        finally:
            timer.cancel()
            proc.stdout.close()
            proc.wait()
            err_t.join(timeout=5)
            feed_t.join(timeout=1)


def replay(binary, args, in_bytes, timeout=900):
    """Full replay. Returns (stdout_bytes, exit code, stderr tail)."""
    with _run_proc(binary, args, in_bytes, timeout) as (proc, err):
        out = proc.stdout.read()
    return out, proc.returncode, (b"".join(err) or b"")[-2048:].decode("utf-8", "replace")


def first_mismatch(got, want):
    gl, wl = got.splitlines(), want.splitlines()
    for i, pair in enumerate(zip(gl, wl)):
        if pair[0] != pair[1]:
            return i
    return min(len(gl), len(wl)) if len(gl) != len(wl) else None


def divergence(binary, args, in_bytes, expected, full, timeout=900):
    """Streamed replay; kill at the first reply line that differs unless --full."""
    in_lines = in_bytes.splitlines()
    expected_lines = expected.splitlines(keepends=True)
    first, diffs, steps, killed = None, 0, 0, False
    with _run_proc(binary, args, in_bytes, timeout) as (proc, err):
        for i, raw in enumerate(proc.stdout):
            steps = i + 1
            want = expected_lines[i] if i < len(expected_lines) else None
            if raw != want:
                diffs += 1
                if first is None:
                    first = dict(reply_index=i, tick=field(raw, "tick"),
                                 frame=input_frame(in_lines, i))
                    if not full:
                        _kill(proc)
                        killed = True
                        break
    # A short reply stream (crash/early exit) diverges at the first missing line.
    if steps < len(expected_lines) and (full or first is None):
        if first is None:
            first = dict(reply_index=steps, tick=None, frame=input_frame(in_lines, steps))
        diffs += len(expected_lines) - steps
    return dict(first_divergence=first, steps_compared=steps,
                differing_steps=diffs if full else (diffs or None), exit=proc.returncode,
                killed=killed,
                stderr_tail=(b"".join(err) or b"")[-2048:].decode("utf-8", "replace"))


def input_frame(in_lines, index):
    """frame (or tick) of the input line the matching reply answered."""
    if index >= len(in_lines):
        return None
    got = field(in_lines[index], "frame")
    return got if got is not None else field(in_lines[index], "tick")


def cmd_check(a):
    binary, args, in_bytes, expected = load(a.game, a.bot)
    got, code, err = replay(binary, args, in_bytes)
    if got == expected:
        print(json.dumps(dict(ok=True, steps=len(expected.splitlines()), exit=code)))
        return 0
    i = first_mismatch(got, expected)
    in_lines = in_bytes.splitlines()
    gl = got.splitlines()
    if i is None:
        # Lines match but raw bytes differ (e.g. line endings or trailing data).
        i = next((n for n, pair in enumerate(zip(got, expected)) if pair[0] != pair[1]),
                 min(len(got), len(expected)))
        print(json.dumps(dict(ok=False, reply_index=None, byte_offset=i, exit=code,
                              produced=len(gl), expected=len(expected.splitlines()),
                              stderr=err)))
        return 1
    print(json.dumps(dict(ok=False, reply_index=i, exit=code,
                          tick=field(gl[i], "tick") if i < len(gl) else None,
                          frame=input_frame(in_lines, i),
                          produced=len(gl), expected=len(expected.splitlines()),
                          stderr=err)))
    return 1


def split_flags(flags):
    parts = shlex.split(flags, posix=(os.name != "nt"))
    if os.name == "nt":
        return [p[1:-1] if len(p) >= 2 and p[0] == p[-1] and p[0] in ("'", '"') else p
                for p in parts]
    return parts


def _validate_out(path):
    out = path.resolve()
    check(out.is_relative_to((ROOT / "runs").resolve()), "--out must live under runs/")
    check(out.parent.is_dir(), f"output directory missing: {out.parent}")
    check(not out.exists() and not out.is_symlink(), f"output file already exists: {out}")
    return out


def cmd_diverge(a):
    out = _validate_out(a.out)
    binary, args, in_bytes, expected = load(a.game, a.bot)
    variants = []
    seen = set()
    for spec in a.variant or ():
        name, sep, flags = spec.partition("=")
        check(sep and re.fullmatch(r"[a-zA-Z0-9_.-]{1,32}", name or ""), f"bad --variant {spec}")
        check(name not in seen, f"duplicate variant {name}")
        seen.add(name)
        variants.append((name, split_flags(flags)))
    if a.ablate_each:
        for m in registry.load(binary).modules:
            check(m not in seen, f"duplicate variant {m}")
            seen.add(m)
            variants.append((m, ["--ablate", m]))
    check(variants, "no variants requested")
    started = time.monotonic()
    got, code, err = replay(binary, args, in_bytes)
    base = dict(ok=got == expected, exit=code,
                mismatch=first_mismatch(got, expected),
                stderr_tail=err, seconds=round(time.monotonic() - started, 2))
    def one(item):
        name, extra = item
        t0 = time.monotonic()
        row = divergence(binary, [*args, *extra], in_bytes, expected, a.full)
        row.update(name=name, flags=extra, seconds=round(time.monotonic() - t0, 2))
        return row
    with ThreadPoolExecutor(max_workers=a.jobs) as pool:
        rows = list(pool.map(one, variants))
    doc = dict(schema=1, game=str(a.game), bot=str(binary), base_check=base,
               full=a.full, variants=rows)
    with out.open("x", encoding="utf-8") as f:
        json.dump(doc, f, indent=1)
    print(json.dumps(dict(base_ok=base["ok"], variants=len(rows),
                          diverged=sum(r["first_divergence"] is not None for r in rows))))
    return 0


def cmd_summarize(a):
    out = _validate_out(a.out)
    per = {}
    for path in a.files:
        doc = json.loads(Path(path).read_bytes())
        check(doc.get("schema") == 1, f"bad diverge file {path}")
        for v in doc["variants"]:
            row = per.setdefault(v["name"], dict(games=0, diverged=0, frames=[], crashes=0))
            row["games"] += 1
            row["crashes"] += int(v["exit"] != 0 and not v.get("killed"))
            first = v["first_divergence"]
            if first:
                row["diverged"] += 1
                if first.get("frame") is not None:
                    row["frames"].append(first["frame"])
    variants = {}
    for name, row in sorted(per.items()):
        frames = sorted(row["frames"])
        variants[name] = dict(games=row["games"], diverged=row["diverged"],
                              fraction=round(row["diverged"] / row["games"], 4),
                              first_frame_min=frames[0] if frames else None,
                              first_frame_median=(statistics.median(frames) if frames else None),
                              crashes=row["crashes"])
    with out.open("x", encoding="utf-8") as f:
        json.dump(dict(schema=1, games=len(a.files), variants=variants), f, indent=1)
    print(json.dumps(variants))
    return 0


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__,
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    for name in ("check", "diverge"):
        c = sub.add_parser(name)
        c.add_argument("game", type=Path)
        c.add_argument("--bot", type=Path)
    d = sub.choices["diverge"]
    d.add_argument("--variant", action="append", metavar="NAME=FLAGS")
    d.add_argument("--ablate-each", action="store_true")
    d.add_argument("--full", action="store_true")
    d.add_argument("--jobs", type=int, default=4, choices=range(1, 33))
    d.add_argument("--out", type=Path, required=True)
    s = sub.add_parser("summarize")
    s.add_argument("files", nargs="+", type=Path)
    s.add_argument("--out", type=Path, required=True)
    a = p.parse_args(argv)
    return {"check": cmd_check, "diverge": cmd_diverge, "summarize": cmd_summarize}[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError, TypeError, IndexError) as error:
        sys.exit(f"replay failed: {error}")
