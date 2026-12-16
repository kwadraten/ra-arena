"""Authored PCOFDUNE air/ground interventions, never a stock result.

Use league.py --fixture air-powered --side 1 --enemy-side 0 --opponent
native-brutal --mode yr:battle --no-shroud --frames 480 --record-economy.
Run the other names and --ablate air-cover or --ablate air-priority in fresh
output directories. air-dark starts without an enemy plant, but the AI can
build one. air-passive changes only NASAM Power. The three escort mixes have
the same head count and geometry but different cost. See check_air.py.
"""
MIXES = {"air-mix": ("MGTK", "MGTK", "SREF"), "air-mirage": ("MGTK",) * 3,
         "air-prism": ("SREF",) * 3}
AIR_FIXTURES = ("air-powered", "air-passive", "air-mobile", "air-clear", "air-redundant",
                "air-dark", *MIXES)
PAD = (60, 80)
GUN = (69, 78)
PLANT = (68, 82)
FACTORY = (72, 76)


def prepare_air(data, m, fixture, replace_section):
    wp = m.get("Waypoints", {})
    if (fixture not in AIR_FIXTURES or wp.get("0") != "81056" or wp.get("1") != "54082"
            or any(m.get(k) for k in ("Units", "Aircraft", "Infantry", "GAAIRC", "GAPOWR",
                                     "NASAM", "GAWEAP", "BEAG", "HTNK", "HTK", "MGTK", "SREF"))):
        raise ValueError("unexpected air fixture layout")
    sections = {k: dict(m.get(k, {})) for k in ("Structures", "Triggers", "Events", "Actions", "Tags")}
    buildings = sections["Structures"]
    if not buildings or any(not k.isdigit() for k in buildings):
        raise ValueError("missing or ambiguous structures")
    for row in buildings.values():
        parts = row.split(",")
        if parts[:7] == ["Neutral", "CAMORR08", "256", "64", "77", "0", "None"]:
            continue
        if len(parts) < 7 or 58 <= int(parts[3]) <= 74 and 74 <= int(parts[4]) <= 84:
            raise ValueError("occupied intervention area")
    sites = [(0, "GAAIRC", PAD), (0, "GAPOWR", (58, 76)),
             (1, "GAWEAP", FACTORY), (1, "GAPOWR", PLANT)]
    if fixture == "air-dark":
        sites.remove((1, "GAPOWR", PLANT))
    if fixture != "air-clear":
        sites.append((1, "NASAM", GUN))
    if fixture == "air-redundant":
        sites.append((1, "GAPOWR", (71, 81)))
    for i, (seat, code, (x, y)) in enumerate(sites):
        name = f"AirTest{i}"
        trigger, tag = f"F1DD00{i}1", f"F1DD00{i}2"
        buildings[str(max(map(int, buildings)) + 1)] = (
            f"Neutral,{code},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0")
        for key, ident, value in [
            ("Triggers", trigger, f"Neutral,<none>,{name},0,1,1,1,0"),
            ("Events", trigger, "1,13,0,0"),
            ("Actions", trigger, f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags", tag, f"0,{name},{trigger}"),
        ]:
            if any(k.casefold() == ident.casefold() for k in sections[key]):
                raise ValueError("air fixture trigger collision")
            sections[key][ident] = value
    for key, values in sections.items():
        data = replace_section(data, key, values)
    if fixture == "air-passive":
        data = replace_section(data, "NASAM", {"Power": 0})
    units = {i: f"<human player>,{code},256,66,{77+i},0,Guard,None,0,-1,0,-1,1,1"
             for i, code in enumerate(MIXES.get(fixture, ("HTNK",) * 3))}
    if fixture in MIXES:
        units[3] = "Computer,HTNK,256,69,76,0,Guard,None,0,-1,0,-1,1,1"
    if fixture == "air-mobile":
        units[3] = "Computer,HTK,256,69,76,0,Guard,None,0,-1,0,-1,1,1"
    data = replace_section(data, "Units", units)
    return replace_section(data, "Aircraft", {
        i: f"<human player>,BEAG,256,{59+i},79,0,Guard,None,0,-1,1,1" for i in range(2)})
