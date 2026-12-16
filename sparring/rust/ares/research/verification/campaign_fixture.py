"""PCOFDUNE campaign interventions. See CAMPAIGN.md for paired runs.

The original mines, terrain, starts, player MCVs and rules remain in place.
Scripted transfers set the starting forces and two explicitly timed waves.
"""
CAMPAIGNS = ("campaign-spare", "campaign-spare-guard", "campaign-split",
             "campaign-shield", "campaign-poor", "campaign-escape", "campaign-escape-long",
             "campaign-perimeter", "campaign-perimeter-guard",
             "campaign-visible", "campaign-relief", "campaign-rejoin",
             "campaign-relief-heavy", "campaign-rejoin-heavy",
             "campaign-pressure", "campaign-pressure-guard", "campaign-column")


def delay(fixture, unit):
    """Map event argument for a neutral unit's later transfer, zero at start."""
    owner, code, _, y = unit
    if (fixture.startswith(("campaign-relief", "campaign-rejoin"))
            and owner and code == "HTNK" and y in (71, 72)):
        return 8
    if fixture.startswith("campaign-rejoin") and not owner and code == "MTNK" and 84 <= y <= 86:
        return 40
    return 0


def deployment(fixture):
    if fixture not in CAMPAIGNS:
        raise ValueError("unknown campaign intervention")
    if fixture.startswith("campaign-escape"):
        from rotation_fixture import SCREENS

        # Preserve the relative guard line while moving the prism into
        # single-volley range. Start all troops at full strength.
        troops = [(seat, name, x, y) for seat, team in enumerate(SCREENS["rotation-line"])
                  for name, x, y, _ in team if name != "SREF"]
        troops.append((1, "SREF", 37, 78))
        if fixture.endswith("-long"):
            # Transpose this entire force on another open land plateau.
            # A sentry sits along the direct diagonal home.
            return ([(seat, name, y-1, x+1) for seat, name, x, y in troops],
                    [(1, "GAWEAP", 79, 35), (1, "NALASR", 67, 52)])
        return troops, [(1, "GAWEAP", 34, 78)]
    if fixture.startswith(("campaign-visible", "campaign-relief", "campaign-rejoin")):
        troops = [(0, "MTNK", x, y) for x in range(45, 48) for y in (76, 77)]
        troops += [(1, "HTNK", 78, y) for y in range(51, 57)]
        troops += [(1, "HTNK", x, 71) for x in range(37, 41)]
        if fixture == "campaign-relief-heavy":
            troops += [(1, "HTNK", x, 72) for x in range(37, 41)]
        if fixture.startswith("campaign-rejoin"):
            rows = (84, 85, 86) if fixture.endswith("-heavy") else (85,)
            troops += [(0, "MTNK", x, y) for x in range(50, 57) for y in rows]
        return troops, [(1, "NAREFN", 35, 74), (1, "NAWEAP", 76, 59),
                        (1, "NAPOWR", 78, 48)]
    if fixture == "campaign-column":
        # No economic outpost. A mixed convoy needs to reach the defended
        # base together; each speed class alone is a poor assault.
        troops = [(0, "MTNK" if x <= 50 else "APOC", x, y)
                  for x in range(48, 53) for y in (81, 82)]
        sites = [(1, "NAWEAP", 76, 59), (1, "NAPOWR", 78, 48)]
        sites += [(1, "NALASR", x, y) for x in (76, 78, 80) for y in (51, 53, 56)]
        return troops, sites
    if fixture.startswith("campaign-pressure"):
        # The exposed refinery is within 26 cells of the capital. Exercise
        # a limited objective, not the existing distant-outpost expedition.
        troops = [(0, "MTNK", x, y) for x in range(48, 54) for y in (81, 82)]
        troops += [(1, "HTNK", 85, y) for y in range(50, 56)]
        if fixture.endswith("-guard"):
            troops += [(1, "HTNK", 57, y) for y in range(64, 70)]
        sites = [(1, "NAREFN", 59, 64), (1, "NAWEAP", 76, 59), (1, "NAPOWR", 78, 48)]
        sites += [(1, "NALASR", x, y) for x in (76, 78, 80) for y in (51, 53, 56)]
        return troops, sites
    if fixture.startswith("campaign-perimeter"):
        troops = [(0, "MTNK", x, y) for x in range(45, 48) for y in (76, 77)]
        troops += [(1, "HTNK", 78, y) for y in range(51, 57)]
        if fixture.endswith("-guard"):
            troops += [(1, "HTNK", 34, y) for y in range(74, 79)]
        return troops, [(1, "NAREFN", 35, 74), (1, "NAWEAP", 76, 59),
                        (1, "NAPOWR", 78, 48)]
    if fixture.startswith("campaign-spare"):
        sites = [(0, "GACNST", 47, 78), (0, "GAREFN", 58, 85),
                 (0, "GAPILE", 49, 82), (0, "GAWEAP", 50, 86),
                 (0, "GAAIRC", 46, 82), (0, "GAPOWR", 54, 76),
                 (0, "GAPOWR", 57, 76), (0, "GAPOWR", 50, 79),
                 (1, "NAWEAP", 76, 59), (1, "NAPOWR", 78, 50),
                 (1, "NAREFN", 85, 56)]
        troops = [(0, "CMIN", i, 85) for i in (62, 63, 64)]
        troops += [(0, "MTNK", i, 75) for i in range(46, 51)]
        troops += [(1, "HTNK", 78, i) for i in range(53, 56)]
        if fixture.endswith("-guard"):
            troops.append((1, "HTNK", 36, 73))
        return troops, sites
    # Same vanguard in all three tests. Vary rear reinforcements and enemy
    # strength without also changing the routes, mines or defensive buildings.
    back = 0 if fixture == "campaign-poor" else 7
    guards = 5 if fixture == "campaign-shield" else 2
    troops = [(0, "MTNK", 67, i) for i in (58, 59, 60)]
    troops += [(0, "MTNK", 50+i, 85) for i in range(back)]
    troops += [(1, "HTNK", 78, 51+i) for i in range(guards)]
    return troops, [(1, "NAWEAP", 76, 59), (1, "NAPOWR", 78, 48)]


def prepare_campaign(data, m, fixture, replace_section):
    groups, sites = deployment(fixture)
    delays = {unit: delay(fixture, unit) for unit in groups if delay(fixture, unit)}
    return prepare_deployment(data, m, groups, sites, replace_section, delays=delays)


def prepare_deployment(data, m, troops, sites, replace_section, *, delays=None):
    layout = m.get("Waypoints", {})
    if (layout.get("0") != "81056" or layout.get("1") != "54082"
            or m.get("Infantry") or m.get("Units")
            or any(m.get(name) for _, name, *_ in troops + sites)):
        raise ValueError("unexpected campaign layout or rule overrides")
    parts = {k: dict(m.get(k, {})) for k in
             ("Structures", "Units", "Triggers", "Tags", "Events", "Actions")}
    start = max(map(int, parts["Structures"]), default=0)
    for i, (seat, name, x, y, *condition) in enumerate(troops + sites, 1):
        if condition and (len(condition) != 1 or not 1 <= condition[0] <= 256):
            raise ValueError("invalid initial health")
        hp = condition[0] if condition else 256
        onset = (delays or {}).get((seat, name, x, y), 0)
        event, tag = (f"F1C8{i:02X}{j:02X}" for j in (1, 2))
        for section, key, value in [
            ("Triggers", event, f"Neutral,<none>,Campaign{i},0,1,1,1,0"),
            ("Events", event, f"1,13,0,{onset}"),
            ("Actions", event, f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags", tag, f"0,Campaign{i},{event}"),
        ]:
            if any(k.casefold() == key.casefold() for k in parts[section]):
                raise ValueError("occupied campaign trigger")
            parts[section][key] = value
        if name in ("GGI", "E1", "SPY", "ADOG", "DOG", "E2"):
            foot = parts.setdefault("Infantry", {})
            foot[str(len(foot))] = f"Neutral,{name},{hp},{x},{y},0,Sleep,0,{tag},0,-1,0,1,1"
        elif i <= len(troops):
            parts["Units"][str(len(parts["Units"]))] = (
                f"Neutral,{name},{hp},{x},{y},{64+128*seat},Sleep,{tag},0,-1,0,-1,1,1")
        else:
            parts["Structures"][str(start+i)] = (
                f"Neutral,{name},{hp},{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0")
    for name, contents in parts.items():
        data = replace_section(data, name, contents)
    return data
