"""Paired seat checks for all ten countries on four maps. Explicit Windows integration only."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import shutil
import sys

ROOT=Path(__file__).resolve().parents[5]
MAPS={"PCOFDUNE.MAP":(0,1),"XHAILMARY.MAP":(0,1),"TOUROFEGYPT.MAP":(1,4),"XMP32S8.MAP":(0,6)}


def summarize(path):
    seen=set()
    first={}
    prev=None
    frames=[]
    with path.open(encoding="utf8") as file:
        for row in file:
            frame,credits,buildings,units,chosen,count,enemy,ore,production,captures=row.rstrip("\n").split("\t")
            if int(captures):
                first.setdefault("capture_observed",int(frame))
            frame=int(frame)
            frames.append(frame)
            seen.update(buildings.split()+units.split())
            for tag,group in (("yard","GACNST NACNST YACNST"),("power","GAPOWR NAPOWR YAPOWR"),
                              ("ore","GAREFN NAREFN YAREFN"),("factory","GAWEAP NAWEAP YAWEAP"),
                              ("armor","MTNK HTNK LTNK"),("miner","HARV CMIN SLAV")):
                if seen.intersection(group.split()):
                    first.setdefault(tag,frame)
            if prev is not None and int(credits)>prev:
                first.setdefault("cash_rise",frame)
            if int(enemy):
                first.setdefault("contact",frame)
            if production:
                first.setdefault("queue",frame)
            prev=int(credits)
    return first,frames


def play(args,task):
    name,side=task
    d=args.out/(name+"-"+str(side))
    d.mkdir()
    bots={k:dict(kind="exe",path=str(args.out/"ares-bot.exe"),args=["--metrics",str(d/(k+".tsv"))]) for k in "ab"}
    if args.atlas:
        atlas=args.maps[name]
        path=d/"atlas.json"
        path.write_text(json.dumps(atlas),encoding="utf8")
        for b in bots.values():
            b["args"][:0]=["--atlas",str(path),atlas["source"]+"-"+atlas["rules"]]
    lineup=[dict(bot=k,side=(side+5*i)%10,waypoint=wp) for i,(k,wp) in enumerate(zip("ab",MAPS[name]))]
    cfg=dict(rules="full",map=name,bots=bots,lineup=lineup,intervalFrames=16,unitCount=0,
             startingCredits=10000,superweapons=False,scenarioSeed=args.seed,botMs=600,
             repeats=1,trace="none",maxFrames=args.frames)
    config=d/"config.json"
    config.write_text(json.dumps(cfg),encoding="utf8")
    with (d/"stdout.txt").open("x") as log:
        p=subprocess.run([str(ROOT/"runtime/ares/judge-main/RaArena.exe"),"run","--config",str(config),
                          "--game",str(ROOT/"runtime/yr"),"--vera-host",str(ROOT/"runtime/ares/judge-rust/release/ra-arena-vera.exe"),
                          "--out",str(d/"match"),"--allow-exe-bots"],cwd=ROOT,timeout=300,stdout=log,stderr=subprocess.STDOUT)
    result=json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    ok=(p.returncode in (0,2) and not result["faults"] and result["frames"]==[args.frames]*2
        and result["reason"]=="maxFrames reached")
    rows=[]
    for seat in lineup:
        path=d/(seat["bot"]+".tsv")
        first,frames=summarize(path) if path.exists() else ({},[])
        passed=ok and frames==list(range(0,args.frames,16)) and all(k in first for k in
                     ("yard","power","ore","factory","miner","cash_rise","queue"))
        rows.append(dict(map=name,side=seat["side"],first=first,passed=passed,reason=result["reason"]))
    print(name,side,result["reason"],[r["passed"] for r in rows],flush=True)
    return rows


def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--out",required=True,type=Path)
    cli.add_argument("--frames",default=5600,type=int)
    cli.add_argument("--seed",default=42,type=int)
    cli.add_argument("--jobs",default=2,type=int,choices=range(1,9))
    cli.add_argument("--map",choices=MAPS)
    cli.add_argument("--atlas",action="store_true",help="use static map knowledge from retail multimd.mix")
    cli.add_argument("--pair",type=int,choices=range(5))
    args=cli.parse_args()
    if not 160<=args.frames<=50000 or args.frames%16:
        cli.error("expected multiple of 16 within 160..50000")
    args.out=args.out.resolve()
    if not args.out.is_relative_to((ROOT/"runs").resolve()):
        cli.error("choose a new directory under runs")
    args.out.mkdir(parents=True)
    shutil.copyfile(ROOT/"runtime/ares/target/fast/ares-bot.exe",args.out/"ares-bot.exe")
    tasks=[(name,i) for name in MAPS if not args.map or name==args.map for i in range(5)
           if args.pair is None or i==args.pair]
    if args.atlas:
        sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"rules"))
        from atlas import build,load_map
        args.maps={name:build(load_map(ROOT/"runtime/yr/multimd.mix",name),
                   (ROOT/"ini/rulesmd.ini").read_bytes(),MAPS[name]) for name in sorted({n for n,_ in tasks})}
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        rows=[r for group in pool.map(lambda t:play(args,t),tasks) for r in group]
    (args.out/"summary.json").write_text(json.dumps(rows,indent=2),encoding="utf8")
    print(sum(r["passed"] for r in rows),"/",len(rows))
    if not all(r["passed"] for r in rows):
        raise SystemExit(1)


if __name__=="__main__":
    main()
