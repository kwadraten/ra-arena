"""Timed target ownership transfer. Keep map rules and damage unmodified.

From sparring/rust/ares:
python -B research/verification/league.py --fixture volley-twenty --side 0
--enemy-side 6 --entry direct --opponent script --mode yr:battle --seed 42
--frames 640 --record-economy --no-shroud --out ../../../runs/<fresh>
For the control use --ablate volley and a separate output directory.
"""

VOLLEYS = {"volley-ten": 10, "volley-twenty": 20, "volley-thirty": 30, "volley-close":30}
GROUP = tuple((x, y) for x in (43,44,45) for y in range(73,83))
# A contiguous row of different foundations and armor types. Keep an
# open lane between the structures and the front rank of moving units.
SITES = (("NAPOWR",36,73,29), ("NAHAND",37,75,52),
         ("NAWEAP",34,77,22), ("NACNST",36,80,31))
# Health values here are map fractions out of 256, not public HP percentages.
TANKS = tuple(("HTNK",40,y,h) for y,h in
              ((73,32),(75,68),(76,108),(78,180),(80,256),(82,96)))


def positions(fixture):
    offset = 2 if fixture == "volley-close" else 0
    return [(x-offset,y) for x,y in GROUP[:VOLLEYS[fixture]]]


def prepare_volley(data, m, fixture, replace_section):
    layout = m.get("Waypoints",{})
    if (fixture not in VOLLEYS or layout.get("0")!="81056" or layout.get("1")!="54082"
            or m.get("Units") or m.get("Infantry")
            or any(m.get(k) for k in ("MTNK","HTNK","105mm","120mm","AP",*(r[0] for r in SITES)))):
        raise ValueError("unexpected volley layout or rule override")
    parts = {k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags")}
    buildings = parts["Structures"]
    start = max(map(int,buildings),default=0)
    units = {i:f"<human player>,MTNK,256,{x},{y},64,Guard,None,0,-1,0,-1,1,1"
             for i,(x,y) in enumerate(positions(fixture))}
    for i,(code,x,y,hp) in enumerate((*SITES,*TANKS),1):
        event,tag=(f"F1DE{i:02X}{n:02X}" for n in (1,2))
        for section,key,value in [
            ("Triggers",event,f"Neutral,<none>,Volley{i},0,1,1,1,0"),
            ("Events",event,"1,13,0,0"),
            ("Actions",event,"1,14,0,4476,0,0,0,0,A"),
            ("Tags",tag,f"0,Volley{i},{event}"),
        ]:
            if any(key.casefold()==s.casefold() for s in parts[section]):
                raise ValueError("occupied volley trigger")
            parts[section][key]=value
        if code=="HTNK":
            units[len(units)] = f"Neutral,{code},{hp},{x},{y},192,Guard,{tag},0,-1,0,-1,1,1"
        else:
            buildings[str(start+i)] = f"Neutral,{code},{hp},{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
    parts["Units"]=units
    for name,contents in parts.items():
        data=replace_section(data,name,contents)
    return data
