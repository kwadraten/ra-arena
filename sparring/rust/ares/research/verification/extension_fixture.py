"""PCOFDUNE forward-building interventions, not stock openings.

Use league.py --fixture extension-link --side 0 --enemy-side 6 --mode yr:battle
--seed 42 --entry direct --opponent script --record-economy --no-shroud
--frames 2880. Repeat with --ablate extension. After each match run
research/rules/check_extension.py on the attacker's 0000/ares.jsonl.
"""

EXTENSIONS={"extension-link":("GAPOWR",46,69),
            "extension-direct":("GAPOWR",51,66),
            "extension-tower":("GAPILL",51,66)}


def prepare_extension(data,m,fixture,replace_section):
    layout=m.get("Waypoints",{})
    base=[("GAREFN",58,85),("GAPILE",49,82),
          ("GAWEAP",50,86),("GAAIRC",46,83)]
    if (fixture not in EXTENSIONS or layout.get("0")!="81056" or layout.get("1")!="54082"
            or m.get("Units") or m.get("Infantry") or any(m.get(k) for k in
                ("GAPILL","CMIN",*(row[0] for row in base)))):
        raise ValueError("unexpected extension layout or existing overrides")
    base.append(EXTENSIONS[fixture])
    if fixture=="extension-tower":
        base.append(("GAPOWR",46,69))
    parts={k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags","Units")}
    # Neutral oil at (56,67) would be captured before the first placement,
    # adding a free alternative provider in the middle of the studied gap.
    for key,row in list(parts["Structures"].items()):
        cols=row.split(",")
        if cols[:2]==["Neutral","CAOILD"] and cols[3:5]==["56","67"]:
            if cols[6]!="None":
                raise ValueError("tagged oil")
            del parts["Structures"][key]
    start=max(map(int,parts["Structures"]),default=0)
    for i,(code,x,y) in enumerate(base,1):
        event,tag=(f"F1EC{i:02X}{n:02X}" for n in (1,2))
        for key,identifier,value in [
            ("Triggers",event,f"Neutral,<none>,Spur{i},0,1,1,1,0"),
            ("Events",event,"1,13,0,0"),
            ("Actions",event,"1,14,0,4475,0,0,0,0,A"),
            ("Tags",tag,f"0,Spur{i},{event}"),
        ]:
            if any(identifier.casefold()==k.casefold() for k in parts[key]):
                raise ValueError("occupied extension trigger")
            parts[key][identifier]=value
        parts["Structures"][str(start+i)]=f"Neutral,{code},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
    parts["Units"]={i:f"<human player>,CMIN,256,{62+i},85,0,Guard,None,0,-1,0,-1,1,1" for i in range(3)}
    for key,content in parts.items():
        data=replace_section(data,key,content)
    return data
