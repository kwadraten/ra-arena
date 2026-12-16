"""Isolated RA Arena seat. Synthetic terrain using a user's local map. See CLEARANCE.md."""
import argparse
import base64
import json
from pathlib import Path
import re
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[5]
# A synthetic control site. Even at this coordinate require *both* this frame's
# public terrain and the corresponding public candidate before sending orders.
SITE = (59, 81)
CASES = ("wait", "fv", "mtank", "harvest", "fv-chain", "mtank-chain")
EXTRAS = {"rhino":"HTNK", "apoc":"APOC", "lasher":"LTNK", "prism":"SREF",
          "mirage":"MGTK", "miner":"HARV", "cmine":"CMIN", "once":"MTNK", "early":"MTNK",
          "no-crater":"MTNK", "gekko":"YTNK", "depart":"MTNK", "cancel":"MTNK",
          "late":"MTNK"}
EXTRAS.update({"stop":"MTNK","guard":"MTNK","halt-rhino":"HTNK","halt-apoc":"APOC",
               "halt-lasher":"LTNK","destroyer":"TNKD","robot":"ROBO",
               "chrono":"CLEG","howitzer":"HOWI","miner-fire":"HARV"})


def unit_type(case):
    if case in EXTRAS:
        return EXTRAS[case]
    return "CMIN" if case=="harvest" else "MTNK" if case.startswith("mtank") else "FV"


def pack(grid):
    """Literal + repeat only LCW encoder for authored overlay interventions."""
    chunks = bytearray()
    for off in range(0, len(grid), 8192):
        chunk = grid[off:off + 8192]
        buf = bytearray()
        i = 0
        while i < len(chunk):
            j = i + 1
            while j < len(chunk) and chunk[j] == chunk[i]:
                j += 1
            if j - i >= 4:
                buf.extend(struct.pack("<BHB", 254, j-i, chunk[i]))
            else:
                buf.append(128+j-i)
                buf.extend(chunk[i:j])
            i = j
        buf.append(128)
        chunks.extend(struct.pack("<HH", len(buf), len(chunk)))
        chunks.extend(buf)
    text = base64.b64encode(chunks).decode("ascii")
    return {str(i//70 + 1):text[i:i+70] for i in range(0, len(text), 70)}


def fixture(data, case, gems, density, distance=3):
    from atlas import parse, unpack
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"verification"))
    from fixtures import replace_section
    m = parse(data.decode("latin1").encode())[0]
    if (case not in (*CASES,*EXTRAS) or not 0 <= density <= 11 or m["Waypoints"].get("0") != "81056"
            or any(m.get(k) for k in ("Units", "OverlayTypes", "TIB01", "GEM01"))):
        raise ValueError("unexpected map or treatment")
    data = re.sub(rb"(?ims)^\[Digest\][^\n]*\n.*?(?=^\[|\Z)", b"", data)
    xy = SITE[0] + 512*SITE[1]
    for layer, value in (("OverlayPack",27 if gems else 102),("OverlayDataPack",density)):
        grid = unpack(m[layer])
        if layer == "OverlayPack" and grid[xy] != 255:
            raise ValueError("occupied control cell")
        grid[xy] = value
        encoded = pack(grid)
        if unpack(encoded) != grid:
            raise ValueError("overlay roundtrip")
        data = replace_section(data,layer,encoded)
    code = unit_type(case)
    if case=="chrono":
        if m.get("Infantry"):
            raise ValueError("unexpected infantry")
        data = replace_section(data,"Infantry",{0:"<human player>,CLEG,256,62,81,0,Guard,0,None,0,-1,0,1,1"})
    else:
        data = replace_section(data,"Units",{0:f"<human player>,{code},256,{SITE[0]+distance},81,0,Guard,None,0,-1,0,-1,1,1"})
    if case.endswith("-chain"):
        data = replace_section(data,"GEM01" if gems else "TIB01",{"ChainReaction":"yes"})
    if case=="no-crater":
        data = replace_section(data,"AP",{"AnimList":"XGRYSML2"})
    if case in ("cmine","miner"):
        parts = {k:dict(m.get(k,{})) for k in ("Structures","Triggers","Events","Actions","Tags")}
        building = "GAREFN" if case=="cmine" else "NAREFN"
        start = max(map(int,parts["Structures"]))+1
        parts["Structures"][str(start)]=f"Neutral,{building},256,58,85,0,F1EA0002,0,0,1,0,0,None,None,None,0,0"
        for key,identifier,value in [
            ("Triggers","F1EA0001","Neutral,<none>,Mine,0,1,1,1,0"),
            ("Events","F1EA0001","1,13,0,0"),
            ("Actions","F1EA0001","1,14,0,4475,0,0,0,0,A"),
            ("Tags","F1EA0002","0,Mine,F1EA0001"),
        ]:
            if identifier in parts[key]:
                raise ValueError("occupied trigger")
            parts[key][identifier]=value
        for key,part in parts.items():
            data = replace_section(data,key,part)
    return data


def point(a):
    return a.get("x"), a.get("y")


def observe(v, case, start=528):
    frame = v["frame"]
    units = {u["id"]:u for u in v["units"]}
    buildings = [u["type"] for u in v["buildings"]]
    cell = next((t for t in v["terrain"] if point(t)==SITE),{})
    acts = v["actions"]
    requested = "harvest" if case in ("harvest","cmine","miner") else "force_attack"
    expected = unit_type(case)
    vehicle = next((u for u in units.values() if u["type"] == expected),{})
    target = next((a for a in acts if a["kind"] == requested and point(a)==SITE
                   and a.get("unit") in units and units[a["unit"]]["type"]==expected), None)
    place = next((a for a in acts if a["kind"]=="place" and point(a)==SITE
                  and a.get("type")=="GAPOWR"), None)
    action = None
    if "GACNST" not in buildings:
        action = next((a for a in acts if a["kind"]=="deploy"
                       and units.get(a.get("unit"),{}).get("type")=="AMCV"),None)
    elif "GAPOWR" not in buildings:
        if (case=="depart" and cell.get("kind")==7 or case=="cancel" and frame>=416) and point(vehicle)==(62,81):
            action=next((a for a in acts if a["kind"]=="move" and point(a)==(65,81)
                        and a.get("unit")==vehicle["id"]),None)
        elif requested=="harvest" and point(vehicle)==SITE and cell.get("kind")==7:
            action=next((a for a in acts if a["kind"]=="move" and point(a)==(62,81)
                        and a.get("unit")==vehicle["id"]),None)
        elif place:
            action = place
        elif not v.get("production"):
            action = next((a for a in acts if a["kind"]=="produce" and a.get("type")=="GAPOWR"),None)
        elif (frame >= (start if halting(case) else 128 if case=="early" else 528 if case=="late" else 384)
              and case!="wait" and cell.get("kind")==5
              and (case not in ("once","cancel") or frame==384)):
            action = target
    return action, dict(frame=frame, cell=cell, buildings=buildings, vehicle=vehicle,
                        action=action, offered=bool(target), place=bool(place),credits=v["economy"]["credits"],
                        health=next((b["health"] for b in v["buildings"] if b["type"]=="GAPOWR"),None),
                        placements=sum(a["kind"]=="place" for a in acts),
                        production=v.get("production"))


def halting(case):
    return case in ("stop","guard") or case.startswith("halt-")


def decide(v, case, state, start, lag, wait):
    action,row = observe(v,case,start)
    if not halting(case):
        return [action["id"]] if action else [],row
    unit=row["vehicle"]
    frame=row["frame"]
    if action and action["kind"]=="force_attack":
        if "actor" in state:
            row["action"]=None
            return [], row
        state["actor"]=action["unit"]
    if "actor" in state and row["cell"].get("kind")==7:
        first=state.setdefault("clear",frame)
        orders=[]
        if "halt" not in state and frame-first>=lag:
            verb="guard" if case=="guard" else "stop"
            if unit.get("id")!=state["actor"] or verb not in unit.get("capabilities",[]):
                raise ValueError("missing support for halt")
            token=f"r:{v['tick']}:{verb}:{unit['id']}"
            orders.append(token)
            row["halt"]=verb
            state["halt"]=frame
        if action and action["kind"]=="place":
            if ("halt" in state and frame-state["halt"]>=wait
                    and len(orders)<v.get("maxOrdersPerStep",1)):
                orders.append(action["id"])
            else:
                row["action"]=None
        return orders,row
    return [action["id"]] if action else [],row


def seat(path, case, start, lag, wait):
    if sys.stdin.readline(16).strip() != "BOOT":
        raise ValueError("missing BOOT")
    print('{"type":"ready","protocolVersion":2}',flush=True)
    state={}
    with path.open("x",encoding="utf8") as f:
        while line := sys.stdin.readline(1048578):
            if not line.endswith("\n"):
                raise ValueError("truncated observation")
            v = json.loads(line)
            ids,row = decide(v,case,state,start,lag,wait) if case!="idle" else ([],{})
            f.write(json.dumps(row)+"\n")
            f.flush()
            print(json.dumps(dict(type="act",tick=v["tick"],actionIds=ids)),flush=True)


def run(args, case):
    from atlas import load_map
    data = load_map(args.game/"multimd.mix","PCOFDUNE.MAP")
    d = args.out.resolve()/case
    d.mkdir(parents=True,exist_ok=False)
    scenario = d/"fixture.map"
    scenario.write_bytes(fixture(data,case,args.gems,args.density,args.distance))
    def bot(name):
        return dict(kind="exe",path=sys.executable,args=["-I","-B",str(Path(__file__).resolve()),
                    "--seat",str(d/(name+".jsonl")),"--case",name,
                    "--start",str(args.start),"--lag",str(args.lag),"--wait",str(args.wait)])
    cfg = dict(rules="full",map=str(scenario),bots={"probe":bot(case),"control":bot("idle")},
               lineup=[dict(bot="probe",side=0,waypoint=0),dict(bot="control",side=6,waypoint=1)],
               shroud=True,fogOfWar=False,crates=False,shortGame=True,mcvRedeploy=True,
               intervalFrames=16,maxFrames=args.frames,unitCount=0,superweapons=False,
               startingCredits=10000,scenarioSeed=42,repeats=1,trace="none",botMs=600)
    config = d/"config.json"
    config.write_text(json.dumps(cfg),encoding="utf8")
    proc = subprocess.run([str(args.judge.resolve()/"RaArena.exe"),"run","--config",str(config),
                  "--game",str(args.game.resolve()),"--vera-host",str(args.judge.resolve()/"ra-arena-vera.exe"),
                  "--out",str(d/"match"),"--allow-exe-bots"],cwd=ROOT,timeout=240,check=False)
    if proc.returncode not in (0,2):
        proc.check_returncode()
    result=json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
    if result["faults"] or result["reason"]!="maxFrames reached":
        raise ValueError("incomplete match")
    rows=[json.loads(r) for r in (d/(case+".jsonl")).read_text(encoding="utf8").splitlines()]
    if [r["frame"] for r in rows] != list(range(0,args.frames,16)):
        raise ValueError("missing sample")
    print(case,json.dumps(summarize(rows)),flush=True)


def summarize(rows):
    def first(pred):
        return next((r["frame"] for r in rows if pred(r)),None)
    orders = [r["frame"] for r in rows if (r["action"] or {}).get("kind") in ("force_attack","harvest")]
    return dict(ore=first(lambda r:r["cell"].get("kind")==5), offers=first(lambda r:r["offered"]),
                ready=first(lambda r:r["placements"]), orders=len(orders), first=orders[0] if orders else None,
                cleared=first(lambda r:r["cell"].get("kind")==7),
                halted=first(lambda r:r.get("halt")),sent=first(lambda r:(r["action"] or {}).get("kind")=="place"),
                place=first(lambda r:r["place"]), built=first(lambda r:"GAPOWR" in r["buildings"]),
                cargo=max((r["vehicle"].get("cargo") or 0) for r in rows),
                final_hp=rows[-1].get("health"))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--judge",type=Path,default=ROOT/"runtime/ares/judge-fire")
    p.add_argument("--frames",type=int,default=960)
    p.add_argument("--density",type=int,default=11)
    p.add_argument("--distance",type=int,choices=(1,3,5),default=3)
    p.add_argument("--start",type=int,default=528)
    p.add_argument("--lag",type=int,default=0)
    p.add_argument("--wait",type=int,default=0)
    p.add_argument("--gems",action="store_true")
    p.add_argument("--out",type=Path)
    p.add_argument("--case",choices=(*CASES,*EXTRAS,"idle"),nargs="+")
    p.add_argument("--seat",type=Path,help=argparse.SUPPRESS)
    args=p.parse_args()
    if args.seat:
        return seat(args.seat,args.case[0],args.start,args.lag,args.wait)
    if not args.out or args.frames%16 or args.frames<432:
        p.error("provide --out and frames >=432 in multiples of 16")
    for case in args.case or CASES:
        if args.distance!=3 and not halting(case):
            p.error("other distances require a stop/guard case")
        run(args,case)


if __name__=="__main__":
    main()
