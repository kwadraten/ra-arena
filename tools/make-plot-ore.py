#!/usr/bin/env python3
"""Derive the benchmark ore map from the exact community YiKuaiDi.yrm.

Usage: python tools/make-plot-ore.py INPUT_YIKUAIDI_YRM NEW_OUTPUT_YRM
The script does not distribute the base map or overwrite an existing file.
"""
from __future__ import annotations

import argparse
import hashlib
from pathlib import Path

BASE_SHA256 = "e5b375fd96078566ca689e3327f6419cbe2968637447531ee3089320803f4821"
ORE_SHA256 = "ae35dbad1f3c269edac49dc7008778034cb6752700ff869fb8e2249cf48f85b2"
ORE_CELLS = (57035, 66043, 74056, 61069, 50065, 37051, 39040, 50053)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        base = args.source.read_bytes()
        if hashlib.sha256(base).hexdigest() != BASE_SHA256:
            parser.error(f"unexpected input map SHA-256; expected {BASE_SHA256}")
        terrain = [b"", b"[Terrain]", *(f"{cell}=TIBTRE01".encode("ascii") for cell in ORE_CELLS)]
        ore = b"\r\n".join(base.splitlines() + terrain) + b"\r\n"
        if hashlib.sha256(ore).hexdigest() != ORE_SHA256:
            parser.error("derived map did not match the benchmark fingerprint")
        with args.destination.open("xb") as output:
            output.write(ore)
    except OSError as exc:
        parser.error(str(exc))
    print(f"{args.destination}: {ORE_SHA256}")


if __name__ == "__main__":
    main()
