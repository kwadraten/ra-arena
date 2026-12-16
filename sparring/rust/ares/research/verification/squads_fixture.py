"""Two separate districts and timed raid interventions on PCOFDUNE.

From sparring/rust/ares run python -B research/verification/league.py
--fixture squads-west --side 0 --enemy-side 6 --entry direct --opponent script
--mode yr:battle --seed 42 --frames 1536 --record-economy --no-shroud
--out ../../../runs/<fresh>. Repeat with --ablate squads.
No economic, action, weapon or unit-stat overrides. The two seats receive
their initial districts, garrisons and raids through separate transfer tags.
"""

# (west attackers, east attackers, second wave delay in seconds)
SQUADS = {"squads-west": (5,0,0), "squads-east": (0,5,0),
          "squads-both": (5,5,0), "squads-relief": (2,3,32)}
DISTRICTS = (
    (("GAREFN",38,76), ("GAPOWR",38,80), ("GAPILE",43,79)),
    (("GAREFN",70,81), ("GAPOWR",70,78), ("GAPILE",73,79)),
)
GUARDS = (
    (("MTNK",43,75),("MTNK",43,76),("MTNK",43,77),("MTNK",43,78),
     ("FV",44,76),("SREF",46,77),("E1",44,77),("GGI",44,78)),
    (("MTNK",68,80),("MTNK",68,81),("MTNK",68,82),("MTNK",68,83),
     ("FV",67,81),("SREF",65,82),("E1",67,82),("GGI",67,83)),
)
ATTACKERS = (tuple((35,y) for y in range(75,80)),tuple((76,y) for y in range(79,84)))
TRANSFER = 12


def waves(fixture):
    west,east,offset=SQUADS[fixture]
    return [(i,(TRANSFER+i*offset)*15,ATTACKERS[i][:n])
            for i,n in enumerate((west,east)) if n]


def prepare_squads(data,m,fixture,replace_section):
    layout=m.get("Waypoints",{})
    restricted={code for groups in (DISTRICTS,GUARDS) for group in groups for code,_,_ in group}
    if (fixture not in SQUADS or layout.get("0")!="81056" or layout.get("1")!="54082"
            or m.get("Units") or m.get("Infantry") or any(m.get(k) for k in (*restricted,"HTNK"))):
        raise ValueError("unexpected squads layout or overrides")
    parts={k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags","Units","Infantry")}
    serial=0

    def transfer(seat,seconds):
        nonlocal serial
        serial+=1
        event,tag=(f"F1DF{serial:02X}{n:02X}" for n in (1,2))
        for key,identifier,value in [
            ("Triggers",event,f"Neutral,<none>,Squad{serial},0,1,1,1,0"),
            ("Events",event,f"1,13,0,{seconds}"),
            ("Actions",event,f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags",tag,f"0,Squad{serial},{event}"),
        ]:
            if any(identifier.casefold()==k.casefold() for k in parts[key]):
                raise ValueError("occupied squads trigger")
            parts[key][identifier]=value
        return tag

    buildings=parts["Structures"]
    start=max(map(int,buildings),default=0)
    for group in DISTRICTS:
        for code,x,y in group:
            start+=1
            buildings[str(start)]=f"Neutral,{code},256,{x},{y},0,{transfer(0,0)},0,0,1,0,0,None,None,None,0,0"
    units,people=parts["Units"],parts["Infantry"]
    for group in GUARDS:
        for code,x,y in group:
            tag=transfer(0,4)
            if code in ("E1","GGI"):
                people[len(people)]=f"Neutral,{code},256,{x},{y},0,Sleep,0,{tag},0,-1,0,1,1"
            else:
                units[len(units)]=f"Neutral,{code},256,{x},{y},0,Sleep,{tag},0,-1,0,-1,1,1"
    for side,frames,positions in waves(fixture):
        for x,y in positions:
            units[len(units)]=f"Neutral,HTNK,256,{x},{y},{64+128*side},Sleep,{transfer(1,frames//15)},0,-1,0,-1,1,1"
    for key,content in parts.items():
        data=replace_section(data,key,content)
    return data
