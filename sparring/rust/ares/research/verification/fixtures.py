"""Explicit local interventions, based on the user's map, never stock benchmarks."""
import re
from air_fixture import AIR_FIXTURES, prepare_air
from rear_fixture import REAR_FIXTURES, prepare_rear
from breach_fixture import BREACHES, prepare_breach
from field import FIELDS, prepare_field
from outpost_fixture import OUTPOSTS, prepare_outpost
from volley_fixture import VOLLEYS, prepare_volley
from tower_fixture import TOWERS, prepare_tower
from drop_fixture import DROP_CASES, prepare_drop
from squads_fixture import SQUADS, prepare_squads
from v3_fixture import V3_CASES, prepare_v3
from mind_fixture import MIND_CASES, prepare_mind
from rotation_fixture import ROTATIONS, prepare_rotation
from trade_fixture import TRADES, prepare_trade
from campaign_fixture import CAMPAIGNS, prepare_campaign
from return_fixture import RETURNS, prepare_return
from calibration_fixture import CALIBRATION, prepare_calibration
from extension_fixture import EXTENSIONS, prepare_extension
from clearance_fixture import CLEARANCE,prepare_clearance
from infiltration_fixture import INFILTRATION, prepare_infiltration

VEHICLES = {"crate-allied": "AMCV", "crate-soviet": "SMCV", "crate-yuri": "PCV"}
REPAIRS = {"repair-factory": "NAWEAP", "repair-cannon": "GTGCAN", "repair-yard": "GACNST"}
CARRIERS = {"courier-ifv": "FV", "courier-flak": "HTK",
            "crossing-flak": "HTK", "crossing-immune": "HTK"}
NAMES = (*RETURNS, *CAMPAIGNS, *CLEARANCE, *TRADES, *ROTATIONS, *MIND_CASES, *V3_CASES, *EXTENSIONS, *DROP_CASES, *CALIBRATION, *SQUADS, *TOWERS, *VOLLEYS, *OUTPOSTS, *REAR_FIXTURES, *AIR_FIXTURES, *BREACHES, *VEHICLES, "crate-random", *REPAIRS, *CARRIERS, *FIELDS, *INFILTRATION)


def replace_section(data, section, contents):
    expression = rb"(?ims)^\[" + re.escape(section.encode("ascii")) + rb"\][^\n]*\n.*?(?=^\[|\Z)"
    if len(re.findall(expression, data)) > 1:
        raise ValueError("ambiguous section")
    data = re.sub(expression, b"", data)
    block = "\r\n[" + section + "]\r\n" + "".join(f"{k}={v}\r\n" for k, v in contents.items())
    return data.rstrip(b"\x1a\x00") + block.encode("ascii")


def prepare(data, rules, name, fixture):
    from atlas import parse
    if name != "PCOFDUNE.MAP" or fixture not in NAMES:
        raise ValueError("fixture requires PCOFDUNE.MAP")
    m = parse(data.decode("latin1").encode())[0]
    if not {0, 1} <= {int(k) for k in m["Waypoints"]}:
        raise ValueError("missing fixture starts")
    if "Digest" in m:
        data = re.sub(rb"(?ims)^\[Digest\][^\n]*\n.*?(?=^\[|\Z)", b"", data)
    if fixture in RETURNS:
        return prepare_return(data, m, fixture, replace_section)
    if fixture in CAMPAIGNS:
        return prepare_campaign(data, m, fixture, replace_section)
    if fixture in CLEARANCE:
        return prepare_clearance(data,m,fixture,replace_section)
    if fixture in DROP_CASES:
        return prepare_drop(data, m, fixture, replace_section)
    if fixture in TOWERS:
        return prepare_tower(data, m, fixture, replace_section)
    if fixture in BREACHES:
        return prepare_breach(data,m,fixture,replace_section)
    if fixture in OUTPOSTS:
        return prepare_outpost(data,m,fixture,replace_section)
    if fixture in VOLLEYS:
        return prepare_volley(data,m,fixture,replace_section)
    if fixture in SQUADS:
        return prepare_squads(data,m,fixture,replace_section)
    if fixture in TRADES:
        return prepare_trade(data,m,fixture,replace_section)
    if fixture in ROTATIONS:
        return prepare_rotation(data,m,fixture,replace_section)
    if fixture in MIND_CASES:
        return prepare_mind(data,m,fixture,replace_section)
    if fixture in V3_CASES:
        return prepare_v3(data,m,fixture,replace_section)
    if fixture in CALIBRATION:
        return prepare_calibration(data,m,fixture,replace_section)
    if fixture in EXTENSIONS:
        return prepare_extension(data,m,fixture,replace_section)
    if fixture in REAR_FIXTURES:
        return prepare_rear(data,m,fixture,replace_section)
    if fixture in AIR_FIXTURES:
        return prepare_air(data,m,fixture,replace_section)
    if fixture in INFILTRATION:
        return prepare_infiltration(data,m,fixture,replace_section)
    if fixture in FIELDS:
        return prepare_field(data,m,fixture,replace_section)
    if fixture in CARRIERS:
        if m["Waypoints"]["0"] != "81056" or m.get("Infantry") or m.get("Units"):
            raise ValueError("unexpected intervention layout")
        if fixture.startswith("crossing-"):
            blocker = "E1" if fixture == "crossing-flak" else "GGI"
            # Hold the blocker in the lane. Otherwise the built-in AI sends
            # the preplaced infantry back to its own yard before first contact.
            if m.get(blocker):
                raise ValueError("unexpected infantry override")
            data = replace_section(data, blocker, {"Speed": 0})
            data = replace_section(data, "Infantry", {
                0: "<human player>,SENGINEER,256,59,72,0,Guard,0,None,0,-1,0,1,1",
                1: f"Computer,{blocker},256,61,71,0,Guard,0,None,0,-1,0,1,1"
            })
            return replace_section(data, "Units", {
                0: "<human player>,HTK,256,58,72,0,Guard,None,0,-1,0,-1,1,1"
            })
        return replace_section(data, "Units", {
            0: f"<human player>,{CARRIERS[fixture]},256,60,73,0,Guard,None,0,-1,0,-1,1,1"
        })
    if fixture in REPAIRS:
        if m["Waypoints"]["0"] != "81056" or m.get("Infantry") or m.get("Units"):
            raise ValueError("unexpected intervention layout")
        # The current skirmish player's preplaced structures are omitted by
        # retail. A damaged mobile gift deploys as a real yard. Non-mobile
        # fixtures get only the tagged building by action 14 after launch.
        mobile = fixture == "repair-yard"
        if not mobile:
            structures = dict(m["Structures"])
            key = str(max(map(int, structures)) + 1)
            structures[key] = f"Neutral,{REPAIRS[fixture]},100,62,81,0,F1AA0002,0,0,1,0,0,None,None,None,0,0"
            data = replace_section(data, "Structures", structures)
            for section, identifier, value in [
                ("Triggers", "F1AA0001", "Neutral,<none>,TestBuilding,0,1,1,1,0"),
                ("Events", "F1AA0001", "1,13,0,0"),
                ("Actions", "F1AA0001", "1,14,0,4475,0,0,0,0,A"),
                ("Tags", "F1AA0002", "0,TestBuilding,F1AA0001"),
            ]:
                if identifier in m.get(section, {}):
                    raise ValueError("occupied trigger ID")
                data = replace_section(data, section, {**m.get(section, {}), identifier: value})
        data = replace_section(data, "Infantry", {
            0: "<human player>,SENGINEER,256,61,82,0,Guard,0,None,0,-1,0,1,1"
        })
        enemy_x = 71 if mobile else 68
        attackers = {
            i: f"Computer,HTNK,256,{enemy_x},{81+i},128,Hunt,None,0,-1,0,-1,1,1"
            for i in range(3)
        }
        if mobile:
            attackers[9] = "<human player>,AMCV,70,63,82,0,Guard,None,0,-1,0,-1,1,1"
        return replace_section(data, "Units", attackers)
    # Stock multiplayer discards map-authored crate overlays. Spawn boxes
    # through the real lobby rules and never reveal their positions to a bot.
    options = {"CrateMinimum": 6, "CrateMaximum": 6, "CrateOnlyOnLand": "yes"}
    if fixture in VEHICLES:
        options["UnitCrateType"] = VEHICLES[fixture]
        data = replace_section(data, "Powerups", {"Unit": "100,<none>,no"})
    return replace_section(data, "CrateRules", options)
