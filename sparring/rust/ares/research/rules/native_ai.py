"""Offline previous-VERA economy and Ares public contact summaries, see NATIVE_AI.md."""
import argparse
from collections import Counter
from fractions import Fraction
import json
from pathlib import Path
from statistics import median

from atlas import ROOT, load_map
from economy import chopped, f32
from rules_model import parse
from timing import cooldown

# A deliberately narrow, named observed set. Other combatants are not inferred.
MOBILE = set("MTNK E1 FV GGI SNIPE JUMPJET BFRT MGTK SREF".split())


def previous(rules, overrides, balance, difficulty=0, seat=1):
    if not 0<=balance<=1_000_000 or not 0<=seat<8 or difficulty not in (0,1,2):
        raise ValueError("unsupported opening")
    g = rules["General"]
    row = rules[("Easy","Normal","Difficult")[difficulty]]
    def at(key):
        return int((overrides[key] if key in overrides else g[key]).split(",")[difficulty])
    pct = chopped(at("multiplayeraicm")*Fraction(.01))
    return dict(cash=balance+int(chopped(pct*balance)),
                ore=1+at("aivirtualpurifiers")*float(g["purifierbonus"]),
                first_team=at("teamdelays")+175*seat,team=at("teamdelays"),
                plan=at("alliedbasedefensecounts"),factory=at("warfactorycounts"),
                extra_cash=at("extrafactorycredits"),hate=at("aihatedelays"),
                response=int(float(g["basedefensedelay"])*900),
                auto_deploy=at("aiautodeployframedelay"),rof=f32(row["rof"]))


def observe(rows):
    counts,first = Counter(),{}
    start = None
    for row in rows:
        if row["frame"]==0:
            start = next((o[1:3] for o in row["own"] if o[0] in ("AMCV","SMCV","PCV")),None)
        if start is None:
            raise ValueError("expected starting MCV")
        enemies = [o for o in row.get("visible",()) if o[4]]
        counts |= Counter(o[0] for o in enemies)
        for code,x,y,*rest in enemies:
            first.setdefault(code,row["frame"])
            if code in MOBILE and max(abs(x-start[0]),abs(y-start[1]))<=12:
                first.setdefault("near",row["frame"])
    if not start:
        raise ValueError("empty diagnostics")
    return first,counts


def read_runs(paths):
    games = []
    for path in paths:
        for f in sorted(path.glob("*/ares.jsonl")):
            cfg = json.loads(load_map(f.with_name("config.json"),None))
            if (cfg["map"]!="PCOFDUNE.MAP" or cfg["scenarioSeed"]!=42 or cfg["intervalFrames"]!=16
                    or cfg["startingCredits"]!=10000 or cfg["unitCount"]!=0 or
                    [x["bot"] for x in cfg["lineup"]]!=["ares","native-brutal"]
                    or cfg["lineup"][1]["side"]!=0):
                continue
            if f.stat().st_size>32*1024**2:
                raise ValueError("large diagnostics")
            with f.open(encoding="utf-8") as data:
                first,counts = observe(json.loads(line) for line in data)
            games.append((first,counts))
            print(path.name,f.parent.name,*[first.get(k) for k in
                  ("GAPILL","NASAM","ATESLA","MTNK","near")],counts["GAWEAP"])
    for key in ("GAPILL","NASAM","ATESLA","MTNK","near"):
        found = [first[key] for first,_ in games if key in first]
        if found:
            print(key,len(found),min(found),median(found),max(found),dict(Counter(found)))
    print("GAWEAP concurrent",dict(Counter(c["GAWEAP"] for _,c in games)))


if __name__=="__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("runs",nargs="*",type=Path)
    a = p.parse_args()
    rules = parse(load_map(ROOT/"ini/rulesmd.ini",None))[0]
    vera = parse(load_map(ROOT/"third_party/vera20k/src/rules/vera_ai.ini",None))[0]["VeraAI"]
    for d in range(3):
        model = previous(rules,vera,10000,d)
        print(d,model,cooldown(int(rules[rules["MTNK"]["primary"]]["rof"]),1,0,house=model["rof"]))
    read_runs(a.runs)
