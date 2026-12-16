"""Isolate the virtual V3 in PCOFDUNE. Use only with verification/league.py.

Example from the Ares workspace: python -B research/verification/league.py
--fixture v3-factory --side 0 --enemy-side 6 --opponent script --entry direct
--ablate fronts --ablate economy --mode yr:battle --frames 2496 --credits 1000
--record-economy --no-shroud --out ../../../runs/ares-v3-factory-<label>
The scenario transfers targets at frame 16 and disables paid repairs.
"""
# Positions are map cells. Keep all geometry fixed for the interception and
# offline comparisons. The only difference in the latter is grid power.
V3_CASES = {
    "v3-factory": ("NAWEAP", 47, 1, None),
    "v3-close": ("NAWEAP", 40, 1, None),
    "v3-edge": ("NAWEAP", 53, 1, None),
    "v3-power": ("GAPOWR", 47, 1, None),
    "v3-yard": ("NACNST", 47, 1, None),
    "v3-defense": ("NAWEAP", 47, 1, True),
    "v3-dark": ("NAWEAP", 47, 1, False),
    "v3-mixed": ("NAWEAP", 47, 1, "mixed"),
    "v3-salvo": ("NAWEAP", 47, 3, True),
}
TARGET = (35, 75)


def prepare_v3(data, m, fixture, replace_section):
    layout = m.get("Waypoints", {})
    if (fixture not in V3_CASES or layout.get("0") != "81056" or layout.get("1") != "54082"
            or any(m.get(k) for k in ("Infantry", "Units", "V3", "V3Launcher", "V3ROCKET",
                                      "V3WH", "V3EWH", "NAWEAP", "NACNST", "GAPOWR",
                                      "NAFLAK", "NAPOWR"))):
        raise ValueError("unexpected V3 site or rule override")
    code, x, count, defense = V3_CASES[fixture]
    parts = {k: dict(m.get(k, {})) for k in ("Structures", "Triggers", "Events", "Actions", "Tags")}
    sites = [(code, *TARGET)]
    if defense == "mixed":
        sites.extend([("NACNST", 35, 80), ("GAPOWR", 36, 72)])
    elif defense is not None:
        sites.append(("NAFLAK", 39, 75))
        if defense:
            sites.append(("NAPOWR", 31, 77))
    start = max(map(int, parts["Structures"]), default=0)
    for i, (name, bx, by) in enumerate(sites, 1):
        event, tag = (f"F1B3{i:02X}{j:02X}" for j in (1, 2))
        for section, key, value in [
            ("Triggers", event, f"Neutral,<none>,V3Test{i},0,1,1,1,0"),
            ("Events", event, "1,13,0,0"),
            ("Actions", event, "1,14,0,4476,0,0,0,0,A"),
            ("Tags", tag, f"0,V3Test{i},{event}"),
        ]:
            if any(k.casefold() == key.casefold() for k in parts[section]):
                raise ValueError("occupied V3 trigger")
            parts[section][key] = value
        parts["Structures"][str(start+i)] = (
            f"Neutral,{name},256,{bx},{by},0,{tag},0,0,1,0,0,None,None,None,0,0")
        parts[name] = {"ClickRepairable": "no"}
    parts["Units"] = {
        i: f"<human player>,V3,256,{x},{y},64,Guard,None,0,-1,0,-1,1,1"
        for i, y in enumerate((76, 74, 78)[:count])
    }
    for name, contents in parts.items():
        data = replace_section(data, name, contents)
    return data
