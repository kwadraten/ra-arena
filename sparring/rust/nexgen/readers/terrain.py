# SPDX-License-Identifier: GPL-3.0-only
# RA Arena 9b410e9, terrain.py, adapted 2027-01-01 for offline map loading only.
"""Offline, conservative ground candidates from YR map and local TMP archives."""

import base64
import struct
from hashlib import sha256

from atlas import load_map, unpack
from rules_model import MAX_BYTES, enabled, parse

TRACK, BUILD, WATER, BRIDGE, BLOCK, UNKNOWN, FOOT = (1 << i for i in range(7))
THEATERS = {
    "DESERT": ("desert", "des", "desert des isodesmd isodes"),
    "SNOW": ("snow", "sno", "snowmd snow sno isosnomd isosnow"),
    "URBAN": ("urban", "urb", "urban urb isourbmd isourb"),
    "NEWURBAN": ("urbann", "ubn", "urbann ubn isoubnmd isoubn"),
    "TEMPERATE": ("temperat", "tem", "temperat tem isotemmd isotemp"),
    "LUNAR": ("lunar", "lun", "lunar lun isolunmd isolun"),
}
LAND = [
    "Clear",
    "Ice",
    "Ice",
    "Ice",
    "Ice",
    "Tunnel",
    "Railroad",
    "Rock",
    "Rock",
    "Water",
    "Beach",
    "Road",
    "Road",
    "Clear",
    "Rough",
    "Rock",
]
MAPS = ["PCOFDUNE.MAP", "XHAILMARY.MAP", "TOUROFEGYPT.MAP", "XMP32S8.MAP"]


def lzo(data, expected):
    """Decode a single LZO1X block with exact input/output framing."""
    if not 1 <= expected <= 8192 or not data:
        raise ValueError("invalid block")
    pos, state = 0, 0
    out = bytearray()

    def take(n):
        nonlocal pos
        if n > len(data) - pos:
            raise ValueError("short LZO")
        pos += n
        return data[pos - n : pos]

    def byte():
        return take(1)[0]

    def length(field, mask):
        if field:
            return field
        while not (tail := byte()):
            mask += 255
        return mask + tail

    def literals(n):
        if len(out) + n > expected:
            raise ValueError("literal overflow")
        out.extend(take(n))
        return min(n, 4)

    if data[0] > 17:
        state = literals(byte() - 17)
    while True:
        cmd = byte()
        trail = cmd & 3
        if cmd < 16:
            if not state:
                state = literals(length(cmd, 15) + 3)
                continue
            n = 3 if state == 4 else 2
            distance = 1 + (cmd >> 2) + 4 * byte() + (2048 if state == 4 else 0)
        elif cmd >= 64:
            n = (cmd >> 5) + 1
            distance = 1 + ((cmd >> 2) & 7) + 8 * byte()
        else:
            mask = 31 if cmd >= 32 else 7
            n = 2 + length(cmd & mask, mask)
            pair = int.from_bytes(take(2), "little")
            distance, trail = divmod(pair, 4)
            if cmd >= 32:
                distance += 1
            else:
                distance += (cmd & 8) << 11
                if not distance:
                    if n != 3 or pos != len(data) or len(out) != expected:
                        raise ValueError("incorrect LZO end")
                    return out
                distance += 16384
        if distance > len(out) or len(out) + n > expected:
            raise ValueError("invalid LZO match")
        for _ in range(n):
            out.append(out[-distance])
        state = literals(trail)


def records(section):
    packed = base64.b64decode("".join(section[k] for k in sorted(section, key=int)), validate=True)
    pos, buf = 0, bytearray()
    while pos < len(packed):
        if pos + 4 > len(packed):
            raise ValueError("short header")
        n, size = struct.unpack_from("<HH", packed, pos)
        pos += 4
        if pos + n > len(packed) or len(buf) + size > 512**2 * 11 + 4:
            raise ValueError("bad chunk dimensions")
        buf.extend(lzo(packed[pos : pos + n], size))
        pos += n
    tail = len(buf) % 11
    if tail == 4 and buf[-4:] == bytes(4):
        del buf[-4:]
    if not buf or len(buf) % 11:
        raise ValueError(f"bad record size {len(buf)} {buf[-4:]}")
    cells = {}
    for x, y, tile, sub, z, _ in struct.iter_unpack("<hhiBBB", buf):
        if not (0 <= x < 512 and 0 <= y < 512) or (x, y) in cells:
            raise ValueError(f"invalid or duplicate cell {x} {y}")
        cells[x, y] = (tile, sub, z)
    return cells


def catalog(control, ext):
    sections = parse(control)[0]
    names = []
    for n in range(len(sections)):
        entry = sections.get(f"TileSet{n:04}")
        if entry is None:
            break
        count = int(entry.get("tilesinset", "-1"))
        if count < 0:
            break
        if "lasttilesinset" in entry or count + len(names) > 65535:
            raise ValueError("unsupported theater range")
        stem = entry.get("filename")
        names.extend(f"{stem}{i:02}.{ext}".upper() if stem else None for i in range(1, count + 1))
    if not names:
        raise ValueError("missing theater definitions")
    return names


def tmp(data):
    if not 16 <= len(data) <= MAX_BYTES:
        raise ValueError("invalid TMP size")
    w, h = struct.unpack_from("<II", data)
    if not 0 < w * h <= 65536 or 16 + 4 * w * h > len(data):
        raise ValueError("bad subtile table")
    result = {}
    for i in range(w * h):
        (off,) = struct.unpack_from("<I", data, 16 + 4 * i)
        if off:
            if not 16 + 4 * w * h <= off <= len(data) - 52:
                raise ValueError("bad TMP offset")
            result[i] = tuple(data[off + 41 : off + 43])
    return result


def assets(root, mixes, names):
    # Read only local data archives via the offline MIX reader.
    from mix_reader import MixArchive, mix_id

    tables, digests = {}, {}
    need = {mix_id(name): name for name in names}
    if len(need) != len(names):
        raise ValueError("ambiguous TMP names")
    for fname in ("expandmd01.mix", "ra2md.mix", "ra2.mix"):
        if not (root / fname).is_file():
            continue
        archive = MixArchive(root / fname)
        try:
            outer = {e.id: e for e in archive.entries}
            for mix in mixes.split():
                entry = outer.get(mix_id(mix + ".mix"))
                if not entry or not need:
                    continue
                if entry.size > 128 * 1024**2:
                    raise ValueError("oversize nested MIX")
                data = archive.read(entry)
                entries, body = MixArchive._parse(data)
                for e in entries:
                    name = need.pop(e.id, None)
                    if name:
                        if e.size > MAX_BYTES:
                            raise ValueError("oversize TMP")
                        part = data[body + e.offset : body + e.offset + e.size]
                        tables[name] = tmp(part)
                        digests[name] = sha256(part).digest()
        finally:
            archive.close()
    if need:
        raise ValueError(f"missing TMP files {list(need.values())[:8]}")
    h = sha256()
    for name in sorted(digests):
        h.update(name.encode("ascii") + b"\0" + digests[name])
    return tables, h.hexdigest()


def inside(header):
    _, _, base, height = map(int, header["size"].split(","))
    left, top, w, h = map(int, header.get("localsize", header["size"]).split(","))
    if not (
        0 < base <= 512
        and 0 < height <= 512
        and 0 <= left < left + w <= base
        and 0 <= top < top + h <= height
    ):
        raise ValueError("unsupported map bounds")
    left, top = max(left, 2), max(top, 2)
    w, h = min(w, base - left - 2), min(h, height - top - 6)
    return lambda x, y: geometry(base, left, top, w, h, x, y)


def geometry(base, left, top, w, h, x, y):
    x, y = ((v + 32768) % 65536 - 32768 for v in (x, y))

    def signed(v):
        return (v + 2**31) % 2**32 - 2**31

    return (
        signed(base + 2 * top) < x + y <= signed(base + 2 * (top + h + 1))
        and y - x < signed(base - 2 * left)
        and x - y < signed(2 * (left + w) - base)
    )


# VERA's authored-map cliff rule uses asymmetric offsets in map coordinates.
# All inputs come from the map and its public rule overrides.
CLIFF_PROBES = ((0, -1), (-1, 0), (2, 2), (1, 1), (-1, 1), (1, -1))


def behind_cliff(tiles, x, y, level):
    for dx, dy in CLIFF_PROBES:
        neighbor = tiles.get((x + dx, y + dy))
        if neighbor is not None and neighbor[2] >= level + 4:
            return True
    return False


def classify(meta, overlay, names, rules, *, cliff=False):
    if meta is None or meta[0] >= len(LAND):
        return UNKNOWN
    terrain, ramp = meta
    land = LAND[terrain]
    bits = WATER if land == "Water" else 0
    cliff_sensitive = land in ("Clear", "Water", "Beach", "Ice")
    if overlay != 255:
        if overlay >= len(names):
            return bits | UNKNOWN
        name = names[overlay]
        info = rules.get(name, {})
        if (
            overlay in (24, 25, 237, 238)
            or 74 <= overlay <= 101
            or 122 <= overlay <= 125
            or 205 <= overlay <= 236
        ):
            return bits | BRIDGE
        if enabled(info, "wall") or enabled(info, "isarock"):
            return BLOCK
        cliff_sensitive |= enabled(info, "railroad") or enabled(info, "nousetilelandtype")
        if name.startswith(("TIB", "GEM")):
            land = "Tiberium"
        elif enabled(info, "nousetilelandtype"):
            land = info.get("land", "")
    if cliff and cliff_sensitive:
        return BLOCK
    attrs = rules.get(land, {})
    if "track" not in attrs or "foot" not in attrs:
        return bits | UNKNOWN
    if land in ("Rock", "Wall"):
        bits |= BLOCK
    if not ramp and enabled(attrs, "buildable"):
        bits |= BUILD
    if float(attrs["track"].rstrip("%")) > 0:
        bits |= TRACK
    if float(attrs["foot"].rstrip("%")) > 0:
        bits |= FOOT
    return bits


def compress(cells):
    rows = []
    for x, y in sorted(cells, key=lambda p: (p[1], p[0])):
        flags, z = cells[x, y]
        if (
            rows
            and rows[-1][0] == y
            and rows[-1][1] + rows[-1][2] == x
            and rows[-1][3:] == [flags, z]
        ):
            rows[-1][2] += 1
        else:
            rows.append([y, x, 1, flags, z])
    return rows


def obstacles(sections, rules, art):
    from spatial import SHAPES, footprint

    gates = set()
    blocked = {(int(k) % 1000, int(k) // 1000) for k in sections.get("Terrain", {})}
    for row in sections.get("Structures", {}).values():
        parts = row.split(",")
        code = parts[1].strip()
        image = rules.get(code, {}).get("image", code)
        shape = art.get(image, {}).get("foundation", "1x1").lower()
        origin = int(parts[3]), int(parts[4])
        # A neutral gate may open or disappear. Keep the original movement
        # layer beneath it and never promise construction or safe passage.
        cells = footprint(shape if shape in SHAPES else "1x1", origin)[0]
        if enabled(rules.get(code, {}), "gate") and parts[0].strip().lower() == "neutral":
            gates.update(cells)
        else:
            blocked.update(cells)
    return blocked, gates


def occupied_mask(flags, cell, blocked, gates, valid):
    if cell in blocked:
        flags |= BLOCK
    if cell in gates:
        flags &= ~BUILD
    if flags & BLOCK or not valid(*cell):
        flags &= ~(TRACK | BUILD | FOOT)
    return flags


def build(data, rules_data, art_data, ini, yr):
    m = parse(data.decode("latin1").encode())[0]
    header = m["Map"]
    theater = header["theater"].upper()
    stem, ext, mixes = THEATERS[theater]
    control = load_map(ini / (stem + "md.ini"), None)
    names = catalog(control, ext)
    c = records(m["IsoMapPack5"])
    rules = parse(rules_data)[0]
    for section in rules.keys() & m.keys():
        rules[section].update(m[section])
    overlay = unpack(m["OverlayPack"]) if "OverlayPack" in m else bytes([255]) * 512**2
    ids = list(rules["OverlayTypes"].values())
    blocked, gates = obstacles(m, rules, parse(art_data)[0])
    valid = inside(header)
    keys = {
        (x, y): (names[i], s, z) if 0 <= i < len(names) else (names[0], 0, z)
        for (x, y), (i, s, z) in c.items()
    }
    tables, digest = assets(yr, mixes, {v[0] for v in keys.values()} - {None})
    cells = {}
    ramps = []
    cliffs = rules.get("General", {}).get("cliffbackimpassability") == "2"
    for (x, y), (name, sub, z) in keys.items():
        meta = tables.get(name, {}).get(sub)
        if meta and meta[1]:
            ramps.append((x, y))
        flags = classify(meta, overlay[y * 512 + x], ids, rules,
                         cliff=cliffs and behind_cliff(keys, x, y, z))
        cells[x, y] = (occupied_mask(flags, (x, y), blocked, gates, valid), z)
    return {
        "schema": 1,
        "source": sha256(data).hexdigest(),
        "rules": sha256(rules_data).hexdigest(),
        "theater": theater,
        "theater_sha256": sha256(control).hexdigest(),
        "art_sha256": sha256(art_data).hexdigest(),
        "tiles_sha256": digest,
        "z_model": "IsoMapPack5.ground",
        "ramps": sorted(ramps),
        "rows": compress(cells),
    }
