"""Reproduce public-seat cash recovery experiments. See LIQUIDITY.md."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[5]
CASES = ("wait", "hold", "cancel", "cancel-sell", "sell", "pause-sell", "active", "ready",
         "dispatch", "resume-sell", "last", "queued", "switch")


def stage(progress):
    if not 0 <= progress <= 100:
        raise ValueError("invalid percentage")
    n=(54*progress+99)//100
    if n*100//54 != progress:
        raise ValueError("not a public production percentage")
    return n


def balance(price, n):
    if price < 0 or not 0 <= n <= 54:
        raise ValueError("invalid cost or stage")
    for p in range(min(53,n)):
        price -= price//(53-p)
    return price


def estimate(price, current, progress, queued=0):
    """Ordinary original order, with current price supplied independently."""
    if current<0 or queued<0:
        raise ValueError("invalid current price or queue depth")
    p=stage(progress)
    debt=balance(price,p)
    return dict(cancel=0 if queued else current-debt,
                due=debt//max(1,53-p),remaining=debt)


def liquidity_gap(cash, remaining, cancelled=0, sale=0, other_due=0):
    """Separate booked cash from a hypothetical successful rescue."""
    if min(cash,remaining,sale,other_due)<0:
        raise ValueError("only the repricing delta may be negative")
    now=cash-other_due-remaining
    return dict(now=now,after_cancel=now+cancelled,after_sale=now+cancelled+sale)


def audit(rows):
    """Reconcile all wallets for this isolated single-lane map, without commands.

    Fixed prices, no other losses, no parallel costs, no capacity overflow,
    no credit multipliers, and only ordinary ore. Not for arbitrary matches.
    """
    prices={"GATECH":2000,"GAREFN":2000,"MTNK":700}
    def count(r,k):
        return sum(b[0]==k for b in r["b"])
    if not rows or [r["f"] for r in rows]!=list(range(0,16*len(rows),16)):
        raise ValueError("irregular observations")
    initial=rows[0]["cash"]
    ref=weap=discharged=0
    first_loss=None
    mismatches=[]
    available=rows[0]
    for r in rows:
        new=count(r,"GAREFN")
        if ref and not new and first_loss is None:
            first_loss=r["f"]
        ref=max(ref,new)
        weap=max(weap,count(r,"GAWEAP"))
        old_cargo=sum(u[2] for u in available["m"])
        discharged+=max(0,old_cargo-sum(u[2] for u in r["m"]))
        paid=sum(prices[q["type"]]-balance(prices[q["type"]],stage(q["progress"]))
                 for q in r["q"] if q["state"]!="queued")
        expected=initial+(300-2000*new if first_loss is not None else 0)
        expected+=1000*(weap-count(r,"GAWEAP"))+25*discharged-paid
        if expected!=r["cash"]:
            mismatches.append((r["f"],expected,r["cash"]))
        available=r
    return dict(source_rows=len(rows),lost=first_loss,discharged=discharged,
                mismatch_count=len(mismatches),examples=mismatches[:3])


def fixture(data, damaged, sole=False):
    from atlas import parse
    sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"verification"))
    from fixtures import replace_section
    m=parse(data.decode("latin1").encode())[0]
    if m["Waypoints"].get("0")!="81056" or m.get("Units"):
        raise ValueError("unexpected layout")
    data=re.sub(rb"(?ims)^\[Digest\][^\n]*\n.*?(?=^\[|\Z)",b"",data)
    entries=[("GAPOWR",49,81),("GAAIRC",46,83),("GAWEAP",50,86),("GAWEAP",62,82),("GAREFN",58,85)]
    parts={k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags")}
    start=max(map(int,parts["Structures"]))
    for i,(code,x,y) in enumerate(entries,1):
        if sole and code=="GAWEAP" and x==50:
            continue
        tag=f"F1EE{i:02X}02"
        event=f"F1EE{i:02X}01"
        health=64 if code=="GAWEAP" and x==62 and damaged else 256
        parts["Structures"][str(start+i)]=f"Neutral,{code},{health},{x},{y},0,{tag},0,0,1,0,0,None,None,None,0,0"
        for section,identifier,value in [
            ("Triggers",event,f"Neutral,<none>,Cash{i},0,1,1,1,0"),
            ("Events",event,"1,13,0,0"),
            ("Actions",event,"1,14,0,4475,0,0,0,0,A"),
            ("Tags",tag,f"0,Cash{i},{event}"),
        ]:
            if identifier in parts[section]:
                raise ValueError("occupied trigger")
            parts[section][identifier]=value
    parts["Units"]={0:"<human player>,CMIN,256,61,89,0,Guard,None,0,-1,0,-1,1,1"}
    for section,content in parts.items():
        data=replace_section(data,section,content)
    return data


def choose(v,case,s):
    f=v["frame"]
    money=v["economy"]["credits"]
    units=v["units"]
    buildings=v["buildings"]
    actions=v["actions"]
    miners=[u for u in units if u["type"]=="CMIN"]
    if miners:
        s.setdefault("original",miners[0]["id"])
    miner=next((u for u in miners if u["id"]==s.get("original")),{})
    cargo=miner.get("cargo",0)
    q=next((a for a in v.get("production",[]) if a["category"]=="building"),None)
    def offer(kind,code):
        return next((a for a in actions if a["kind"]==kind and a.get("type")==code),None)
    def sell(code):
        ids={u["id"] for u in buildings if u["type"]==code and (code!="GAWEAP" or u["x"]>=60)}
        return next((a for a in actions if a["kind"]=="sell" and a.get("unit") in ids),None)
    yard=any(u["type"]=="GACNST" for u in buildings)
    ref=any(u["type"]=="GAREFN" for u in buildings)
    if not yard:
        return next((a for a in actions if a["kind"]=="deploy"),None)
    if "lost" not in s:
        if not ref:
            if "sold" in s:
                s["lost"]=f
            return None
        if "sold" in s:
            return None
        if cargo>=18 and (a:=sell("GAREFN")):
            s["sold"]=f
            return a
        if not cargo and f%320==64:
            return next((a for a in actions if a["kind"]=="harvest" and a.get("unit")==miner.get("id")),None)
        return None
    if ref:
        if case=="dispatch" and "entered" not in s and cargo==20 and len(miners)==2:
            receiver=next(u for u in buildings if u["type"]=="GAREFN")
            if ("enter" in miner.get("capabilities",[]) and receiver.get("health")==100
                    and f-s.setdefault("online",f)>=32
                    and all(u.get("cargo")==0 for u in miners if u["id"]!=miner["id"])):
                s["entered"]=f
                return dict(kind="enter",unit=miner["id"],target=receiver["id"],
                            id=f"r:{v['tick']}:enter:{miner['id']}:{receiver['id']}")
        if cargo:
            ids={u["id"] for u in buildings if u["type"]=="GAREFN"}
            return next((a for a in actions if a["kind"]=="enter" and
                         a.get("unit")==miner.get("id") and a.get("target") in ids),None)
        return None
    if case=="queued":
        if "started" not in s:
            if a:=offer("produce","MTNK"):
                s["started"]=f
                return a
        elif "queued" not in s:
            if a:=offer("produce","MTNK"):
                s["queued"]=f
                return a
        elif f-s["queued"]>=112:
            return offer("cancel","MTNK")
        return None
    if not q:
        if case=="last" and "factory" in s:
            return offer("produce","GAREFN")
        return offer("produce","GAREFN" if "cancel" in s or case in ("sell","pause-sell","resume-sell") else "GATECH")
    code=q["type"]
    if code=="GAREFN" and q["state"]=="ready":
        return min((a for a in actions if a["kind"]=="place" and a.get("type")==code),
                   key=lambda a:(a["x"]-58)**2+(a["y"]-85)**2,default=None)
    if case in ("active","switch") and code=="GATECH" and q["progress"]>=37:
        if a:=offer("cancel",code):
            s["cancel"]=f
            return a
    if q["state"]=="ready" and case=="ready":
        if a:=offer("cancel",code):
            s["cancel"]=f
            return a
    if money < 38:
        s.setdefault("low",f)
    if f-s.get("low",f)<128:
        return None
    if case in ("hold","pause-sell","resume-sell") and "held" not in s:
        if a:=offer("hold",code):
            s["held"]=f
            return a
    if case in ("hold","pause-sell","resume-sell") and "held" in s and "resumed" not in s:
        if f-s["held"]>=224 and (a:=offer("resume",code)):
            s["resumed"]=f
            return a
    if case=="resume-sell" and "resumed" not in s:
        return None
    if code=="GATECH" and case in ("cancel","cancel-sell","dispatch","partial-sell") and "cancel" not in s:
        if a:=offer("cancel",code):
            s["cancel"]=f
            return a
    if case in ("cancel-sell","sell","pause-sell","dispatch","resume-sell","last","switch") and "factory" not in s:
        if a:=sell("GAWEAP"):
            s["factory"]=f
            return a
    return None


def prelude(handoff):
    if handoff != 1648:
        raise ValueError("fixture prelude only verified at frame 1648")
    return "1648,0:deploy,64:harvest,736:sell:GAREFN,816:produce:GATECH"


def verify_handoff(records,frames):
    if [r["frame"] for r in records]!=list(range(1648,frames,16)):
        raise ValueError("missing transition or irregular Ares diagnostics")
    ledger=records[0]["ledger"]
    owned=[x[0] for x in ledger["assets"]]
    if (ledger["balance"]!=0 or owned.count("GAWEAP")!=2 or "GAREFN" in owned
            or ledger["queues"]!=[["building","GATECH",64,"paused",0]]
            or not any(x[0]=="CMIN" and x[4]==20 for x in ledger["harvest"])):
        raise ValueError("unexpected state at autonomous handoff")
    def first(test):
        return next((r["frame"] for r in records if test(r["ledger"])),None)
    return dict(samples=len(records),
                refinery=first(lambda x:any(a[0]=="GAREFN" for a in x["assets"])),
                fewer_factories=first(lambda x:sum(a[0]=="GAWEAP" for a in x["assets"])<2),
                final=records[-1]["ledger"]["balance"])


def seat(path,case):
    if sys.stdin.readline(16).strip()!="BOOT":
        raise ValueError("missing BOOT")
    print('{"type":"ready","protocolVersion":2}',flush=True)
    state={}
    with path.open("x",encoding="utf8") as log:
        while line:=sys.stdin.readline(1048578):
            if not line.endswith("\n"):
                raise ValueError("truncated view")
            v=json.loads(line)
            if case!="idle" and v["frame"]==1648:
                with (path.parent/"handoff-view.json").open("x",encoding="utf8") as view:
                    view.write(line)
            a=choose(v,case,state) if case!="idle" else None
            reply=dict(type="act",tick=v["tick"],actionIds=[a["id"]] if a else [])
            if case!="idle":
                row=dict(f=v["frame"],cash=v["economy"]["credits"],q=v.get("production",[]),
                         b=[[u["type"],u["x"],u["y"],u["health"]] for u in v["buildings"]],
                         m=[[u["x"],u["y"],u.get("cargo"),u["id"]] for u in v["units"] if u["type"]=="CMIN"],
                         options=[[x["kind"],x.get("type")] for x in v["actions"] if x["kind"] in
                                  ("cancel","hold","resume") or x.get("type") in ("GATECH","GAREFN") and x["kind"]=="produce"],
                         action=a)
                log.write(json.dumps(row)+"\n")
                log.flush()
            print(json.dumps(reply),flush=True)


def summarize(rows):
    def first(test):
        return next((r["f"] for r in rows if test(r)),None)
    def has(r,code):
        return any(u[0]==code for u in r["b"])
    departed=first(lambda r:r["f"]>160 and not has(r,"GAREFN"))
    return dict(orders=[[r["f"],r["cash"],r["action"]["kind"],r["action"].get("type")]
                        for r in rows if r["action"]][:14],
                lost=departed,restored=first(lambda r:departed and r["f"]>departed and has(r,"GAREFN")),
                maxCargo=max((m[2] or 0 for r in rows for m in r["m"]),default=0),
                final=rows[-1]["cash"],last=rows[-1]["q"])


def run(args,case):
    from atlas import load_map
    d=args.out.resolve()/case
    d.mkdir(parents=True,exist_ok=False)
    data=load_map(args.game/"multimd.mix","PCOFDUNE.MAP")
    scenario=d/"fixture.map"
    scenario.write_bytes(fixture(data,args.damaged,case=="last"))
    if args.bot:
        rules=ROOT/"ini/rulesmd.ini"
        art=ROOT/"ini/artmd.ini"
        # The first policy view has a deployed yard. No MCV remains to
        # authenticate atlas starts. Keep this test on public geography.
        command=[str(args.bot.resolve()),
                 "--metrics",str(d/"ares.tsv"),"--planner","asymmetric","--style","balanced",
                 "--nodes","96","--free","4","--short-game","--redeploy",
                 "--rules",str(rules),"--art",str(art),"--diagnostics",str(d/"ares.jsonl"),
                 "--record-economy","--prelude",prelude(args.handoff)]
        if args.ablate:
            command.extend(["--ablate",args.ablate])
        (d/"handoff.json").write_text(json.dumps(dict(frame=args.handoff,argv=command,
                 sha256=hashlib.sha256(args.bot.read_bytes()).hexdigest())),encoding="utf8")
    def bot(name):
        if args.bot and name!="idle":
            return dict(kind="exe",path=command[0],args=command[1:])
        return dict(kind="exe",path=sys.executable,args=["-I","-B",str(Path(__file__).resolve()),
                    "--seat",str(d/(name+".jsonl")),"--case",name])
    cfg=dict(rules="full",map=str(scenario),bots={"probe":bot(case),"control":bot("idle")},
             lineup=[dict(bot="probe",side=0,waypoint=0),dict(bot="control",side=6,waypoint=1)],
             shroud=True,fogOfWar=False,crates=False,shortGame=True,mcvRedeploy=True,
             intervalFrames=16,maxFrames=args.frames,unitCount=0,superweapons=False,
             startingCredits=args.credits,scenarioSeed=42,repeats=1,trace="none",botMs=600)
    if args.bot:
        cfg.update(trace="own",traceBot="probe")
    config=d/"config.json"
    config.write_text(json.dumps(cfg),encoding="utf8")
    proc=subprocess.run([str(args.judge.resolve()/"RaArena.exe"),"run","--config",str(config),
                  "--game",str(args.game.resolve()),"--vera-host",str(args.judge.resolve()/"ra-arena-vera.exe"),
                  "--out",str(d/"match"),"--allow-exe-bots"],cwd=ROOT,timeout=360,check=False)
    if proc.returncode not in (0,2):
        proc.check_returncode()
    result=json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    if result["faults"] or result["reason"]!="maxFrames reached":
        raise ValueError("incomplete match")
    if args.bot:
        with (d/"ares.jsonl").open(encoding="utf8") as log:
            rows=[{"frame":r["frame"],"ledger":r["ledger"]} for r in map(json.loads,log)]
        print(case,json.dumps(verify_handoff(rows,args.frames)),"commands",result["ordersByKind"][0])
        return
    rows=[json.loads(r) for r in (d/(case+".jsonl")).read_text(encoding="utf8").splitlines()]
    if [r["f"] for r in rows]!=list(range(0,args.frames,16)):
        raise ValueError("missing sample")
    print(case,json.dumps(dict(**summarize(rows),accounting=audit(rows))),flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--judge",type=Path,default=ROOT/"runtime/ares/judge-fire")
    p.add_argument("--frames",type=int,default=4608)
    p.add_argument("--credits",type=int,default=1016)
    p.add_argument("--damaged",action="store_true")
    p.add_argument("--bot",type=Path)
    p.add_argument("--handoff",type=int)
    p.add_argument("--ablate",choices=["recovery"])
    p.add_argument("--out",type=Path)
    p.add_argument("--audit",type=Path,nargs="+",help="experiment directories containing one case each")
    p.add_argument("--case",choices=(*CASES,"idle"),nargs="+")
    p.add_argument("--seat",type=Path,help=argparse.SUPPRESS)
    args=p.parse_args()
    if args.seat:
        return seat(args.seat,args.case[0])
    if args.audit:
        errors=total=0
        for folder in args.audit:
            rows=[json.loads(line) for line in (folder/(folder.name+".jsonl")).read_text(encoding="utf8").splitlines()]
            check=audit(rows)
            total+=check["source_rows"]
            errors+=check["mismatch_count"]
            print(folder,json.dumps(check))
        print("total",total,"mismatches",errors)
        if errors:
            raise SystemExit(1)
        return
    if args.bot or args.handoff is not None or args.ablate:
        if (not args.bot or not args.bot.is_file() or args.handoff is None or args.handoff%16
                or not 0<=args.handoff<args.frames or args.case!=["dispatch"] or args.handoff!=1648):
            p.error("use --case dispatch with --bot and --handoff 1648")
    if not args.out or args.frames<=0 or args.frames%16:
        p.error("need --out and positive frames in multiples of 16")
    for case in args.case or CASES:
        run(args,case)


if __name__=="__main__":
    main()
