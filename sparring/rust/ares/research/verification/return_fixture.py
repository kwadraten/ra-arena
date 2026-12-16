"""Longer combined maneuvers. See RETURN.md. No changes to combat rules."""
from campaign_fixture import prepare_deployment
from rotation_fixture import SCREENS

RETURNS = ("return-close", "return-hurt", "return-five", "return-tail",
           "return-deep", "return-quiet", "return-empty", "return-far")


def deployment(name):
    if name not in RETURNS:
        raise ValueError("unknown return fixture")
    source = {"return-hurt": "hurt", "return-tail": "tail",
              "return-empty": "no-prism", "return-far": "five"}.get(name, "close")
    own, away = SCREENS["rotation-line-" + source]
    if name == "return-five":
        own = (*own, ("HTNK", 43, 77, 256))
    troops = [(seat, unit, y - 1, x + 1, hp) for seat, team in enumerate((own, away))
              for unit, x, y, hp in team]
    sites = [(1, "GAWEAP", 79, 35)]
    if name != "return-quiet":
        sites.append((1, "NALASR", 67, 52))
    if name == "return-deep":
        sites.append((1, "NALASR", 65, 60))
    return troops, sites


def prepare_return(data, m, fixture, replace_section):
    if any(m.get(k) for k in ("AP", "LaserWH", "Comet", "CometFragment", "SuperComet",
                              "GuardElectric", "120mm", "105mm", "MTNK", "HTNK", "SREF", "NALASR")):
        raise ValueError("unexpected return override")
    return prepare_deployment(data, m, *deployment(fixture), replace_section)
