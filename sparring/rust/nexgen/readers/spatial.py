# SPDX-License-Identifier: GPL-3.0-only
# RA Arena 9b410e9, spatial.py, adapted 2027-01-01 for offline map loading only.
SHAPES = frozenset(
    [
        "1x1",
        "2x1",
        "1x2",
        "2x2",
        "2x3",
        "3x2",
        "3x3",
        "3x5",
        "4x2",
        "3x3refinery",
        "1x3",
        "3x1",
        "4x3",
        "1x4",
        "1x5",
        "2x6",
        "2x5",
        "5x3",
        "4x4",
        "3x4",
        "6x4",
        "0x0",
    ]
)


def dimensions(name):
    if name.lower() not in SHAPES:
        raise ValueError(f"unsupported foundation: {name}")
    return tuple(map(int, name.lower().removesuffix("refinery").split("x")))


def footprint(name, origin=(0, 0), bib=False):
    w, h = dimensions(name)
    cells = {
        (origin[0] + x, origin[1] + y)
        for y in range(h)
        for x in range(w)
        if not (name.lower() == "3x3refinery" and (x, y) == (2, 1))
    }
    blocked = {p for p in cells if not bib or (p[0] + 1, p[1]) in cells}
    return cells, blocked
