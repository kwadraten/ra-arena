#!/usr/bin/env python3
"""Use existing offline map readers from RA Arena to supply both 1v1 seats.
Never pass the selected opponent seat, savegame, replay or engine to a bot."""

import argparse
import json
import pathlib
import sys


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument(
        "root",
        type=pathlib.Path,
        help="Arena checkout containing ini/, runtime/yr/ and third_party/vera20k/tools/",
    )
    ap.add_argument("out", type=pathlib.Path)
    ap.add_argument("entries", nargs="+")
    ap.add_argument("--readers", type=pathlib.Path)
    ap.add_argument("--terrain", type=pathlib.Path, help="directory of precomputed *.MAP.json")
    ap.add_argument("--ini", type=pathlib.Path)
    a = ap.parse_args()
    sys.path.insert(0, str(a.root.resolve() / "third_party/vera20k/tools"))
    sys.path.insert(0, str(a.readers or pathlib.Path(__file__).resolve().parent / "readers"))
    import atlas
    import terrain

    game = a.root / "runtime/yr"
    ini = a.ini or a.root / "ini"
    rules = (ini / "rulesmd.ini").read_bytes()
    art = (ini / "artmd.ini").read_bytes()
    import hashlib

    a.out.mkdir(exist_ok=True, parents=True)
    for entry in a.entries:
        name = entry.upper()
        if not name.endswith(".MAP") or pathlib.Path(name).name != name:
            ap.error("expected a stock .MAP name")
        data = atlas.load_map(game / "multimd.mix", name)
        sections = atlas.parse(data.decode("latin1").encode())[0]
        seats = [n for n in range(8) if str(n) in sections["Waypoints"]]
        snapshot = atlas.build(data, rules, seats)
        snapshot["name"] = name
        ids = list(atlas.parse(rules)[0]["OverlayTypes"].values())
        amounts = (
            atlas.unpack(sections["OverlayDataPack"])
            if "OverlayDataPack" in sections
            else bytes(512 * 512)
        )
        ore = []
        for i, k in enumerate(atlas.unpack(sections["OverlayPack"])):
            if k >= len(ids) or k == 255 or not ids[k].startswith(("TIB", "GEM")):
                continue
            ore.append([i % 512, i // 512, amounts[i] + 1, int(ids[k].startswith("GEM"))])
        if len(ore) != snapshot["ore_cells"] + snapshot["gem_cells"]:
            raise ValueError("ore count")
        # Tile coordinates are a backwards-compatible extension. Both get exactly this file.
        snapshot["ore"] = ore
        t = (
            json.loads((a.terrain / (name + ".json")).read_bytes())
            if a.terrain
            else terrain.build(data, rules, art, ini, game)
        )
        if (
            any(t[k] != snapshot[k] for k in ("source", "rules"))
            or t["art_sha256"] != hashlib.sha256(art).hexdigest()
        ):
            raise ValueError("input mismatch")
        for suffix, content, maximum in (("atlas", snapshot, 1024**2), ("terrain", t, 8 * 1024**2)):
            raw = json.dumps(content, separators=(",", ":")).encode()
            if len(raw) > maximum:
                raise ValueError("snapshot too big")
            (a.out / f"{name}.{suffix}.json").write_bytes(raw)
        print(
            name,
            len(seats),
            "starts,",
            len(ore),
            "ore tiles,",
            sum(r[2] for r in t["rows"]),
            "terrain cells",
            snapshot["source"] + "-" + snapshot["rules"],
        )


if __name__ == "__main__":
    main()
