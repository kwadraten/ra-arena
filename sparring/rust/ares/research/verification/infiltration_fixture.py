"""Authored infiltration intervention. No rules, damage or stealth bonuses.

For league.py --fixture spy-cash --record-economy --side 0 --enemy-side 0
--mode yr:battle --opponent native-brutal --seed 42 --frames 480.
Use stock PCOFDUNE, the normal seat order, no starting force or crates.
Verify the short-range setup and results with check_infiltration.py.
"""
INFILTRATION = {"spy-cash": "GAREFN", "spy-tech": "GATECH", "spy-power": "GAPOWR",
                "spy-dog": "GAREFN", "spy-solo": "GAREFN"}
AT = (62, 81)


def prepare_infiltration(data, m, fixture, replace_section):
    wp = m.get("Waypoints", {})
    if (fixture not in INFILTRATION or wp.get("0") != "81056" or
            wp.get("1") != "54082" or m.get("Units") or m.get("Infantry") or
            any(m.get(k) for k in ("SPY", "E1", "E2", "DOG", INFILTRATION[fixture]))):
        raise ValueError("unexpected infiltration layout or rules override")
    structures = dict(m.get("Structures", {}))
    if not structures or any(not k.isdigit() for k in structures):
        raise ValueError("missing or ambiguous structures")
    for row in structures.values():
        parts = row.split(",")
        if len(parts) < 7 or 58 <= int(parts[3]) <= 66 and 78 <= int(parts[4]) <= 85:
            raise ValueError("intervention area occupied or malformed")
    # The original multiplayer loader can discard an explicitly human-owned
    # building. Use a tagged neutral building transferred to seat two.
    structures[str(max(map(int, structures)) + 1)] = (
        f"Neutral,{INFILTRATION[fixture]},256,{AT[0]},{AT[1]},0,F1CC0002,0,0,1,0,0,None,None,None,0,0")
    data = replace_section(data, "Structures", structures)
    for name, key, value in [
        ("Triggers", "F1CC0001", "Neutral,<none>,TestSpy,0,1,1,1,0"),
        ("Events", "F1CC0001", "1,13,0,0"),
        ("Actions", "F1CC0001", "1,14,0,4476,0,0,0,0,A"),
        ("Tags", "F1CC0002", "0,TestSpy,F1CC0001"),
    ]:
        old = m.get(name, {})
        if any(k.casefold() == key.casefold() for k in old):
            raise ValueError("infiltration trigger collision")
        data = replace_section(data, name, {**old, key: value})
    # Stock SPY has PermaDisguise. No player identity or enemy mask is forged.
    people = [("<human player>", "SPY", 60, 82), ("Computer", "E2", 65, 82)]
    if fixture != "spy-solo":
        people.extend([("<human player>", "E1", 60, 81), ("<human player>", "E1", 60, 83)])
    if fixture == "spy-dog":
        people.append(("Computer", "DOG", 65, 80))
    return replace_section(data, "Infantry", {
        i: f"{owner},{code},256,{x},{y},0,Guard,0,None,0,-1,0,1,1"
        for i, (owner, code, x, y) in enumerate(people)})
