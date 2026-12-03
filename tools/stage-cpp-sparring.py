#!/usr/bin/env python3
"""Stage the organizer-owned C++ sparring bots inside the build environment.

Usage: python tools/stage-cpp-sparring.py --out NEW_DIR [--compiler cl]

The destination contains Themelios, Stardust, Iron and Turtle. It includes
1v1 four-sparring-bot round-robin presets on the four official maps
(ice, hail-mary, egypt, dune) with no built-in AI, Turtle 1v1 presets, and
legacy eight-seat presets for plot and plot-ore. With `--contestant DIR`
(a prebuilt artifact), also write `challenge-1v1-*.json` pairing the contestant
against each of the four C++ sparring bots (no built-in AI).
"""
from __future__ import annotations

import argparse
import json
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "sparring" / "cpp"
NAMES = ("themelios", "stardust", "iron")
TURTLE = "turtle"
ALL_SPARRING = (*NAMES, TURTLE)
MAPS_1V1 = ("ice", "hail-mary", "egypt", "dune")
CHALLENGE_PAIRS = (
    ("ice", "themelios"),
    ("hail-mary", "stardust"),
    ("egypt", "iron"),
    ("dune", "turtle"),
)


def configurations(destination: Path, contestant: Path | None = None) -> None:
    """Write configurations in staging so the C++ paths resolve next to them."""
    seats = [*(dict(bot=name) for name in NAMES),
             dict(bot="native-brutal", side=0), dict(bot="native-brutal", side=3),
             dict(bot="native-medium", side=6), dict(bot="native-medium", side=8),
             dict(bot="native-easy", side=9)]
    all_sparring = [dict(bot=bot, side=side) for bot, side in (
        ("themelios", 0), ("stardust", 1), ("iron", 5), ("themelios", 6),
        ("stardust", 2), ("iron", 7), ("themelios", 3), ("stardust", 4),
    )]
    fields = dict(rules="full", fogOfWar=False, rally=[52, 52],
                  trace="none", bots={name: dict(kind="cpp", path=name) for name in NAMES},
                  lineup=seats, unitCount=0, startingCredits=10000, superweapons=False,
                  shortGame=False, intervalFrames=16, botMs=600, workerMemoryMb=256,
                  maxGameMinutes=35, seed=498121141, repeats=1)
    for name in ("plot", "plot-ore"):
        presets = {
            name: dict(fields, map=name),
            f"all-sparring-{name}": dict(fields, map=name, lineup=all_sparring, waypoints=list(range(8))),
        }
        for preset, config in presets.items():
            (destination / f"{preset}.json").write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")

    # Official 1v1 four-sparring-bot round-robin presets (no built-in AI).
    duel_fields = dict(
        rules="full", shortGame=True, mcvRedeploy=True, fogOfWar=False, trace="none",
        bots={name: dict(kind="cpp", path=name) for name in ALL_SPARRING},
        side=2, unitCount=0, startingCredits=10000, superweapons=False,
        intervalFrames=16, botMs=600, workerMemoryMb=256,
        maxGameMinutes=35, seed=498121141, repeats=1,
    )
    for map_name in MAPS_1V1:
        (destination / f"1v1-{map_name}.json").write_text(
            json.dumps(dict(duel_fields, map=map_name), indent=2) + "\n",
            encoding="utf-8",
        )

    if contestant is not None:
        for map_name, opponent in CHALLENGE_PAIRS:
            challenge = dict(
                rules="full", map=map_name, shortGame=True, mcvRedeploy=True, fogOfWar=False,
                trace="own", traceBot="contestant",
                bots={
                    "contestant": dict(kind="cpp", path=str(contestant)),
                    opponent: dict(kind="cpp", path=opponent, hidden=True),
                },
                lineup=[dict(bot="contestant"), dict(bot=opponent)],
                side=2, unitCount=0, startingCredits=10000, superweapons=False,
                intervalFrames=16, botMs=600, workerMemoryMb=256,
                maxGameMinutes=35, seed=498121141, repeats=2,
            )
            (destination / f"challenge-1v1-{map_name}.json").write_text(
                json.dumps(challenge, indent=2) + "\n", encoding="utf-8"
            )

    for label, map_name, center in (
        ("urban", "XMP06T2.MAP", [54, 55]),
        ("b2", "b2", [88, 88]),
    ):
        config = dict(
            fields, map=map_name, rally=center, shortGame=True, maxGameMinutes=15,
            waypoints=[0, 1], repeats=2, scenarioSeed=498121141,
            bots={name: dict(kind="cpp", path=name) for name in (TURTLE, "iron")},
            lineup=[dict(bot=TURTLE, side=2), dict(bot="iron", side=6)],
        )
        (destination / f"turtle-vs-iron-{label}.json").write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")


def compile_dev_zig(zig: Path, src: Path, dst: Path, builder: dict) -> None:
    """Optional Win64 smoke build of our own trusted sources, never MSVC-ranked."""
    files, texts = builder["_scan_bot_dir"](src)
    metadata = builder["_validate_manifest"](files["bot.json"])
    sources = builder["_resolve_sources"](metadata, files)
    builder["_check_sdk_shadowing"](texts)
    source_sha = builder["_source_sha256"](files)
    dst.mkdir()
    binary = dst / "bot.exe"
    flags = ["-target", "x86_64-windows-gnu", "-std=c++20", "-O2", "-static"]
    subprocess.run([str(zig), "c++", *flags, "-I", str(ROOT / "examples/cpp-sdk"),
                    *sources, "-o", str(binary)], cwd=src, check=True, timeout=300)
    builder["_verify_binary"](binary, "win-x64")
    version = subprocess.check_output([str(zig), "version"], text=True, timeout=10).strip()
    if not version or not all(c.isascii() and (c.isalnum() or c in ".-+") for c in version):
        raise SystemExit("unexpected Zig version output")
    shutil.copyfile(files["bot.json"], dst / "bot.json")
    receipt = dict(schemaVersion=1, target="win-x64", sourceSha256=source_sha,
                   binarySha256=builder["_sha256_file"](binary), toolchain=f"zig-{version}-sparring-dev")
    (dst / "build.json").write_text(json.dumps(receipt) + "\n", encoding="utf-8")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path, required=True, help="new destination (parent must already exist)")
    ap.add_argument("--contestant", type=Path, help="prebuilt artifact to add to two eight-seat challenge configurations")
    toolchain = ap.add_mutually_exclusive_group()
    toolchain.add_argument("--compiler", help="trusted compiler path forwarded to build-cpp-bot.py")
    toolchain.add_argument("--dev-zig", type=Path, help="trusted portable zig.exe; unranked Windows sparring smoke only")
    args = ap.parse_args()
    out = Path(os.path.abspath(args.out))
    if os.path.lexists(out) or not out.parent.is_dir():
        ap.error("--out must not exist and its parent must exist")
    if not (SOURCE / "shared" / "ra_knowledge.hpp").is_file():
        ap.error("C++ baseline sources are missing; use a full checkout with sparring/cpp/")
    contestant = args.contestant.resolve(strict=True) if args.contestant is not None else None
    if contestant is not None and not all((contestant / name).is_file() for name in ("bot.json", "build.json")):
        ap.error("--contestant must name a staged C++ artifact, not a source directory")
    shared = sorted((SOURCE / "shared").glob("*.hpp"))
    zig = args.dev_zig.resolve(strict=True) if args.dev_zig else None
    if zig and (os.name != "nt" or not zig.is_file() or zig.suffix.lower() != ".exe"):
        ap.error("--dev-zig requires a Win64 Zig executable on Windows")
    builder = runpy.run_path(str(ROOT / "tools/build-cpp-bot.py")) if zig else None
    with tempfile.TemporaryDirectory(prefix="cpp-sparring-", dir=out.parent, ignore_cleanup_errors=True) as work:
        work = Path(work)
        compiled = work / "compiled"
        compiled.mkdir()
        for name in (*NAMES, TURTLE):
            src = work / "src" / name
            shutil.copytree(SOURCE / name, src, symlinks=True)
            for header in shared:
                path = src / header.name
                if os.path.lexists(path) or header.is_symlink() or not header.is_file():
                    raise SystemExit(f"invalid or conflicting shared header: {header.name}")
                shutil.copyfile(header, path, follow_symlinks=False)
            if zig:
                compile_dev_zig(zig, src, compiled / name, builder)
            else:
                call = [sys.executable, str(ROOT / "tools/build-cpp-bot.py"), "--bot", str(src),
                        "--out", str(compiled / name)]
                if args.compiler is not None:
                    call += ["--compiler", args.compiler]
                code = subprocess.run(call, cwd=ROOT, check=False).returncode
                if code != 0:
                    raise SystemExit(code)
        configurations(compiled, contestant)
        if os.path.lexists(out):
            raise SystemExit(f"destination appeared during staging: {out}")
        compiled.rename(out)
    print(out)


if __name__ == "__main__":
    main()
