"""Authored interventions only. From sparring/rust/ares run

python -B research/verification/league.py --fixture outpost-one --side 6
--enemy-side 0 --entry direct --mode yr:battle --opponent script --seed 42
--frames 2608 --record-economy --shroud --out ../../../runs/<fresh>
Repeat with --ablate outpost for a matched control. Transfer time is an
intervention, not ordinary production or a random box roll. Only the
outpost-unarmed variants also remove the primary and secondary attacks of
the miner, sentry and other Soviet opening units for an isolation check.
"""

OUTPOSTS = {"outpost-tower": ("E1",), "outpost-one": ("E1",), "outpost-three": ("E1", "E1", "E1"),
            "outpost-unarmed": ("E1",), "outpost-unarmed-three": ("E1", "E1", "E1"),
            "outpost-engineer": ("E1", "ENGINEER"), "outpost-immune": ("E1", "GGI")}
CENTER = (39, 74)
POSITIONS = ((36, 72), (37, 72), (36, 73))
SECONDS = 123
DISARM = ("HARV", "NALASR", "E2", "DOG", "SENGINEER", "FLAKT")


def prepare_outpost(data, m, fixture, replace_section):
    layout = m.get("Waypoints", {})
    if (fixture not in OUTPOSTS or layout.get("0") != "81056" or layout.get("1") != "54082"
            or m.get("Units") or m.get("Infantry")
            or any(m.get(code) for code in ("SMCV", "NACNST", "NAREFN", *DISARM, *OUTPOSTS[fixture]))):
        raise ValueError("unexpected outpost layout")
    sections = {k: dict(m.get(k, {})) for k in ("Triggers", "Events", "Actions", "Tags")}
    if fixture.startswith("outpost-unarmed"):
        for code in DISARM:
            sections[code] = {k:"none" for k in ("Primary","ElitePrimary","Secondary","EliteSecondary")}

    def transfer(index, seat):
        event, tag = (f"F1DD00{index}{n}" for n in (1, 2))
        for name, identifier, value in [
            ("Triggers", event, f"Neutral,<none>,Outpost{index},0,1,1,1,0"),
            ("Events", event, f"1,13,0,{88 if fixture == 'outpost-tower' else SECONDS}"),
            ("Actions", event, f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags", tag, f"0,Outpost{index},{event}"),
        ]:
            if any(identifier.casefold() == key.casefold() for key in sections[name]):
                raise ValueError("duplicate outpost trigger")
            sections[name][identifier] = value
        return tag

    x, y = CENTER
    sections["Units"] = {0: f"Neutral,SMCV,256,{x},{y},0,Guard,{transfer(1,0)},0,-1,0,-1,1,1"}
    sections["Infantry"] = {}
    for i, code in enumerate(OUTPOSTS[fixture]):
        x, y = (39, 78) if fixture == "outpost-tower" else POSITIONS[i]
        sections["Infantry"][i] = f"Neutral,{code},256,{x},{y},0,Guard,0,{transfer(i+2,1)},0,-1,0,1,1"
    for key, content in sections.items():
        data = replace_section(data, key, content)
    return data
