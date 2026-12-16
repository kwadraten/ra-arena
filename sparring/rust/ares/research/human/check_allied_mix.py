"""Independent YR Allied static stress test, see ALLIED_MIX.md."""
import argparse
from fractions import Fraction
import json
from pathlib import Path

from check_prism import profile, read_sections


def prices(ini, codes):
    if len(codes) > 64:
        raise ValueError("unbounded shopping list")
    cost = sum(int(ini[c]["Cost"]) for c in codes)
    power = sum(int(ini[c].get("Power", 0)) for c in codes)
    return {"cost": cost, "power": power}


def attack_pair(mirage, prism, target_health, team_size):
    """Stationary focus with first shots at zero. Fractions are nominal only."""
    if not 0 <= team_size <= 8 or target_health <= 0:
        raise ValueError("bad limit or strength")
    rows = []
    if not team_size:
        return rows
    for n in range(team_size + 1):
        raw = [(int(v["reload"]), count * Fraction(v["nominal"]))
               for count, v in [(n, mirage), (team_size - n, prism)] if count]
        if any(cadence < 1 or shot <= 0 for cadence, shot in raw):
            raise ValueError("requires positive direct hits")
        damage = Fraction(0)
        events = sorted((i * delay, shot) for delay, shot in raw for i in range(128))
        # If a weapon has more than 128 volleys before a candidate time,
        # fail rather than treating a truncated trace as an exact result.
        cutoff = min(delay for delay, _ in raw) * 128
        for frame, shot in events:
            if frame >= cutoff:
                raise ValueError("target outside modeled horizon")
            damage += shot
            if damage >= target_health:
                rows.append({"MGTK": n, "SREF": team_size - n, "frame": frame})
                break
        else:
            raise ValueError("target outside modeled horizon")
    return rows


def model(ini):
    opening = "GAPOWR GAPILE GAREFN GAWEAP".split()
    tech = opening + ["GAAIRC", "GATECH"]
    paid = tech + ["GAPOWR", "CMIN"] + ["MTNK"] * 3
    navy = paid + "GAYARD DEST DLPH AEGIS CARRIER".split()
    path = {"foundation": opening, "one_plant_tech": tech, "screen": paid,
            "two_mirage_one_prism": paid + ["MGTK", "MGTK", "SREF"],
            "carrier_group": navy}
    if ini["GAREFN"].get("FreeUnit") != "CMIN":
        raise ValueError("unexpected refinery gift")
    hits, waves = {}, {}
    for target in ["HTNK", "NAWEAP", "NATECH"]:
        p = {u: profile(ini, u, target) for u in ["MGTK", "SREF", "MTNK", "JUMPJET", "BEAG", "ORCA"]}
        hits[target] = p
        waves[target] = attack_pair(p["MGTK"], p["SREF"], int(ini[target]["Strength"]), 3)
    slots = int(ini["GAAIRC"]["NumberOfDocks"])
    if slots < 1 or int(ini["BEAG"]["Ammo"]) != 1:
        raise ValueError("unexpected runway or ammo")
    eagles = hits["NAWEAP"]["BEAG"]["hit_bounds"][1]
    if not 0 < eagles <= 32:
        raise ValueError("unbounded strike")
    path["nominal_korean_strike"] = opening + ["GAAIRC"] * ((eagles+slots-1)//slots) + ["BEAG"] * eagles
    return dict(packages={k: prices(ini, v) for k, v in path.items()}, hits=hits,
                stationary=waves, docks=slots, carrier={k: ini["CARRIER"][k]
                for k in ("Spawns", "SpawnsNumber", "SpawnRegenRate", "SpawnReloadRate")})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rules", type=Path)
    args = parser.parse_args()
    if args.rules.stat().st_size > 16 * 1024 * 1024:
        raise ValueError("oversized rules")
    # Retail [MirageWH] has a trailing // note. Only read literal stock keys.
    raw = args.rules.read_text(encoding="latin1")
    ini = read_sections("\n".join(line.partition("//")[0] for line in raw.splitlines()))
    print(json.dumps(model(ini), indent=2))
