"""Single public target interventions. See check_fire_clock.py for usage."""

# Freeze partition before sampling. Opposite initial facings on both sides.
CALIBRATION = {
    "cal-fit-near": ("fit", 4, 64),
    "cal-fit-mid": ("fit", 5, 192),
    "cal-fit-edge": ("fit", 6, 64),
    "cal-test-near": ("test", 4, 192),
    "cal-test-mid": ("test", 5, 64),
    "cal-test-edge": ("test", 6, 192),
    "cal-test-north3": ("test", 3, 0),
    "cal-test-south3": ("test", 3, 128),
    "cal-test-north4": ("test", 4, 0),
    "cal-test-south4": ("test", 4, 128),
    "cal-test-north5": ("test", 5, 0),
    "cal-test-south5": ("test", 5, 128),
    # Fresh oblique orientations for the subsequent phase-carry hypothesis.
    "cal-oblique-a": ("oblique", 3, 32),
    "cal-oblique-b": ("oblique", 4, 96),
    "cal-oblique-c": ("oblique", 5, 160),
    "cal-oblique-d": ("oblique", 6, 224),
}
TARGET = ("NAHAND", 35, 75)


def prepare_calibration(data, m, fixture, replace_section):
    waypoints = m.get("Waypoints", {})
    if (fixture not in CALIBRATION or waypoints.get("0") != "81056"
            or waypoints.get("1") != "54082" or any(m.get(k) for k in (
                "Infantry", "Units", "MTNK", "NAHAND", "105mm", "AP", "Cannon"))):
        raise ValueError("unexpected calibration layout or rule override")
    _, gap, facing = CALIBRATION[fixture]
    _, x, y = TARGET
    sections = {k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags")}
    event, tag = "F1CAAA01", "F1CAAA02"
    for section, key, value in [
        ("Triggers",event,"Neutral,<none>,Cal,0,1,1,1,0"),
        ("Events",event,"1,13,0,0"),
        ("Actions",event,"1,14,0,4476,0,0,0,0,A"),
        ("Tags",tag,f"0,Cal,{event}"),
    ]:
        if any(key.casefold()==s.casefold() for s in sections[section]):
            raise ValueError("occupied calibration trigger")
        sections[section][key] = value
    key = str(max(map(int, sections["Structures"]),default=0)+1)
    sections["Structures"][key] = f"Neutral,NAHAND,256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
    sections["Units"] = {0:f"<human player>,MTNK,256,{x+gap},{y},{facing},Guard,None,0,-1,0,-1,1,1"}
    # Prevent paid repairs. No changes to fire, motion, health or armor.
    sections["NAHAND"] = {"ClickRepairable":"no"}
    for name, contents in sections.items():
        data=replace_section(data,name,contents)
    return data
