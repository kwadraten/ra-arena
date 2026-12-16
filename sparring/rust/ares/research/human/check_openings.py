"""Optional stock-data audit. See OPENINGS.md. Does not write MIX contents or run a match."""
from argparse import ArgumentParser
from pathlib import Path
from hashlib import sha256
import sys

from check_hypotheses import read

# IDs name the scenario, not a fixed script executed by the Rust bot.
MAPS = {
    "D": ("PCOFDUNE", (0, 1), "沙丘一角（2）", "47f9f309c1377930e9d4a8d5d274e916b851ae37a261de4bea2f592f2fc9d1e3"),
    "I": ("XMP32S8", (0, 6), "冰天雪地（2-8）", "1098b6556114e5a6da206efc9090852cca4c96c2b683a399cd05aae75a416fa7"),
    "H": ("XHAILMARY", (0, 1), "萬福馬利亞（2）", "29e0211b44f4172ec015db258b3f5f293779ba6b9bd3075931c2235f6354ae3f"),
    "E": ("TOUROFEGYPT", (1, 4), "埃及之旅（2-6）", "933a637e1030ad1b1c114f512f68b8b27c5e1f407d726a35a0611b1773a36295"),
}
COUNTRIES = {
    "U": ("Americans", "GACNST"), "F": ("French", "GACNST"),
    "S": ("Arabs", "NACNST"), "Y": ("YuriCountry", "YACNST"),
}
PLANS = {
    "DU": "GAPOWR GAPILE ADOG ENGINEER GAREFN GAWEAP MTNK AMRADR",
    "DS": "NAPOWR NAHAND DOG SENGINEER NAREFN NAWEAP HTNK",
    "DF": "GAPOWR GAPILE ADOG ENGINEER GAREFN GAWEAP MTNK GAAIRC GAPOWR GTGCAN",
    "DY": "YAPOWR YABRCK BRUTE YENGINEER YAREFN YAWEAP YTNK",
    "IU": "GAPOWR GAPILE ADOG GAREFN GAWEAP CMIN AMRADR MTNK",
    "IS": "NAPOWR NAHAND DOG NAREFN NAWEAP HTNK NARADR DESO",
    "IF": "GAPOWR GAPILE ADOG GAREFN GAAIRC GAPOWR GTGCAN GAWEAP",
    "IY": "YAPOWR YABRCK BRUTE YAREFN YAWEAP YTNK SMIN NAPSIS TELE",
    "HU": "GAPOWR GAPILE ADOG ENGINEER GAREFN ENGINEER GAWEAP MTNK AMRADR",
    "HS": "NAPOWR NAHAND DOG SENGINEER NAREFN NAWEAP HTNK HTK",
    "HF": "GAPOWR GAPILE ADOG ENGINEER GAREFN GAWEAP MTNK GAAIRC GAPOWR GTGCAN",
    "HY": "YAPOWR YABRCK INIT YENGINEER YAREFN YAWEAP YTNK NAPSIS TELE",
    "EU": "GAPOWR GAPILE ADOG GAREFN GAWEAP MTNK AMRADR CMIN",
    "ES": "NAPOWR NAHAND DOG NAREFN NAWEAP HTNK NAREFN NAPOWR NARADR DESO",
    "EF": "GAPOWR GAPILE ADOG GAREFN GAWEAP MTNK GAAIRC GAPOWR GTGCAN",
    "EY": "YAPOWR YABRCK INIT YAREFN YAWEAP YTNK NAPSIS TELE",
}


def label(csf, key):
    """One ordinary stock CSF label only. Fail closed on ambiguous or extended records."""
    raw = key.upper().encode("ascii")
    prefix = b" LBL" + (1).to_bytes(4, "little") + len(raw).to_bytes(4, "little") + raw
    if not csf.startswith(b" FSC") or csf.upper().count(prefix) != 1:
        raise ValueError(f"ambiguous or missing CSF label {key}")
    pos = csf.upper().index(prefix) + len(prefix)
    if csf[pos:pos+4] != b" RTS":
        raise ValueError(f"unsupported label type {key}")
    length = int.from_bytes(csf[pos+4:pos+8], "little")
    encoded = csf[pos+8:pos+8+length*2]
    if not 0 < length < 256 or len(encoded) != length * 2:
        raise ValueError(f"bad CSF string length {key}")
    return bytes(b ^ 255 for b in encoded).decode("utf-16-le")


def check_plan(rules, country, sequence):
    nation, yard = COUNTRIES[country]
    built = {yard}
    cost = net = 0
    for code in sequence.split():
        row = rules[code]
        if not 0 <= int(row["techlevel"]) <= 10:
            raise ValueError(f"{code} level")
        if (nation not in row["owner"].split(",") or
                nation not in row.get("requiredhouses", nation).split(",") or
                nation in row.get("forbiddenhouses", "").split(",")):
            raise ValueError(f"{code} country")
        for need in row["prerequisite"].split(","):
            options = rules["General"].get("prerequisite" + need.lower(), need).split(",")
            if not built.intersection(options):
                raise ValueError(f"{code} requires {need}")
        cost += int(row["cost"])
        net += int(row.get("power", 0))
        if net < 0:
            raise ValueError(f"power deficit at {code}")
        built.add(code)
    return cost, net


def run(retail, ini):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
    import atlas
    rules_data = read(ini)
    rules = atlas.parse(rules_data)[0]
    print("rules", sha256(rules_data).hexdigest())
    for key in ["multiplayeraicm", "aivirtualpurifiers", "purifierbonus"]:
        print(key, rules["General"][key])
    pkt = atlas.load_map(retail / "langmd.mix", "missionsmd.pkt")
    sections = {k.lower(): v for k, v in atlas.parse(pkt.decode("latin1").encode())[0].items()}
    csf = atlas.load_map(retail / "langmd.mix", "ra2md.csf")
    for tag, (name, seats, expected, digest) in MAPS.items():
        meta = sections[name.lower()]
        title = label(csf, meta["description"])
        data = atlas.load_map(retail / "multimd.mix", name + ".MAP")
        if sha256(data).hexdigest() != digest or title != expected:
            raise ValueError(f"{tag} retail edition differs, review map and language")
        info = atlas.build(data, rules_data, seats)
        print(name, ascii(title), meta["gamemode"], info["starts"], info["tech"])
        print("gem regions", [(p["cell"], p["gems"]) for p in info["regions"] if p["gems"]])
        local = {k: dict(v) for k, v in rules.items()}
        for section, entries in info["layer"].items():
            if section in ("General", "GAYARD", "NAYARD", "YAYARD"):
                local[section].update({k.lower(): v for k, v in entries.items()})
            elif section in set(" ".join(PLANS.values()).split()):
                raise ValueError(f"review additional object override {section}")
        print("yard levels", [local[k]["techlevel"] for k in ("GAYARD", "NAYARD", "YAYARD")])
        for country in COUNTRIES:
            key = tag + country
            print(key, *check_plan(local, country, PLANS[key]))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--retail", type=Path)
    parser.add_argument("--rules", type=Path)
    args = parser.parse_args()
    if not args.retail or not args.rules:
        print("SKIP optional local assets, pass --retail and --rules")
    elif not all(path.is_file() for path in
                 (args.rules, args.retail / "langmd.mix", args.retail / "multimd.mix")):
        raise SystemExit("SKIP missing local files")
    else:
        run(args.retail, args.rules)
