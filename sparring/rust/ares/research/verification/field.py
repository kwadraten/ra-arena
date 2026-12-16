"""Local interventions on an authorized map copy. Never a stock benchmark.

From sparring/rust/ares, run python -B research/verification/league.py using
--fixture field-ifv --side 0 --enemy-side 6 --entry direct --mode yr:battle
--opponent native-brutal --frames 1200 --record-economy --seed 42.
Repeat with --ablate field-repair. Verify both directories with check_field.py.

For a pursuit pair, substitute --fixture kite-ifv-shock or --fixture kite-ifv,
--frames 640 and --ablate kiting on the control. Use check_kite.py and retain
cases where the IFV trades fewer hits for health or loses contact altogether.
Each --out must be a fresh directory below ../../../runs.
"""

KITES = {"kite-ifv": ("MTNK", 5), "kite-ifv-shock": ("SHK", 4)}
FIELDS = ("field-ifv", *KITES)
OILS = {(74, 85), (86, 73), (68, 55), (56, 67)}


def prepare_field(data, m, fixture, replace_section):
    """Construct a test from the locally supplied PCOFDUNE after digest removal."""
    waypoints = m.get("Waypoints", {})
    if (fixture not in FIELDS or waypoints.get("0") != "81056"
            or waypoints.get("1") != "54082" or m.get("Infantry") or m.get("Units")):
        raise ValueError("unexpected field repair layout")
    if fixture in KITES:
        # Put the mobile pursuer beyond the IFV relative to its own home.
        # A controller recalling the unit still has to pass near the IFV.
        enemy, gap = KITES[fixture]
        x, y = 84, 66
        if any(m.get(code) for code in (enemy, "FV")):
            raise ValueError("unexpected mobility override")
        units = {0: f"<human player>,FV,256,{x},{y},0,Guard,None,0,-1,0,-1,1,1"}
        if enemy == "SHK":
            data = replace_section(data, "Infantry", {
                0: f"Computer,{enemy},256,{x},{y+gap},0,Hunt,0,None,0,-1,0,1,1"
            })
        else:
            units[1] = f"Computer,{enemy},256,{x},{y+gap},128,Hunt,None,0,-1,0,-1,1,1"
        return replace_section(data, "Units", units)
    # A defender already holding the oil has no neutral oil capture job
    # competing for its only engineer. Switch ownership by a retail trigger.
    # A pre-placed human building would be discarded in skirmish.
    sections = {k: dict(m.get(k, {})) for k in ("Structures", "Triggers", "Events", "Actions", "Tags")}
    seen = set()
    for key, row in sections["Structures"].items():
        parts = row.split(",")
        if len(parts) < 7 or parts[1] != "CAOILD":
            continue
        cell = int(parts[3]), int(parts[4])
        if (parts[0] != "Neutral" or parts[6] != "None"
                or cell not in OILS or cell in seen):
            raise ValueError("ambiguous, previously claimed or tagged oil")
        seen.add(cell)
        trigger, tag = (f"F1BB00{len(seen)}{n}" for n in (1, 2))
        for name, identifier, value in [
            ("Triggers", trigger, f"Neutral,<none>,Field{len(seen)},0,1,1,1,0"),
            ("Events", trigger, "1,13,0,0"),
            ("Actions", trigger, "1,14,0,4475,0,0,0,0,A"),
            ("Tags", tag, f"0,Field{len(seen)},{trigger}"),
        ]:
            if any(identifier.casefold() == s.casefold() for s in sections[name]):
                raise ValueError("occupied field trigger ID")
            sections[name][identifier] = value
        parts[6] = tag
        sections["Structures"][key] = ",".join(parts)
    if seen != OILS:
        raise ValueError("missing intervention oil")
    for name, rows in sections.items():
        data = replace_section(data, name, rows)
    data = replace_section(data, "Infantry", {
        0: "<human player>,ENGINEER,256,60,82,0,Guard,0,None,0,-1,0,1,1"
    })
    return replace_section(data, "Units", {
        0: "<human player>,FV,256,61,82,0,Guard,None,0,-1,0,-1,1,1",
        1: "<human player>,MTNK,100,62,82,0,Guard,None,0,-1,0,-1,1,1",
    })
