"""Local PCOFDUNE defense targeting stimuli. See check_tower.py.

Only tower-open changes a unit rule (no permanent disguise). Never feed a
scenario description or positions into bot orders. The detector sees only the
seat's current contacts, offered actions and repeated public observations.
"""
TOWERS = {
    "tower-engineer": "ENGINEER", "tower-relief": "ENGINEER", "tower-mirage": "MGTK", "tower-drone": "DRON",
    "tower-prism": "SREF", "tower-spy": "SPY", "tower-open": "SPY",
    "tower-alone": None, "tower-alone-dark": None, "tower-dark": "ENGINEER",
    "tower-dog": "SPY", "tower-dog-alone": None, "tower-sensor": "SPY", "tower-both": "SPY",
}
TOWER = (62, 81)
HEAVY = "HTNK"


def prepare_tower(data, m, fixture, replace_section):
    wp = m.get("Waypoints", {})
    if (fixture not in TOWERS or wp.get("0") != "81056" or wp.get("1") != "54082"
            or any(m.get(k) for k in ("Units", "Infantry", "Aircraft", "ATESLA", "PrismShot",
                                      "GAPOWR", HEAVY, "ENGINEER", "MGTK", "DRON", "SREF", "SPY",
                                      "ADOG", "NAPSIS"))):
        raise ValueError("unexpected tower fixture layout or rules")
    parts = {name: dict(m.get(name, {})) for name in
             ("Structures", "Triggers", "Events", "Actions", "Tags")}
    buildings = parts["Structures"]
    if not buildings or any(not k.isdigit() for k in buildings):
        raise ValueError("ambiguous initial structures")
    for row in buildings.values():
        f = row.split(",")
        if len(f) < 7 or 58 <= int(f[3]) <= 68 and 79 <= int(f[4]) <= 85:
            raise ValueError("occupied tower area")
    sites = [("GAPOWR", 59, 83), ("ATESLA", *TOWER)]
    if fixture in ("tower-sensor", "tower-both"):
        # Never treat personal DetectDisguise as shared vision. A stock
        # NAPSIS in a separate treatment tests the house-level alternative.
        sites.append(("NAPSIS", 63, 83))
    for i, (code, x, y) in enumerate(sites):
        if fixture in ("tower-dark", "tower-alone-dark") and code == "GAPOWR":
            continue
        tag, event = f"F1AD00{i}2", f"F1AD00{i}1"
        buildings[str(max(map(int, buildings)) + 1)] = (
            f"Neutral,{code},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0")
        for section, key, value in [
            ("Triggers", event, f"Neutral,<none>,Tower{i},0,1,1,1,0"),
            ("Events", event, "1,13,0,0"),
            ("Actions", event, "1,14,0,4475,0,0,0,0,A"),
            ("Tags", tag, f"0,Tower{i},{event}"),
        ]:
            if key.casefold() in {k.casefold() for k in parts[section]}:
                raise ValueError("occupied tower trigger")
            parts[section][key] = value
    parts["Units"] = {0: f"Computer,{HEAVY},256,65,81,0,Guard,None,0,-1,0,-1,1,1"}
    specialist = TOWERS[fixture]
    if fixture == "tower-relief":
        # Spawn a second threat on a timer. Request Sleep for the decoy.
        # The native AI may reassign it. Verify both were offered on arrival.
        parts["Units"][0] = parts["Units"][0].replace(",Guard,", ",Sleep,")
        if any(i in wp for i in ("23", "24")):
            raise ValueError("tower waypoints occupied")
        parts["Waypoints"] = dict(wp, **{"23": "81062", "24": "79068"})
        team, script, force = "F1AD0100", "F1AD0200", "F1AD0300"
        if {team, script, force} & {k.upper() for k in m}:
            raise ValueError("tower team identifiers occupied")
        for section, key, value in [
            ("TeamTypes", "901", team), ("ScriptTypes", "901", script), ("TaskForces", "901", force),
            ("Triggers", "F1AD0400", "Neutral,<none>,Arrival,0,1,1,1,0"),
            ("Events", "F1AD0400", "1,13,0,10"),
            ("Actions", "F1AD0400", f"1,80,1,{team},0,0,0,0,Y"),
            ("Tags", "F1AD0401", "0,Arrival,F1AD0400"),
        ]:
            target = parts.setdefault(section, dict(m.get(section, {})))
            if key.casefold() in {k.casefold() for k in target}:
                raise ValueError("tower relief section occupied")
            target[key] = value
        parts[team] = dict(Name="Relief", House="<Player @ B>", Script=script, TaskForce=force,
                           Max=1, Group=-1, Recruiter="yes", LooseRecruit="yes", Prebuild="no",
                           Priority=50, Full="no", Suicide="yes", VeteranLevel=1, Waypoint="Y")
        parts[script] = {"Name": "Approach", 0: "3,23"}
        parts[force] = {"Name": "Relief", "Group": -1, 0: "1,ENGINEER"}
    elif specialist in ("SPY", "ENGINEER"):
        parts["Infantry"] = {0: f"Computer,{specialist},256,66,79,0,Guard,0,None,0,-1,0,1,1"}
    elif specialist:
        parts["Units"][1] = f"Computer,{specialist},256,66,79,0,Guard,None,0,-1,0,-1,1,1"
    if fixture == "tower-open":
        parts["SPY"] = {"PermaDisguise": "no"}
    if fixture in ("tower-dog", "tower-dog-alone", "tower-both"):
        people = parts.setdefault("Infantry", {})
        people[len(people)] = "<human player>,ADOG,256,64,79,0,Guard,0,None,0,-1,0,1,1"
    for key, section in parts.items():
        data = replace_section(data, key, section)
    return data
