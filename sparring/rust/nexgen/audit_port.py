#!/usr/bin/env python3
"""Compare this source distribution with an unmodified upstream checkout.
--deps accepts the rustc non-test *.d input manifest for this build.
Counts source inclusion, not behavioral equivalence.
"""

# SPDX-License-Identifier: GPL-3.0-only
import argparse
import collections
import json
import subprocess
from pathlib import Path

from verify_result import check, digest

REV = "ccf1bc8709245004c12434c5b4c24e7bb8fd08f5"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("origin", type=Path)
    parser.add_argument("--deps", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent

    def git(*items):
        return subprocess.check_output(["git", "-C", args.origin, *items], text=True)

    check(git("rev-parse", "HEAD").strip() == REV, "different NexGen revision")
    check(not git("status", "--porcelain", "--untracked-files=no"), "dirty upstream")
    paths = sorted(git("ls-files", "bot/").splitlines())
    deps = set()
    for s in args.deps.read_text().splitlines()[0].split():
        if s.startswith("src/") or "/bot/rust/src/" in s:
            deps.add("bot/rust/" + s.split("/bot/rust/")[-1])
    check(
        "bot/rust/src/brain.rs" in deps and "bot/rust/src/arena.rs" in deps,
        "bad executable manifest",
    )

    def strip_trailing_space(path):
        return b"\n".join(x.rstrip(b" \t") for x in path.read_bytes().splitlines()).rstrip(b"\n")

    rows = []
    for name in paths:
        a = digest(args.origin / name)
        b = digest(root / name) if (root / name).exists() else None
        label = "unchanged" if a == b else "adapted" if b else "omitted"
        if (
            label == "adapted"
            and name.endswith(".rs")
            and strip_trailing_space(args.origin / name) == strip_trailing_space(root / name)
        ):
            label = "whitespace_only"
        rows.append(
            {
                "path": name,
                "upstream": a,
                "port": b,
                "status": label,
                "release_rust_input": name in deps,
            }
        )
    aux = {}
    for p in sorted((root / "bot/native").glob("*.hpp")):
        src = Path("tools/ra2yrcpp-src/src") / p.name
        check(digest(args.origin / src) == digest(p), p.name)
        aux[str(src)] = digest(p)
    sheets = {}
    for p in sorted((root / "YURI").glob("*.xlsx")):
        check(digest(args.origin / "YURI" / p.name) == digest(p), p.name)
        sheets[p.name] = digest(p)
    brains = [
        r for r in rows if r["path"].startswith("bot/rust/src/brain/") and r["path"].endswith(".rs")
    ]
    counts = {
        "files": len(paths),
        "status": collections.Counter(r["status"] for r in rows),
        "brain_rs": len(brains),
        "brain_in_release": sum(r["release_rust_input"] for r in brains),
        "brain_omitted": sum(r["status"] == "omitted" for r in brains),
        "sheets": len(sheets),
    }
    check(counts["brain_omitted"] == 0 and len(sheets) == 14, "incomplete release")
    inventory = {
        "upstream": REV,
        "totals": counts,
        "upstream_bot": rows,
        "new_rust_inputs": sorted(deps.difference(paths)),
        "native_headers": aux,
        "sheets": sheets,
    }
    args.out.write_text(json.dumps(inventory, ensure_ascii=False, indent=2) + "\n")
    print(counts)


if __name__ == "__main__":
    main()
