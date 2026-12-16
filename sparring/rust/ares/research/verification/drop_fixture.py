"""American airdrop choices on a PCOFDUNE copy. No hidden positions are
passed to the bot. An authored trigger tops off a single charge,
leaving subsequent recharge and payload rules intact.
"""
REINFORCEMENTS = {"drop-west": "80046", "drop-east": "81065"}
DROP_CASES = ("drop-raid", "drop-home", "drop-front", "drop-wait", *REINFORCEMENTS)


def prepare_drop(data, m, fixture, replace_section):
    wp = m.get("Waypoints", {})
    if (fixture not in DROP_CASES or wp.get("0") != "81056" or wp.get("1") != "54082"
            or any(m.get(k) for k in ("Units", "Infantry", "Aircraft", "AMRADR", "PDPLANE", "E1",
                                     "GAPOWR", "AmericanParaDropSpecial", "MTNK", "NAWEAP", "NAPOWR",
                                     "HTNK", "E2"))):
        raise ValueError("unexpected drop fixture layout")
    sections = {k: dict(m.get(k, {})) for k in ("Structures", "Triggers", "Events", "Actions", "Tags")}
    buildings = sections["Structures"]
    if not buildings or any(not k.isdigit() for k in buildings):
        raise ValueError("unexpected structure keys")
    sites = [(0,"GAPOWR",58,76), (0,"AMRADR",60,80)]
    if fixture in ("drop-raid","drop-front"):
        sites.extend([(1,"NAWEAP",73,76), (1,"NAPOWR",71,81)])
    for i,(seat,code,x,y) in enumerate(sites):
        for r in buildings.values():
            old = r.split(",")
            if len(old)<7 or abs(int(old[3])-x)<=2 and abs(int(old[4])-y)<=2:
                raise ValueError("drop location occupied")
        event, tag = f"F1CE00{i}1", f"F1CE00{i}2"
        buildings[str(max(map(int,buildings))+1)] = (
            f"Neutral,{code},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0")
        for key, name, value in [
            ("Triggers",event,f"Neutral,<none>,Drop{i},0,1,1,1,0"),
            ("Events",event,"1,13,0,0"),
            ("Actions",event,f"1,14,0,{4475+seat},0,0,0,0,A"),
            ("Tags",tag,f"0,Drop{i},{event}"),
        ]:
            if name.casefold() in {k.casefold() for k in sections[key]}:
                raise ValueError("drop trigger collision")
            sections[key][name] = value
    if fixture=="drop-front":
        sections["Units"]={i:f"<human player>,MTNK,256,69,{77+i},0,Guard,None,0,-1,0,-1,1,1"
                           for i in range(3)}
    if fixture=="drop-home":
        sections["Units"]={0:"Computer,HTNK,256,65,81,0,Guard,None,0,-1,0,-1,1,1"}
    if fixture in REINFORCEMENTS:
        # The two controls change only the public reinforcement's ingress.
        # Do not score their presence unless contact is independently seen.
        team, script, force = "F1CE0500", "F1CE0600", "F1CE0700"
        if ({"23", "24"} & wp.keys() or {team, script, force} & {k.upper() for k in m}):
            raise ValueError("drop route collision")
        sections["Waypoints"] = dict(wp, **{"23":"81054", "24":REINFORCEMENTS[fixture]})
        for key, name, value in [
            ("TeamTypes", "931", team), ("ScriptTypes", "931", script), ("TaskForces", "931", force),
            ("Triggers","F1CE0801","Neutral,<none>,LateArrival,0,1,1,1,0"),
            ("Events","F1CE0801","1,13,0,58"),
            ("Actions","F1CE0801",f"1,80,1,{team},0,0,0,0,Y"),
            ("Tags","F1CE0802","0,LateArrival,F1CE0801"),
        ]:
            table=sections.setdefault(key,dict(m.get(key,{})))
            if name.casefold() in {k.casefold() for k in table}:
                raise ValueError("drop team collision")
            table[name]=value
        sections[team] = dict(Name="LateGroup",House="<Player @ B>",Script=script,TaskForce=force,
                              Max=1,Group=-1,Recruiter="yes",LooseRecruit="yes",Prebuild="no",
                              Priority=50,Full="no",Suicide="yes",VeteranLevel=1,Waypoint="Y")
        sections[script]={"Name":"Approach",0:"3,23",1:"0,2"}
        sections[force]={"Name":"LateGroup","Group":-1,0:"6,E2"}
    if fixture=="drop-wait":
        sections["Infantry"]={i:f"<human player>,E1,256,{55+i%4},{85+i//4},0,Guard,0,None,0,-1,0,1,1"
                              for i in range(10)}
    # Stock SuperWeaponTypes zero-based ordinal six. TAction 129 type 11 reads the
    # auxiliary percentage from the final token, not the waypoint name.
    for key, name, value in [
        ("Triggers","F1CE0901","Americans,<none>,TopUp,0,1,1,1,0"),
        ("Events","F1CE0901","1,13,0,3"),
        ("Actions","F1CE0901","1,129,11,6,0,0,0,0,100"),
        ("Tags","F1CE0902","0,TopUp,F1CE0901"),
    ]:
        if name.casefold() in {k.casefold() for k in sections[key]}:
            raise ValueError("drop top-up collision")
        sections[key][name]=value
    for key, section in sections.items():
        data=replace_section(data,key,section)
    return data
