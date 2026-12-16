"""Matched, authored interventions on a local copy of PCOFDUNE.

From sparring/rust/ares: python -B research/verification/league.py
--map PCOFDUNE.MAP --fixture breach-three --side 0 --enemy-side 6
--entry direct --opponent script --mode yr:battle --seed 42 --frames 960
--record-economy --no-shroud --out ../../../runs/<new-directory>
Repeat with --ablate breach for the control. Use check_breach.py afterwards.
"""

BREACHES = {
    "breach-one": (1, False, False),
    "breach-three": (3, False, False),
    "breach-six": (6, False, False),
    "breach-reserve": (3, True, False),
    "breach-engineer": (3, False, True),
    "breach-both": (3, True, True),
}
# Identical initial damage across treatments. The factory is exposed,
# the yard expensive, the barracks easier to remove.
SITES = (("NAWEAP", 38, 70, 100), ("NAHAND", 35, 75, 130), ("NACNST", 38, 80, 256))
GROUP = ((41, 76), (40, 75), (40, 77), (42, 75), (42, 77), (41, 74))
DEFENSE = ("GAPILL", 37, 75)


def prepare_breach(data, m, fixture, replace_section):
    layout = m.get("Waypoints", {})
    if (fixture not in BREACHES or layout.get("0") != "81056" or layout.get("1") != "54082"
            or "24" in layout or m.get("Units") or m.get("Infantry")
            or any(m.get(k) for k in ("MTNK", "GAPILL", "SENGINEER", *(s[0] for s in SITES)))):
        raise ValueError("unexpected breach layout")
    count, reserve, engineer = BREACHES[fixture]
    sections = {k: dict(m.get(k, {}))
                for k in ("Structures", "Triggers", "Events", "Actions", "Tags", "Waypoints")}

    def trigger(i, seconds=0, action="14,0,4476,0,0,0,0,A", owner="Neutral"):
        event, tag = f"F1CC00{i}1", f"F1CC00{i}2"
        for section, identifier, value in [
            ("Triggers", event, f"{owner},<none>,Breach{i},0,1,1,1,0"),
            ("Events", event, f"1,13,0,{seconds}"),
            ("Actions", event, f"1,{action}"),
            ("Tags", tag, f"0,Breach{i},{event}"),
        ]:
            if any(identifier.casefold() == s.casefold() for s in sections[section]):
                raise ValueError("occupied breach trigger ID")
            sections[section][identifier] = value
        return tag

    buildings = sections["Structures"]
    start = max(map(int, buildings), default=0)
    for i, (code, x, y, health) in enumerate(SITES, 1):
        buildings[str(start+i)] = (
            f"Neutral,{code},{health},{x},{y},0,{trigger(i)},0,0,1,0,0,None,None,None,0,0")
    if reserve:
        # CreateBuilding uses the trigger's incoming house and waypoint Y.
        # This models placement latency, not a paid defense queue.
        code, x, y = DEFENSE
        sections["Waypoints"]["24"] = str(y * 1000 + x)
        trigger(4, 4, f"125,10,{code},0,0,0,0,Y", "Arabs")
    if engineer:
        sections["Infantry"] = {
            0: f"Neutral,SENGINEER,256,40,69,0,Guard,0,{trigger(5)},0,-1,0,1,1"
        }
    sections["Units"] = {
        i: f"<human player>,MTNK,256,{x},{y},0,Guard,None,0,-1,0,-1,1,1"
        for i, (x, y) in enumerate(GROUP[:count])
    }
    for name, rows in sections.items():
        data = replace_section(data, name, rows)
    return data
