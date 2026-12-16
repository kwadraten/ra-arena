"""Mirrored pressure on both yards on PCOFDUNE. Keep stock repair and prices.

Use league.py --fixture trade-race --side 0 --enemy-side 6 --opponent script
--credits 1000 --frames 1536 --mode yr:battle --record-economy --no-shroud.
Repeat with --ablate base-trade or --no-short-game in a new output directory.
"""
# Attacking MTNK, incoming HTNK, additional base or defensive force.
TRADES = {"trade-race": (6, 1, None), "trade-close": (4, 3, None),
          "trade-late": (2, 5, None), "trade-reserve": (5, 2, "reserve"),
          "trade-other": (6, 1, "other"), "trade-counter": (3, 4, "counter"),
          "trade-home": (2, 4, "home"), "trade-yard": (5, 1, "depot")}


def prepare_trade(data, m, fixture, replace_section):
    layout = m.get("Waypoints", {})
    if (fixture not in TRADES or layout.get("0") != "81056" or layout.get("1") != "54082"
            or any(m.get(k) for k in ("Infantry", "Units", "MTNK", "HTNK", "GACNST", "NACNST",
                                      "NAWEAP", "NADEPT", "105mm", "120mm", "AP"))):
        raise ValueError("unexpected trade map or rules")
    n, k, extra = TRADES[fixture]
    parts = {key: dict(m.get(key, {})) for key in
             ("Structures", "Units", "Triggers", "Tags", "Events", "Actions")}
    troops = [(0, "MTNK", x, y) for x, y in
              [(78, 54), (78, 55), (78, 53), (79, 56), (79, 52), (80, 57)][:n]]
    troops += [(1, "HTNK", x, y) for x, y in
               [(60, 81), (60, 82), (60, 80), (59, 83), (59, 79)][:k]]
    sites = []
    if extra == "reserve":
        sites.append((0, "GAPOWR", 35, 75))
    elif extra == "other":
        sites.append((1, "NAPOWR", 70, 56))
        troops.append((0, "FV", 71, 59))
    elif extra == "home":
        troops.extend((0, "MTNK", 54, y) for y in (78, 79, 80, 81))
    elif extra == "counter":
        troops.extend((1, "HTNK", 81, y) for y in (50, 51, 59))
    elif extra == "depot":
        sites.extend([(1, "NADEPT", 84, 59), (1, "NAWEAP", 76, 59)])
    start = max(map(int, parts["Structures"]), default=0)
    for i, (seat, name, x, y) in enumerate(troops + sites, 1):
        event, tag = (f"F1B8{i:02X}{j:02X}" for j in (1, 2))
        for section, key, value in [
            ("Triggers", event, f"Neutral,<none>,Trade{i},0,1,1,1,0"),
            ("Events", event, "1,13,0,0"),
            ("Actions", event, f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags", tag, f"0,Trade{i},{event}"),
        ]:
            if any(k.casefold() == key.casefold() for k in parts[section]):
                raise ValueError("occupied trade trigger")
            parts[section][key] = value
        if i <= len(troops):
            parts["Units"][str(i-1)] = (
                f"Neutral,{name},256,{x},{y},{64+128*seat},Sleep,{tag},0,-1,0,-1,1,1")
        else:
            parts["Structures"][str(start+i)] = (
                f"Neutral,{name},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0")
    for name, contents in parts.items():
        data = replace_section(data, name, contents)
    return data
