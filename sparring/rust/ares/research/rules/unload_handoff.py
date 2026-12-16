"""Run serial, no-trace first-load interventions on stock PCOFDUNE."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[5]
SHA="26F14B31B67451FFD4AC3E70076B8B9754EB562DB124E4332EA8BC83CABDADA6"
SETUP={"CMIN":(0,2176,2880,"GAPOWR",528,"GAREFN",1792,20),
       "HARV":(5,1968,3712,"NAPOWR",368,"NAREFN",1632,40)}


def prelude(code):
    _,handoff,_,power,start,ref,end,_=SETUP[code]
    return (f"{handoff},0:deploy,32:produce:{power},{start}:place:{power},"
            f"{start+16}:produce:{ref},{end}:place:{ref}")


def run(args,code,mode):
    from atlas import load_map
    d=args.out.resolve()/code/mode
    d.mkdir(parents=True,exist_ok=False)
    scenario=d/"fixture.map"
    scenario.write_bytes(load_map(args.game/"multimd.mix","PCOFDUNE.MAP"))
    side,_,frames,*_=SETUP[code]
    cmd=["--metrics",str(d/"ares.tsv"),"--planner","asymmetric","--style","balanced",
         "--nodes","96","--free","4","--short-game","--redeploy",
         "--rules",str(ROOT/"ini/rulesmd.ini"),"--art",str(ROOT/"ini/artmd.ini"),
         "--diagnostics",str(d/"ares.jsonl"),"--record-economy","--prelude",prelude(code)]
    if mode=="off":
        cmd.extend(["--ablate","unload"])
    probe=dict(kind="exe",path=str(args.bot.resolve()),args=cmd)
    idle=dict(kind="exe",path=sys.executable,args=["-I","-B",str(Path(__file__).resolve()),
              "--idle"])
    cfg=dict(rules="full",map=str(scenario),bots={"probe":probe,"control":idle},
             lineup=[dict(bot="probe",side=side,waypoint=0),dict(bot="control",side=6,waypoint=1)],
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
    print(code,mode,result["reason"],result["ordersByKind"][0],result["faults"],flush=True)
    if result["faults"] or result["reason"]!="maxFrames reached":
        raise ValueError("incomplete handoff trial")


def check(code,mode,rows,result,ticks):
    """Judge receipt, public cargo transition and exact command timing."""
    _,start,end,_,_,ref,_,cap=SETUP[code]
    if (result["faults"] or result["reason"]!="maxFrames reached"
            or result["frames"][0]!=end or len(ticks)!=end
            or [r["frame"] for r in rows]!=list(range(start,end,16))):
        raise ValueError("incomplete trial")
    if not rows[0]["ledger"]["harvest"] or rows[0]["ledger"]["harvest"][0][4]!=1:
        raise ValueError("handoff must occur at one bale")
    full=empty=None
    dock=None
    for r in rows:
        miners=r["ledger"]["harvest"]
        refs=[b for b in r["ledger"]["assets"] if b[0] in ("GAREFN","NAREFN")]
        if (len(miners)!=1 or miners[0][0]!=code or len(refs)!=1 or refs[0][0]!=ref
                or dock is not None and refs[0][1:3]!=dock):
            raise ValueError("not a stable single route")
        dock=refs[0][1:3]
        x,y,_,cargo=miners[0][1:5]
        if full is None and cargo==cap:
            full=r["frame"]
        if full is not None and cargo==0:
            empty=r["frame"]
            if (x,y)!=(dock[0]+3,dock[1]+1):
                raise ValueError("cargo vanished outside dock")
            break
        if not 0<cargo<=cap or full is not None and cargo!=cap:
            raise ValueError("partial settlement")
    if full is None or empty is None or full-start<208:
        raise ValueError("missing full return or insufficient history")
    expected=[full] if mode=="on" else []
    def events(name):
        return [r["frame"] for r in rows if name in r["skills"]]
    if events("miner_first_full")!=expected or events("miner_emptied")!=[empty]:
        raise ValueError("missing or repeated event")
    entered=[c["execute_tick"] for t in ticks for c in t["commands"]
             if c["owner"]==0 and c["payload"].get("MegaMission",{}).get("mission")=="Enter"]
    if entered!=[f+1 for f in expected] or result["ordersByKind"][0].get("enter",0)!=len(expected):
        raise ValueError("no matching judge receipt")
    return dict(handoff=start,full=full,enter=entered,empty=empty,dock=dock)


def compare(on,off,a,b,first_difference):
    if (a["full"]!=b["full"] or a["dock"]!=b["dock"] or first_difference!=a["full"]+1
            or len(on)!=len(off) or a["empty"]>=b["empty"]):
        raise ValueError("not a matched earlier delivery")
    cash=[]
    expected=25*on[(a["full"]-a["handoff"])//16]["ledger"]["harvest"][0][4]
    for x,y in zip(on,off):
        f=x["frame"]
        if f>b["empty"]:
            break
        diff=x["ledger"]["balance"]-y["ledger"]["balance"]
        if (f!=y["frame"] or x["ledger"]["queues"]!=y["ledger"]["queues"]
                or diff!=(expected if a["empty"]<=f<b["empty"] else 0)):
            raise ValueError("cash or production confound")
        if f in (a["empty"],b["empty"]):
            cash.append([f,x["ledger"]["balance"],y["ledger"]["balance"]])
    if len(cash)!=2:
        raise ValueError("missing wallet samples")
    return dict(on=a,off=b,advance=b["empty"]-a["empty"],balances=cash)


def audit(out,code):
    evidence=[]
    for mode in ("on","off"):
        d=out/code/mode
        rows=list(map(json.loads,(d/"ares.jsonl").read_text(encoding="utf8").splitlines()))
        def read(name):
            return json.loads((d/"match"/name).read_text(encoding="utf-8-sig"))
        ticks=read("replays/round-1.json")["ticks"]
        evidence.append((rows,check(code,mode,rows,read("results.jsonl"),ticks),ticks))
    (on,a,ta),(off,b,tb)=evidence
    first=next((i for i,(x,y) in enumerate(zip(ta,tb),1) if x!=y),None)
    def common(ticks):
        return [c for t in ticks[:b["empty"]] for c in t["commands"]
                if c["owner"]==0 and c["payload"].get("MegaMission",{}).get("mission")!="Enter"]
    if common(ta)!=common(tb):
        raise ValueError("other orders differed before control settlement")
    return compare(on,off,a,b,first)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out",type=Path)
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--judge",type=Path,default=ROOT/"runtime/ares/judge-fire")
    p.add_argument("--bot",type=Path,default=ROOT/"runtime/ares/ares-restore-c.exe")
    p.add_argument("--code",choices=SETUP,nargs="+",default=list(SETUP))
    p.add_argument("--mode",choices=["on","off"],nargs="+",default=["on","off"])
    p.add_argument("--idle",action="store_true",help=argparse.SUPPRESS)
    p.add_argument("--audit",action="store_true",help="verify existing pairs only")
    args=p.parse_args()
    if args.idle:
        if sys.stdin.readline(16).strip()!="BOOT":
            raise ValueError("missing BOOT")
        print('{"type":"ready","protocolVersion":2}',flush=True)
        while line:=sys.stdin.readline(1048578):
            print(json.dumps(dict(type="act",tick=json.loads(line)["tick"],actionIds=[])),flush=True)
        return
    if not args.out or (not args.audit and hashlib.sha256(args.bot.read_bytes()).hexdigest().upper()!=SHA):
        p.error("provide --out and the original restore-c fixture build")
    for code in args.code:
        if not args.audit:
            for mode in args.mode:
                run(args,code,mode)
        if args.audit or set(args.mode)=={"on","off"}:
            print(code,json.dumps(audit(args.out,code)),flush=True)


if __name__=="__main__":
    main()
