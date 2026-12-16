"""Explicit native team interventions for a local copy of PCOFDUNE.

Use normal seat Iraq (6) vs native Americans (0), no starting force,
--mode yr:battle --no-shroud --record-economy --frames 1280 --seed 42.
Walk-in scenarios need at least 2400 frames to cover native regroup and
approach. The named -open controls disable PermaDisguise only. -bare and
rear-unguarded suppress only initial dogs and allow all later production.
rear-flight, -third and -static give 2 FLAKT, a third FLAKT or a sentry gun.
Map-created roles are stimuli, never treated as observed successes.
See check_rear.py for paired and offline replay checks.
"""
REAR_FIXTURES = ("rear-spy", "rear-barracks", "rear-flight", "rear-sensor",
                 "rear-empty", "rear-unguarded", "rear-open", "rear-power", "rear-power-bare",
                 "rear-walk", "rear-walk-open", "rear-walk-tech", "rear-walk-power",
                 "rear-walk-power-bare", "rear-flight-third", "rear-flight-static")
POST = (62, 81)


def prepare_rear(data, m, fixture, replace_section):
    wp = dict(m.get("Waypoints", {}))
    forbidden = ("Infantry", "Units", "Aircraft", "SPY", "DOG", "SHAD", "TANY", "NAHAND",
                 "NAWEAP", "FLAKT", "NAPSIS", "NAPOWR", "NANRCT", "NATECH", "NALASR")
    if (fixture not in REAR_FIXTURES or wp.get("0") != "81056" or wp.get("1") != "54082"
            or any(m.get(k) for k in forbidden)):
        raise ValueError("unexpected rear defense layout")
    structures = dict(m.get("Structures", {}))
    if not structures or any(not k.isdigit() for k in structures):
        raise ValueError("missing or ambiguous buildings")
    for row in structures.values():
        parts = row.split(",")
        if len(parts) < 7 or 58 <= int(parts[3]) <= 71 and 79 <= int(parts[4]) <= 84:
            raise ValueError("occupied post")
    if fixture.endswith("-open"):
        data = replace_section(data, "SPY", {"PermaDisguise": "no"})
    post = "NAHAND" if fixture == "rear-barracks" else "NAWEAP"
    if fixture == "rear-walk-tech":
        post = "NATECH"
    if "-power" in fixture:
        post = "NAPOWR"
    structures[str(max(map(int, structures)) + 1)] = (
        f"Neutral,{post},256,{POST[0]},{POST[1]},0,F1EE0002,0,0,1,0,0,None,None,None,0,0")
    additions = []
    support = {"rear-sensor": [("NAPSIS", 59, 85), ("NANRCT", 63, 86)],
               "rear-flight-static": [("NALASR", 66, 81)]}
    if fixture in support:
        # Give the defender stock support buildings. Independent
        # transfer tags avoid duplicating the reinforcement action.
        for n, (code, x, y) in enumerate(support[fixture], 4):
            tag = f"F1EE00{n}0"
            trigger = f"F1EE00{n}1"
            if any(abs(x-int(r.split(",")[3])) <= 3 and abs(y-int(r.split(",")[4])) <= 3
                   for r in structures.values()):
                raise ValueError("support area occupied")
            structures[str(max(map(int, structures)) + 1)] = (
                f"Neutral,{code},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0")
            additions.extend([
                ("Triggers", trigger, f"Neutral,<none>,{code},0,1,1,1,0"),
                ("Events", trigger, "1,13,0,0"),
                ("Actions", trigger, "1,14,0,4475,0,0,0,0,A"),
                ("Tags", tag, f"0,{code},{trigger}")])
    data = replace_section(data, "Structures", structures)
    team, script, force = "F1EE0010", "F1EE0020", "F1EE0030"
    walk = fixture.startswith("rear-walk")
    tanya = fixture.startswith("rear-flight")
    if any(m.get(x) for x in (team, script, force)) or any(x in wp for x in ("24", "25", "23")):
        raise ValueError("occupied team or waypoint")
    wp.update({"24": "80067" if walk else "81071", "25": "81065", "23": "81062"})
    data = replace_section(data, "Waypoints", wp)
    sections = {}
    for key, ident, value in [
        *additions,
        ("Triggers", "F1EE0001", "Neutral,<none>,TestPost,0,1,1,1,0"),
        ("Events", "F1EE0001", "1,13,0,0"),
        ("Actions", "F1EE0001", f"2,14,0,4475,0,0,0,0,A,80,1,{team},0,0,0,0,Y"),
        ("Tags", "F1EE0002", "0,TestPost,F1EE0001"),
        ("TeamTypes", "900", team), ("ScriptTypes", "900", script), ("TaskForces", "900", force)
    ]:
        old = sections.setdefault(key, dict(m.get(key, {})))
        if any(k.casefold() == ident.casefold() for k in old):
            raise ValueError("occupied team reference")
        old[ident] = value
    for k, section in sections.items():
        data = replace_section(data, k, section)
    steps = [(3, 25), (8, 2)] + ([(46, 14), (49, 0)] if tanya else [(15, 23)])
    members = [] if fixture == "rear-empty" else ["TANY" if tanya else "SPY"]
    if walk:
        steps = [(15, 23)]
    else:
        members.append("SHAD")
    data = replace_section(data, force, {"Name": "TestGroup", "Group": -1,
                                        **{i: f"1,{v}" for i, v in enumerate(members)}})
    data = replace_section(data, script, {"Name": "TestRoute",
                                         **{i: f"{op},{arg}" for i, (op, arg) in enumerate(steps)}})
    data = replace_section(data, team, dict(Name="TestRaid", House="<Player @ B>", Script=script,
                                          TaskForce=force, Max=1, Group=-1, Recruiter="yes",
                                          LooseRecruit="yes", Prebuild="no", Priority=50,
                                          Full="no" if walk else "yes", Suicide="yes", VeteranLevel=1, Waypoint="Y"))
    people = []
    if fixture != "rear-unguarded" and not fixture.endswith("-bare"):
        people.append(("<human player>", "DOG", 59, 81))
        if not tanya and fixture != "rear-empty":
            people.append(("<human player>", "DOG", 65, 80))
    if tanya or fixture == "rear-empty":
        people.extend([("<human player>", "FLAKT", 61, 80), ("<human player>", "FLAKT", 61, 82)])
    if fixture == "rear-flight-third":
        people.append(("<human player>", "FLAKT", 61, 81))
    return replace_section(data, "Infantry", {
        i: f"{owner},{code},256,{x},{y},0,Guard,0,None,0,-1,0,1,1"
        for i, (owner, code, x, y) in enumerate(people)})
