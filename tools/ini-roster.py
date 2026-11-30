#!/usr/bin/env python3
"""Parse retail rulesmd.ini and dump the unit/building roster with key stats
relevant to bot knowledge tables. Compares against hardcoded IDs in
sparring/iron/lib/knowledge.lua and reports mismatches.

Usage: python tools/ini-roster.py [--ini ini/rulesmd.ini]
"""
import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def parse_ini(path: Path) -> dict[str, dict[str, str]]:
    sections: dict[str, dict[str, str]] = {}
    current = None
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line or line.startswith(";"):
            continue
        m = re.match(r"^\[(.+)\]$", line)
        if m:
            current = m.group(1)
            sections.setdefault(current, {})
            continue
        if current and "=" in line:
            key, _, val = line.partition("=")
            sections[current][key.strip()] = val.split(";")[0].strip()
    return sections


def list_values(sec: dict[str, str]) -> list[str]:
    out = []
    for k in sorted(sec, key=lambda x: (len(x), x)):
        if k.isdigit():
            out.append(sec[k])
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ini", type=Path, default=ROOT / "ini" / "rulesmd.ini")
    args = ap.parse_args()
    ini = parse_ini(args.ini)

    roster = {}
    for cat, listsec in [("infantry", "InfantryTypes"), ("vehicle", "VehicleTypes"),
                         ("aircraft", "AircraftTypes"), ("building", "BuildingTypes")]:
        ids = list_values(ini.get(listsec, {}))
        for uid in ids:
            sec = ini.get(uid, {})
            roster[uid] = {
                "cat": cat,
                "cost": sec.get("Cost", "?"),
                "speed": sec.get("Speed", "?"),
                "crusher": sec.get("Crusher", "-"),
                "crushable": sec.get("Crushable", "-"),
                "owner": sec.get("Owner", "?")[:60],
                "prereq": sec.get("Prerequisite", "?")[:70],
                "primary": sec.get("Primary", "-"),
                "power": sec.get("Power", "-"),
                "powered": sec.get("Powered", "-"),
                "techlevel": sec.get("TechLevel", "?"),
            }

    # compare with knowledge.lua ids
    know = (ROOT / "sparring" / "iron" / "lib" / "knowledge.lua").read_text(encoding="utf-8")
    known_ids = set(re.findall(r"^\s*([A-Z][A-Z0-9]{2,7})\s*=", know, re.M))
    known_ids |= set(re.findall(r'K\.units\.([A-Z][A-Z0-9]{2,7})', know))
    known_ids |= set(re.findall(r'"([A-Z][A-Z0-9]{2,7})"', know))

    print(f"{'ID':8} {'cat':9} {'cost':>5} {'spd':>4} {'crush':>5} {'crshbl':>6} {'prereq':50} {'inK':>3}")
    missing = []
    for uid in sorted(roster):
        r = roster[uid]
        if r["cat"] == "building" and not any(
                k in uid for k in ("GA", "NA", "YA", "CA", "GTG", "TESLA")):
            continue
        ink = "Y" if uid in known_ids else ""
        if not ink and r["cat"] != "building":
            missing.append(uid)
        print(f"{uid:8} {r['cat']:9} {r['cost']:>5} {str(r['speed']):>4} {str(r['crusher']):>5} {str(r['crushable']):>6} {r['prereq']:50} {ink:>3}")
    if missing:
        print("\nNOT in knowledge.lua:", ", ".join(missing))
    # ids in knowledge but not in roster (typos!)
    phantom = [k for k in sorted(known_ids) if len(k) >= 3 and k not in roster and k.isupper()
               and k not in {"MCV", "FV", "GGI", "E1", "E2"}]
    phantom = [k for k in phantom if not k.startswith(("GA", "NA", "YA")) or k in roster]
    print("\nids in knowledge.lua missing from retail roster (verify):", ", ".join(p for p in phantom if p not in ini))
    return 0


if __name__ == "__main__":
    sys.exit(main())
