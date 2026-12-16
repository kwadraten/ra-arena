"""One-seat docking experiments on synthetic PCOFDUNE copies. See UNLOAD.md."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[5]
CASES=("auto","partial","low","full","repeat","stop","resume","lost","pair","stagger",
       "busy","released","far","blocked","reroute","harvest","new","restore",
       "natural","manual","live","live-full","live-partial","tree","alternate")
TRUCKS={"CMIN":("GAREFN",20),"HARV":("NAREFN",40)}
MULTI=("pair","stagger","busy","released")
REBUILD=("new","restore","harvest")


def fixture(data,code,case):
    from atlas import parse
    from liquidity import fixture as setup
    m=parse(data.decode("latin1").encode())[0]
    if m["Waypoints"].get("0")!="81056" or m.get("Units"):
        raise ValueError("unexpected map")
    if case.startswith("live"):
        return data
    if case in REBUILD:
        if code!="CMIN":
            raise ValueError("use CMIN for the Allied rescue control")
        return setup(data,False)
    sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"verification"))
    from fixtures import replace_section
    data=re.sub(rb"(?ims)^\[Digest\][^\n]*\n.*?(?=^\[|\Z)",b"",data)
    parts={k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags")}
    entries=[(TRUCKS[code][0],58,85)]
    if case=="far":
        entries=[(TRUCKS[code][0],46,83)]
    if case!="low":
        entries.append(("GAPOWR",49,81))
    if case=="alternate":
        entries.append((TRUCKS[code][0],46,83))
    if case in ("tree","alternate"):
        parts["Terrain"]=dict(m.get("Terrain",{}))
        if "86061" in parts["Terrain"]:
            raise ValueError("occupied pad")
        parts["Terrain"]["86061"]="TREE01"
    start=max(map(int,parts["Structures"]))
    for i,(name,x,y) in enumerate(entries,1):
        tag,event=f"F1EE{i:02X}02",f"F1EE{i:02X}01"
        parts["Structures"][str(start+i)]=f"Neutral,{name},256,{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
        for section,key,value in [
            ("Triggers",event,f"Neutral,<none>,Cash{i},0,1,1,1,0"),
            ("Events",event,"1,13,0,0"),
            ("Actions",event,"1,14,0,4475,0,0,0,0,A"),
            ("Tags",tag,f"0,Cash{i},{event}"),
        ]:
            if key in parts[section]:
                raise ValueError("occupied trigger")
            parts[section][key]=value
    pts=[(61,89)]
    if case in MULTI:
        pts.append((63,89))
    parts["Units"]={str(i):f"<human player>,{code},256,{x},{y},0,Guard,None,0,-1,0,-1,1,1"
                    for i,(x,y) in enumerate(pts)}
    if case in ("blocked","reroute"):
        # Map-authored parked unit. Verify its actual position in views.
        parts["Units"]["1"]="<human player>,MTNK,256,61,86,0,Guard,None,0,-1,0,-1,1,1"
    for section,content in parts.items():
        data=replace_section(data,section,content)
    return data


def command(v,u,kind,dest=None):
    if kind not in u.get("capabilities",[]):
        return None
    if kind=="enter" and (not dest or dest["type"]!=TRUCKS[u["type"]][0]):
        return None
    token=f"r:{v['tick']}:{kind}:{u['id']}"
    return token if not dest else token+":"+dest["id"]


def choose(v,case,code,delay,s):
    f=v["frame"]
    ref,limit=TRUCKS[code]
    t=next((b for b in v["buildings"] if b["type"]==ref and (case!="alternate" or b["x"]==58)),None)
    if case.startswith("live") and t is None:
        a=v["actions"]
        power="GAPOWR" if code=="CMIN" else "NAPOWR"
        ready={o["type"] for o in v["buildings"]}
        desired=ref if power in ready else power
        if not ready:
            offer=next((o for o in a if o["kind"]=="deploy"),None)
        else:
            x,y=(58,85) if desired==ref else (51,81)
            offer=min((o for o in a if o["kind"]=="place" and o.get("type")==desired),
                      key=lambda o:(o["x"]-x)**2+(o["y"]-y)**2,default=None)
            if not offer and not v.get("production"):
                offer=next((o for o in a if o["kind"]=="produce" and o.get("type")==desired),None)
        return [offer["id"]] if offer else []
    miners=[u for u in v["units"] if u["type"]==code]
    n=2 if case in MULTI else 1
    if len(miners)<n:
        return []
    s.setdefault("ids",[u["id"] for u in miners[:n]])
    miners=[u for i in s["ids"] for u in miners if i==u["id"]]
    if len(miners)<n:
        return []
    a=v["actions"]
    def take(order):
        return [order["id"]] if order else []
    def enter(u):
        token=command(v,u,"enter",t)
        return [token] if token else []
    def gather(u):
        return next((x for x in a if x["kind"]=="harvest" and x.get("unit")==u["id"]),None)
    one=miners[0]
    if case.startswith("live"):
        threshold=5 if case=="live-partial" else limit
        if case!="live" and one.get("cargo",0)>=threshold and f-s.setdefault("cargo",f)==delay:
            return enter(one)
        return []
    if case in REBUILD:
        from liquidity import choose as setup
        if not ("lost" in s and t):
            return take(setup(v,"cancel-sell",s))
        first=s.setdefault("back",f)
        if case=="restore":
            return []
        if f==first+delay:
            if case=="harvest":
                return take(gather(one))
            return enter(one)
        return []
    if f==0:
        return take(next((o for o in a if o["kind"]=="deploy"),None))
    if not t:
        return []
    if f==64:
        return [o["id"] for u in miners if (o:=gather(u))]
    if case=="auto":
        return []
    if case in ("natural","manual"):
        if one.get("cargo")==limit:
            age=f-s.setdefault("full",f)
            if age==delay or case=="manual" and age>delay and age<=delay+256:
                return enter(one)
        return []
    if "start" not in s and min(u.get("cargo",0) for u in miners)>=(limit if case=="full" else 5):
        s["start"]=f
    if "start" not in s:
        return []
    age=f-s["start"]
    if age==0:
        if case=="pair":
            return [token for u in miners for token in enter(u)]
        if case in ("stop","resume"):
            return [command(v,one,"stop")] if "stop" in one.get("capabilities",[]) else []
        return enter(one)
    if case=="repeat" and age<=256 and one.get("cargo"):
        return enter(one)
    if case=="resume" and age==delay:
        return enter(one)
    if case=="lost" and age==16:
        return take(next((o for o in a if o["kind"]=="sell" and o.get("unit")==t["id"]),None))
    if case=="stagger" and age==delay:
        return enter(miners[1])
    if case in ("busy","released") and "follow" not in s:
        dx=abs(one["x"]-t["x"])
        dy=abs(one["y"]-t["y"])
        if (case=="busy" and dx<=3 and dy<=2 and one.get("cargo")) or (
                case=="released" and not one.get("cargo") and f-s.setdefault("empty",f)>=delay):
            s["follow"]=f
            return enter(miners[1])
    if case=="reroute" and age==delay:
        ids={u["id"] for u in v["units"] if u["type"]=="MTNK"}
        return take(next((o for o in a if o["kind"]=="move" and o.get("unit") in ids and o["x"]>=64),None))
    if case=="alternate" and age==delay and one.get("cargo"):
        other=next((b for b in v["buildings"] if b["type"]==ref and b["x"]==46),None)
        token=command(v,one,"enter",other)
        return [token] if token else []
    return []


def seat(path,code,case,delay):
    if sys.stdin.readline(16).strip()!="BOOT":
        raise ValueError("missing BOOT")
    print('{"type":"ready","protocolVersion":2}',flush=True)
    state={}
    with path.open("x",encoding="utf8") as log:
        while line:=sys.stdin.readline(1048578):
            if not line.endswith("\n"):
                raise ValueError("short observation")
            v=json.loads(line)
            ids=choose(v,case,code,delay,state) if case!="idle" else []
            if case!="idle":
                row=dict(f=v["frame"],money=v["economy"]["credits"],
                         pad=next((x for x in v["terrain"] if (x["x"],x["y"])==(61,86)),None),
                         power=v["economy"]["powerOutput"]-v["economy"]["powerDrain"],
                         dock=[[b["id"],b["x"],b["y"],b["health"]] for b in v["buildings"]
                               if b["type"]==TRUCKS[code][0]],
                         trucks=[[u["id"],u["x"],u["y"],u.get("cargo")] for u in v["units"]
                                 if u["type"]==code],
                         parked=[[u["x"],u["y"]] for u in v["units"] if u["type"]=="MTNK"],
                         sent=ids,offers=[[a["kind"],a.get("x"),a.get("y")] for a in v["actions"] if a["id"] in ids])
                log.write(json.dumps(row,separators=(",",":"))+"\n")
                log.flush()
            print(json.dumps(dict(type="act",tick=v["tick"],actionIds=ids)),flush=True)


def summarize(rows,result):
    events=[]
    for i,r in enumerate(rows):
        if not i:
            continue
        prev=rows[i-1]
        old={t[0]:t[3] for t in prev["trucks"]}
        for who,x,y,cargo in r["trucks"]:
            if old.get(who) and not cargo:
                events.append([r["f"],who,old[who],r["money"]-prev["money"]])
    return dict(reason=result["faults"],end=rows[-1]["f"],
                calls=[[r["f"],r["sent"],r["trucks"]] for r in rows if any(":enter:" in x for x in r["sent"])][:3],
                emptied=events,final=rows[-1]["trucks"])


def verify(rows,result):
    """Check regular samples and one specific possible rejection, not just process exit."""
    if not rows or [r["f"] for r in rows]!=list(range(0,len(rows)*16,16)):
        raise ValueError("irregular sample")
    if result["faults"]:
        if (result["faults"]!={"p1":"invalid_action"} or
                not any(":enter:" in o for o in rows[-1]["sent"]) or
                result["frames"][0]!=rows[-1]["f"]):
            raise ValueError("unexpected fault")
    elif result["reason"]!="maxFrames reached" or rows[-1]["f"]!=result["frames"][0]-16:
        raise ValueError("incomplete match")
    for r in rows:
        actors=set()
        for order in r["sent"]:
            if ":enter:" in order:
                prefix,tick,_,source,target=order.split(":")
                if (prefix!="r" or 16*int(tick)!=r["f"] or source in actors
                        or source not in {u[0] for u in r["trucks"]}
                        or target not in {b[0] for b in r["dock"]}):
                    raise ValueError("inconsistent public identity")
                actors.add(source)
    return summarize(rows,result)


def audit(paths):
    total=denied=0
    for parent in paths:
        cases=sorted(parent.glob("*/*/match/results.jsonl"))
        if not cases:
            raise ValueError("empty group")
        for result in cases:
            d=result.parent.parent
            rows=[json.loads(x) for x in (d/(d.name+".jsonl")).read_text(encoding="utf8").splitlines()]
            summary=verify(rows,json.loads(result.read_text(encoding="utf-8-sig")))
            total+=1
            denied+=int(bool(summary["reason"]))
            print(parent.name,d.parent.name,d.name,summary["reason"],summary["emptied"][:2])
    print("matches",total,"invalid_action",denied)


def run(args,case):
    from atlas import load_map
    d=args.out.resolve()/args.code/case
    d.mkdir(parents=True,exist_ok=False)
    scenario=d/"fixture.map"
    scenario.write_bytes(fixture(load_map(args.game/"multimd.mix","PCOFDUNE.MAP"),args.code,case))
    def bot(name):
        return dict(kind="exe",path=sys.executable,args=["-I","-B",str(Path(__file__).resolve()),
                    "--seat",str(d/(name+".jsonl")),"--case",name,"--code",args.code,"--delay",str(args.delay)])
    frames=args.frames or (3856 if case in REBUILD or case.startswith("live") else 1552)
    side=5 if case.startswith("live") and args.code=="HARV" else 0
    cfg=dict(rules="full",map=str(scenario),bots={"probe":bot(case),"control":bot("idle")},
             lineup=[dict(bot="probe",side=side,waypoint=0),dict(bot="control",side=6,waypoint=1)],
             shroud=True,fogOfWar=False,crates=False,shortGame=True,mcvRedeploy=True,
             intervalFrames=16,maxFrames=frames,unitCount=0,superweapons=False,
             startingCredits=10000 if case.startswith("live") else 1016,
             scenarioSeed=42,repeats=1,trace="none",botMs=600)
    config=d/"config.json"
    config.write_text(json.dumps(cfg),encoding="utf8")
    proc=subprocess.run([str(args.judge.resolve()/"RaArena.exe"),"run","--config",str(config),
                  "--game",str(args.game.resolve()),"--vera-host",str(args.judge.resolve()/"ra-arena-vera.exe"),
                  "--out",str(d/"match"),"--allow-exe-bots"],cwd=ROOT,timeout=300,check=False,
                  stdout=subprocess.DEVNULL)
    if proc.returncode not in (0,2):
        proc.check_returncode()
    result=json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    rows=[json.loads(r) for r in (d/(case+".jsonl")).read_text(encoding="utf8").splitlines()]
    print(args.code,case,json.dumps(verify(rows,result)),flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--judge",type=Path,default=ROOT/"runtime/ares/judge-fire")
    p.add_argument("--out",type=Path)
    p.add_argument("--frames",type=int)
    p.add_argument("--case",choices=(*CASES,"idle"),nargs="+")
    p.add_argument("--code",choices=TRUCKS)
    p.add_argument("--audit",type=Path,nargs="+")
    p.add_argument("--delay",type=int,default=16)
    p.add_argument("--seat",type=Path,help=argparse.SUPPRESS)
    args=p.parse_args()
    if args.audit:
        return audit(args.audit)
    if args.seat:
        sys.path.insert(0,str(Path(__file__).resolve().parent))
        return seat(args.seat,args.code,args.case[0],args.delay)
    if not args.case or "idle" in args.case or not args.code or not args.out or args.delay<0 or args.delay%16 or args.frames is not None and (
            args.frames<96 or args.frames%16):
        p.error("provide --out and whole samples")
    for case in args.case:
        run(args,case)


if __name__=="__main__":
    main()
