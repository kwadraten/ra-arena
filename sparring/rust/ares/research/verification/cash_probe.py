"""Explicit RA Arena v2 paired economy experiment. See README.md. No game imports."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[5]
TYPES = {0: ("GAPOWR", "GAREFN", "CMIN"), 5: ("NAPOWR", "NAREFN", "HARV")}


def order(view, side, delay, first_offer):
    power, refinery, _ = TYPES[side]
    buildings = {u["type"] for u in view["buildings"]}
    actions = view["actions"]
    if not buildings:
        return next((a for a in actions if a["kind"] == "deploy"), None), first_offer
    if refinery in buildings:
        return None, first_offer
    wanted = power if power not in buildings else refinery
    place = next((a for a in actions if a["kind"] == "place"), None)
    if place:
        return place, first_offer
    if any(p["category"] == "building" for p in view.get("production") or []):
        return None, first_offer
    produce = next((a for a in actions if a["kind"] == "produce" and a.get("type") == wanted), None)
    if produce and wanted == refinery:
        if first_offer is None:
            first_offer = view["frame"]
        if view["frame"] < first_offer + delay:
            return None, first_offer
    return produce, first_offer


def seat(path, side, delay):
    if sys.stdin.readline(16).strip() != "BOOT":
        raise ValueError("missing BOOT")
    print('{"type":"ready","protocolVersion":2}', flush=True)
    first = None
    _, refinery, miner = TYPES[side]
    with path.open("x", newline="", encoding="utf8") as f:
        w = csv.writer(f)
        w.writerow(["frame", "credits", "offer", "refinery", "miner", "order", "product"])
        while line := sys.stdin.readline(1048578):
            if not line.endswith("\n"):
                raise ValueError("incomplete frame")
            v = json.loads(line)
            a, first = order(v, side, delay, first)
            ref = next((u for u in v["buildings"] if u["type"] == refinery), None)
            loc = f"{ref['x']},{ref['y']}" if ref else ""
            w.writerow([v["frame"], v["economy"]["credits"], first, loc,
                        sum(u["type"] == miner for u in v["units"]),
                        a["kind"] if a else "", a.get("type", "") if a else ""])
            f.flush()  # The judge may end the process immediately after its last reply.
            print(json.dumps({"type": "act", "tick": v["tick"], "actionIds": [a["id"]] if a else []}), flush=True)


def summarize(rows, side):
    def first(predicate):
        return next(int(r["frame"]) for r in rows if predicate(r))
    money = [int(r["credits"]) for r in rows]
    income = [(int(r["frame"]), b-a) for r, a, b in zip(rows[1:], money, money[1:]) if b > a]
    if not income:
        raise ValueError("no observed income, extend horizon")
    return dict(offer=int(next(r["offer"] for r in rows if r["offer"])),
                start=first(lambda r: r["product"] == TYPES[side][1] and r["order"] == "produce"),
                placed=first(lambda r: r["refinery"]), miner=first(lambda r: int(r["miner"])),
                location=next(r["refinery"] for r in rows if r["refinery"]),
                paid=sum(max(a-b, 0) for a,b in zip(money, money[1:])),
                final=money[-1], income=income)


def run(args, delay):
    d = args.out.resolve() / f"side-{args.side}-seed-{args.seed}-delay-{delay}"
    d.mkdir(parents=True, exist_ok=False)
    def bot(name, offset):
        return {"kind":"exe", "path":sys.executable,
                "args":["-I", str(Path(__file__).resolve()), "--seat", str(d / (name+".csv")),
                        "--side",str(args.side),"--delay",str(offset)]}
    cfg = {"rules":"full","map":args.map, "bots":{"probe":bot("probe",delay),"control":bot("control",0)},
           "lineup":[{"bot":name,"side":args.side,"waypoint":i} for i,name in enumerate(("probe","control"))],
           "intervalFrames":16,"maxFrames":args.frames,"unitCount":0,"superweapons":False,
           "startingCredits":10000,"scenarioSeed":args.seed,"repeats":1,"trace":"none","botMs":600}
    config = d / "config.json"
    config.write_text(json.dumps(cfg),encoding="utf8")
    proc = subprocess.run([str(args.arena.resolve()),"run","--config",str(config),"--game",str(args.game.resolve()),
                    "--vera-host",str(args.host.resolve()),"--out",str(d/"match"),"--allow-exe-bots"],
                   cwd=ROOT,check=False,timeout=240)
    if proc.returncode not in (0,2):
        proc.check_returncode()
    result = json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    if (result["faults"] or result["reason"] != "maxFrames reached" or
            result["frames"] != [args.frames, args.frames]):
        raise ValueError("incomplete match")
    manifest = json.loads((d/"match/manifest.json").read_text(encoding="utf-8-sig"))
    with (d/"probe.csv").open(encoding="utf8") as f:
        rows = list(csv.DictReader(f))
    if len(rows) != result["decisions"] or [int(r["frame"]) for r in rows] != list(range(0,args.frames,16)):
        raise ValueError("missing or irregular samples")
    hashes = manifest["roundHashes"]["1"]
    return {**summarize(rows,args.side),"map_hash":hashes["mapHash"],"rules_hash":hashes["rulesHash"],
            "host":manifest["hostVersion"],"last":int(rows[-1]["frame"])}, rows


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--arena",type=Path,default=ROOT/"dotnet/Arena/bin/Release/net8.0/RaArena.exe")
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--host",type=Path,default=ROOT/"target/release/ra-arena-vera.exe")
    p.add_argument("--side",type=int,choices=TYPES,default=0)
    p.add_argument("--map",default="PCOFDUNE.MAP")
    p.add_argument("--seed",type=int,default=42)
    p.add_argument("--frames",type=int,default=5408)
    p.add_argument("--delay",type=int,default=480)
    p.add_argument("--out",type=Path)
    p.add_argument("--seat",type=Path,help=argparse.SUPPRESS)
    args=p.parse_args()
    if args.seat:
        return seat(args.seat,args.side,args.delay)
    if not args.out or args.delay <= 0 or args.delay%16:
        p.error("provide --out and a positive multiple of 16 for --delay")
    a, x = run(args,0)
    b, y = run(args,args.delay)
    if (any(a[k]!=b[k] for k in ("host","map_hash","rules_hash","offer","location","paid","last"))
        or b["start"]-a["start"]!=args.delay or len(x)!=len(y)
        or any(r["frame"]!=s["frame"] or (int(r["frame"])<a["offer"] and r!=s) for r,s in zip(x,y))):
        raise ValueError("unmatched conditions, inspect raw records")
    diff=[int(r["credits"])-int(s["credits"]) for r,s in zip(x,y)]
    summary=dict(early=a,delayed=b,final_gap=diff[-1],min_gap=min(diff),max_gap=max(diff),
                 first_income_shift=b["income"][0][0]-a["income"][0][0])
    print(json.dumps(summary,ensure_ascii=True))


if __name__ == "__main__":
    main()
