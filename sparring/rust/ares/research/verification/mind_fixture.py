"""Reproducible ownership-transfer scenarios for Ares, with stock controller rules.

From the Ares workspace use verification/league.py --fixture mind-screen
--side 9 --enemy-side 6 --opponent script --no-shroud --frames 960
--credits 1000 --entry direct --mode yr:battle --record-economy --out NEW.
Compare --ablate mind in a separate directory using the same binary.
"""
MIND_CASES = {
    "mind-screen": ("YURI", [("HTNK", 38, 76)], True),
    "mind-bare": ("YURI", [("HTNK", 38, 76)], False),
    "mind-rear": ("YURI", [("HTNK", 34, 76)], True),
    "mind-agent": ("PTROOP", [("HTNK", 38, 76)], False),
    "mind-immune": ("YURI", [("HARV", 38, 76), ("DRON", 39, 77)], False),
    "mind-overload": ("MIND", [("HTNK", 39, y) for y in (76, 74, 78, 75, 77)], True),
    "mind-single": ("MIND", [("HTNK", 39, 76)], False),
    "mind-yard": ("YURIPR", [("NACNST", 38, 75)], False),
    "mind-tower": ("YAPSYT", [("HTNK", 39, 76)], False),
}


def prepare_mind(data, m, fixture, replace_section):
    layout = m.get("Waypoints", {})
    if (fixture not in MIND_CASES or layout.get("0") != "81056" or layout.get("1") != "54082"
            or any(m.get(k) for k in ("Infantry", "Units", "YURI", "YURIPR", "MIND", "HTNK",
                                      "PTROOP", "HARV", "DRON", "YAPSYT", "NACNST", "MTNK"))):
        raise ValueError("unexpected mind site or rule override")
    code, targets, screen = MIND_CASES[fixture]
    parts = {k: dict(m.get(k, {})) for k in
             ("Structures", "Triggers", "Events", "Actions", "Tags", "Units", "Infantry")}
    friends = [(code, 44, 76)]
    if screen:
        friends.extend([("MTNK", 42, 78), ("MTNK", 42, 74)])
    if code == "YAPSYT":
        friends.append(("GAPOWR", 49, 78))
    for i, (name, x, y) in enumerate(friends+targets, 1):
        seat = int(i > len(friends))
        event, tag = (f"F1A9{i:02X}{j:02X}" for j in (1, 2))
        for section, key, value in [
            ("Triggers", event, f"Neutral,<none>,MindTest{i},0,1,1,1,0"),
            ("Events", event, "1,13,0,0"),
            ("Actions", event, f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags", tag, f"0,MindTest{i},{event}"),
        ]:
            if any(k.casefold() == key.casefold() for k in parts[section]):
                raise ValueError("occupied mind trigger")
            parts[section][key] = value
        if name in ("YURI", "YURIPR", "PTROOP"):
            table = parts["Infantry"]
            table[str(len(table))] = f"Neutral,{name},256,{x},{y},0,Sleep,0,{tag},0,-1,0,1,1"
        elif name in ("YAPSYT", "GAPOWR", "NACNST"):
            table = parts["Structures"]
            key = str(max(map(int, table), default=0)+1)
            table[key] = f"Neutral,{name},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
        else:
            table = parts["Units"]
            table[str(len(table))] = f"Neutral,{name},256,{x},{y},0,Sleep,{tag},0,-1,0,-1,1,1"
    for name, contents in parts.items():
        data = replace_section(data, name, contents)
    return data
