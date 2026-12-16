"""Short, serial public-seat settlement probes for SETTLEMENT.md. No full traces."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[5]
REFS=("NAREFN","GAREFN")
MINERS=("CMIN","HARV")
CASES=("yuri","cross","mix","weak","idle")


def intervene(data,code,case):
    from unload import fixture
    from rules_model import parse
    if case=="yuri":
        return data
    synthetic=fixture(data,code,"low" if case=="weak" else "partial")
    from fixtures import replace_section
    m=parse(synthetic.decode("latin1").encode())[0]
    b=m["Structures"]
    original="GAREFN" if code=="CMIN" else "NAREFN"
    opposite="NAREFN" if code=="CMIN" else "GAREFN"
    s=next(k for k,v in b.items() if v.startswith("Neutral,"+original+",") and ",58,85," in v)
    if case in ("cross","mix"):
        b[s]=b[s].replace(","+original+",",","+opposite+",")
    if case=="mix":
        b[str(max(map(int,b))+1)]=f"Neutral,{original},256,46,83,0,F1EE0302,0,0,1,0,0,None,None,None,0,0"
        for name,key,value in [
            ("Triggers","F1EE0301","Neutral,<none>,Mix,0,1,1,1,0"),
            ("Events","F1EE0301","1,13,0,0"),
            ("Actions","F1EE0301","1,14,0,4475,0,0,0,0,A"),
            ("Tags","F1EE0302","0,Mix,F1EE0301")]:
            if key in m[name]:
                raise ValueError("duplicate trigger")
            m[name][key]=value
            synthetic=replace_section(synthetic,name,m[name])
    return replace_section(synthetic,"Structures",b)


def choose(v,case):
    acts=v["actions"]
    bases={u["type"] for u in v["buildings"]}
    if v["frame"]==0:
        return next((a for a in acts if a["kind"]=="deploy"),None)
    if case!="yuri":
        if v["frame"]==64:
            return next((a for a in acts if a["kind"]=="harvest"),None)
        return None
    code="YAPOWR" if "YAPOWR" not in bases else "YAREFN"
    if code in bases:
        return None
    x,y=(51,81) if code=="YAPOWR" else (58,85)
    a=min((a for a in acts if a["kind"]=="place" and a.get("type")==code),
          key=lambda a:(a["x"]-x)**2+(a["y"]-y)**2,default=None)
    if a is not None or v.get("production"):
        return a
    return next((a for a in acts if a["kind"]=="produce" and a.get("type")==code),None)


def seat(path,case):
    if sys.stdin.readline(16).strip()!="BOOT":
        raise ValueError("missing BOOT")
    print('{"type":"ready","protocolVersion":2}',flush=True)
    with path.open("x",encoding="utf8") as f:
        while line:=sys.stdin.readline(1048578):
            if not line.endswith("\n"):
                raise ValueError("truncated view")
            v=json.loads(line)
            action=None
            if case!="idle":
                action=choose(v,case)
                row=dict(f=v["frame"],money=v["economy"]["credits"],
                         power=v["economy"]["powerOutput"]-v["economy"]["powerDrain"],
                         dock=[[b["id"],b["x"],b["y"],b["health"],b["type"]] for b in v["buildings"]
                               if b["type"] in (*REFS,"YAREFN")],
                         trucks=[[u["id"],u["x"],u["y"],u.get("cargo"),u["type"]] for u in v["units"]
                                 if u["type"] in (*MINERS,"SLAV","SMIN")],
                         sent=[action["id"]] if action else [])
                f.write(json.dumps(row,separators=(",",":"))+"\n")
                f.flush()
            print(json.dumps(dict(type="act",tick=v["tick"],
                                  actionIds=[action["id"]] if action else [])),flush=True)


def run(args,code,case):
    from atlas import load_map
    d=args.out.resolve()/code/case
    d.mkdir(parents=True,exist_ok=False)
    scenario=d/"fixture.map"
    scenario.write_bytes(intervene(load_map(args.game/"multimd.mix","PCOFDUNE.MAP"),code,case))
    def bot(name):
        return dict(kind="exe",path=sys.executable,args=["-I","-B",str(Path(__file__).resolve()),
                    "--seat",str(d/(name+".jsonl")),"--case",name])
    frames=5200 if case=="yuri" else 2112
    cfg=dict(rules="full",map=str(scenario),bots={"probe":bot(case),"control":bot("idle")},
             lineup=[dict(bot="probe",side=9 if case=="yuri" else 0,waypoint=0),
                     dict(bot="control",side=6,waypoint=1)],
             shroud=True,fogOfWar=False,crates=False,shortGame=True,mcvRedeploy=True,
             intervalFrames=16,maxFrames=frames,unitCount=0,superweapons=False,
             startingCredits=10000,scenarioSeed=42,repeats=1,trace="none",botMs=600)
    config=d/"config.json"
    config.write_text(json.dumps(cfg),encoding="utf8")
    proc=subprocess.run([str(args.judge.resolve()/"RaArena.exe"),"run","--config",str(config),
                  "--game",str(args.game.resolve()),"--vera-host",str(args.judge.resolve()/"ra-arena-vera.exe"),
                  "--out",str(d/"match"),"--allow-exe-bots"],cwd=ROOT,timeout=360,check=False,
                  stdout=subprocess.DEVNULL)
    if proc.returncode not in (0,2):
        proc.check_returncode()
    result=json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    rows=[json.loads(r) for r in (d/(case+".jsonl")).read_text(encoding="utf8").splitlines()]
    if result["faults"] or result["reason"]!="maxFrames reached" or len(rows)!=frames//16:
        raise ValueError("incomplete settlement trial")
    print(code,case,rows[-1]["dock"],[(r["f"],r["money"]-p["money"])
          for p,r in zip(rows,rows[1:]) if r["money"]>p["money"]],flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out",type=Path)
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--judge",type=Path,default=ROOT/"runtime/ares/judge-fire")
    p.add_argument("--case",choices=CASES,nargs="+",default=list(CASES[:-1]))
    p.add_argument("--seat",type=Path,help=argparse.SUPPRESS)
    args=p.parse_args()
    if args.seat:
        return seat(args.seat,args.case[0])
    if not args.out or "idle" in args.case:
        p.error("provide fresh --out and a non-idle case")
    for case in args.case:
        for code in (("SLAV",) if case=="yuri" else MINERS):
            run(args,code,case)


if __name__=="__main__":
    main()
