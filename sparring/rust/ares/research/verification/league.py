"""Local two-seat Ares experiments. Originals, bot binaries, traces and reports stay outside the source tree."""
import argparse
from collections import Counter
import gzip
from concurrent.futures import ThreadPoolExecutor
import hashlib
import itertools
import json
import math
import os
import tempfile
from pathlib import Path
import shutil
import subprocess
import sys
import time

from openings import MAPS, ROOT, summarize
import registry

HOME=ROOT/"runtime/ares"
EXE=".exe" if os.name=="nt" else ""
PLANNERS=("script","sss","pgs","uniform","asymmetric")
# Optional research builds must prove a distinct profile. Never turn a
# failed native-vera request into a native-brutal comparison.
DIFFICULTY={"native-easy":"easy","native-medium":"normal","native-brutal":"hard","native-vera":"vera"}
STYLES=("balanced","pressure","economy","control")


def read_params(path):
    """Strict --params document: {params:{name:int}, note?:str<=256}, no duplicate keys."""
    def no_dupes(pairs):
        out={}
        for k,v in pairs:
            if k in out:
                raise ValueError(f"duplicate key {k}")
            out[k]=v
        return out
    with path.open("rb") as f:
        data=f.read((64<<10)+1)
    if len(data)>64<<10:
        raise ValueError("params file too large")
    doc=json.loads(data.decode("utf-8"),object_pairs_hook=no_dupes)
    if type(doc) is not dict or "params" not in doc or set(doc)-{"params","note"}:
        raise ValueError("params file must be an object holding only params and note")
    if type(doc["params"]) is not dict or not all(
            type(k) is str and type(v) is int for k,v in doc["params"].items()):
        raise ValueError("params must be an object of integer values")
    if "note" in doc and (type(doc["note"]) is not str or len(doc["note"].encode("utf-8"))>256):
        raise ValueError("bad params note")
    return doc["params"]


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def fixture_snapshot(source, destination, pool):
    """Share immutable fixture executables by content, never the live Cargo target.

    A regular copy is used on filesystems without hard links. Existing runs
    are never changed. Refuse a corrupt pool or a source that changes mid-copy.
    """
    if destination.exists():
        raise FileExistsError(destination)
    digest = sha(source)
    pool.mkdir(exist_ok=True, parents=True)
    cached = pool / (digest + source.suffix)
    if not cached.exists():
        with tempfile.TemporaryDirectory(dir=pool) as scratch:
            draft = Path(scratch) / "snapshot"
            shutil.copy2(source, draft)
            if sha(draft) != digest:
                raise ValueError("bot changed while snapshotting")
            try:
                os.link(draft, cached)
            except FileExistsError:
                pass
            except OSError:
                with draft.open("rb") as original, destination.open("xb") as out:
                    shutil.copyfileobj(original, out)
                shutil.copymode(source, destination)
                return
    if cached.is_symlink() or sha(cached) != digest:
        raise ValueError("fixture cache hash mismatch")
    try:
        os.link(cached, destination)
    except FileExistsError:
        raise
    except OSError:
        with cached.open("rb") as original, destination.open("xb") as out:
            shutil.copyfileobj(original, out)
        shutil.copymode(source, destination)


def write(path,data):
    with path.open("x",encoding="utf8") as file:
        json.dump(data,file,ensure_ascii=False,indent=2)


def is_opponent_forfeit(result,opponent=None):
    if not isinstance(result,dict):
        return False
    if result.get("status")!="forfeit" or result.get("timingFault"):
        return False
    faults=result.get("faults")
    if not isinstance(faults,dict) or set(faults)!={"p2"}:
        return False
    if result.get("winner")!="p1":
        return False
    if opponent is not None and result.get("bots")!={"p1":"ares","p2":opponent}:
        return False
    return True


def verdict(result,opponent):
    if (result.get("faults") or result.get("timingFault") or
            result.get("bots")!={"p1":"ares","p2":opponent}):
        return "invalid"
    if opponent in DIFFICULTY:
        proof=result.get("nativeAiProof") or {}
        if (proof.get("difficulty")!=DIFFICULTY[opponent] or
                opponent == "native-vera" and result.get("nativeBrutalVerified") is not False or
                proof.get("nonPassiveHouses")!=2 or proof.get("human") is not False or
                proof.get("commandDriven") is not False):
            return "unverified"
    if result.get("status")=="timeout" and result.get("winner") is None:
        return "timeout"
    if result.get("status")!="finished":
        return "invalid"
    return {"p1":"win","p2":"loss",None:"draw"}.get(result.get("winner"),"invalid")


def interval(wins,n):
    if not n:
        return None
    z=1.959963985
    p=wins/n
    center=p+z*z/(2*n)
    d=z*math.sqrt(p*(1-p)/n+z*z/(4*n*n))
    return [round((center+sgn*d)/(1+z*z/n),4) for sgn in (-1,1)]


def totals(rows):
    counts=Counter(r["outcome"] for r in rows)
    valid=sum(counts[k] for k in ("win","loss","draw","timeout"))
    opponent_forfeits=sum(1 for r in rows if r.get("opponent_forfeit"))
    return dict(outcomes=dict(counts),valid=valid,opponent_forfeits=opponent_forfeits,
                win_interval_95=interval(counts["win"],valid))


def diagnostics(path):
    if not path.is_file():
        return {}
    times=[]
    counts=Counter()
    with path.open(encoding="utf8") as f:
        for row in f:
            d=json.loads(row)
            if "micros" in d:
                times.append(d["micros"])
            for key in ("nodes","expanded","changed","submitted","improved","opportunities","interrupted","verified"):
                counts[key]+=d.get(key,0)
            if d.get("nodes"):
                counts["searches"]+=1
            for tag in d.get("skills",[]):
                counts["skill_"+tag]+=1
    if not times:
        return dict(counts)
    times.sort()
    return dict(counts,steps=len(times),mean_us=round(sum(times)/len(times),1),
                p95_us=times[math.ceil(len(times)*.95)-1],p99_us=times[math.ceil(len(times)*.99)-1],
                max_us=times[-1])


def play(args,task):
    index,(name,side,enemy_side,opponent,seed,swap,planner,free,style)=task
    d=args.out/f"{index:04d}"
    d.mkdir()
    info=dict(index=index,map=name,side=side,opponent=opponent,enemy_side=enemy_side,seed=seed,
              swap=swap,planner=planner,free=free,style=style)
    pair=args.waypoints or MAPS[name]
    seats=pair[::-1] if swap else pair
    info["waypoints"]=seats
    static=[]
    if not args.public:
        data=args.maps[name]
        atlas_path = getattr(args, "atlas_path", args.out/(name+".json"))
        static=["--atlas",str(atlas_path),data["source"]+"-"+data["rules"]]
    def bot(label,algorithm):
        opponent_public=label!="ares" and args.public_defender
        opts=([] if opponent_public else static)+["--metrics",str(d/(label+".tsv"))]
        if algorithm=="baseline":
            return dict(kind="exe",path=str(args.out/f"baseline{EXE}"),args=opts)
        opts+=["--planner",algorithm,"--style",style if label=="ares" else "balanced",
               "--nodes",str(args.nodes if label=="ares" else 192),
               "--free",str(free if label=="ares" else 4),
               "--short-game" if args.short_game else "--no-short-game"]
        if label=="ares":
            if args.entry!="adaptive":
                opts+=["--entry",args.entry]
            if args.focus!="adaptive":
                opts+=["--focus",args.focus]
            for name_off in args.ablate:
                opts+=["--ablate",name_off]
            for param in args.tune:
                opts+=["--tune",param]
            if args.params:
                opts+=["--params",str(args.params)]
            if getattr(args,"response_from",0):
                opts+=["--response-from",str(args.response_from)]
            if getattr(args,"tap",False):
                opts+=["--tap",str(d/"ares.tap")]
            if getattr(args,"learn_log",False):
                opts+=["--learn-log",str(d/"ares.learn.jsonl")]
            if getattr(args,"director_tau",0)>0:
                opts+=["--director-tau",str(args.director_tau)]
            if getattr(args,"director_seed",0)>0:
                opts+=["--director-seed",str(args.director_seed)]
        if not args.public:
            opts+=["--rules",str(args.rules),"--art",str(args.art)]
            if args.terrain and not opponent_public:
                opts+=["--terrain",str(args.terrain/(name+".json"))]
            for p in ([] if opponent_public else args.layer):
                opts+=["--layer",str(p)]
        if args.superweapons:
            opts+=["--superweapons"]
        if args.redeploy:
            opts+=["--redeploy"]
        if args.crates:
            opts+=["--crates"]
        if args.mode:
            opts+=["--match-info"]
        if args.diagnostics:
            opts+=["--diagnostics",str(d/(label+".jsonl"))]
        if args.record_economy:
            opts+=["--record-economy"]
        return dict(kind="exe",path=str(getattr(args,"frozen",args.out/f"ares-bot{EXE}")),args=opts)
    bots={"ares":bot("ares",planner)}
    if opponent in PLANNERS or opponent=="baseline":
        bots[opponent]=bot(opponent,opponent)
    elif opponent not in DIFFICULTY:
        bots[opponent]=dict(kind="cpp",path=str(args.stage/opponent))
    scenario=str(args.out/"fixture.map") if args.fixture else name
    cfg=dict(rules="full",map=scenario,bots=bots,intervalFrames=16,maxFrames=args.frames,scenarioSeed=seed,
             shroud=args.shroud,fogOfWar=args.fog,crates=args.crates,
             botMs=600,startingCredits=args.credits,superweapons=args.superweapons,unitCount=args.units,
             repeats=1,trace="own" if args.trace else "none",shortGame=args.short_game,mcvRedeploy=args.redeploy,
             lineup=[dict(bot="ares",side=side,waypoint=seats[0]),dict(bot=opponent,side=enemy_side,waypoint=seats[1])])
    if args.trace:
        cfg["traceBot"]="ares"
    if args.mode:
        cfg["gameMode"]=args.mode
    config=d/"config.json"
    write(config,cfg)
    started=time.monotonic()
    try:
        with (d/"stdout.txt").open("x") as log:
            job=subprocess.run([str(args.judge),"run","--config",str(config),"--game",str(args.game),
                   "--vera-host",str(args.host),"--out",str(d/"match"),"--allow-exe-bots"],
                   cwd=ROOT,timeout=args.timeout,stdout=log,stderr=subprocess.STDOUT)
        info["code"]=job.returncode
        results_path=d/"match/results.jsonl"
        raw_results=results_path.read_text(encoding="utf-8-sig").strip() if results_path.is_file() else ""
        if not raw_results:
            tails=[]
            for log_name in ("stdout.txt","stderr.txt"):
                log_path=d/log_name
                if log_path.is_file():
                    text=log_path.read_text(encoding="utf-8",errors="replace").strip()
                    if text:
                        tails.append(f"{log_name}: {text[-1024:]}")
            detail=f"missing or empty results.jsonl (returncode={job.returncode})"
            if tails:
                detail+="; "+" | ".join(tails)
            info.update(outcome="error",error=detail,reason=detail,faults={},opponent_forfeit=False)
        else:
            result=json.loads(raw_results)
            outcome=verdict(result,opponent) if job.returncode in (0,2) else "invalid"
            opp_forfeit=is_opponent_forfeit(result,opponent) if job.returncode in (0,2) else False
            info.update(outcome=outcome,reason=result["reason"],proof=result.get("nativeAiProof"),
                        faults=result.get("faults") or {},opponent_forfeit=opp_forfeit,
                        frames=result["frames"][0],orders=result["ordersByKind"][0],
                        memory=(result.get("peakCommitBytes") or [None])[0],hash=result.get("stateHash"))
            if (d/"ares.tsv").is_file():
                info["first"],frames=summarize(d/"ares.tsv")
                info["samples"]=len(frames)
            info["diags"]=diagnostics(d/"ares.jsonl")
    except (OSError,subprocess.SubprocessError,KeyError,ValueError,IndexError) as error:
        info.update(outcome="error",error=str(error),reason=str(error),faults={},opponent_forfeit=False)
    # Compress the observation tap and learning log before anyone reads them.
    for suffix in ("in","out"):
        raw=d/f"ares.tap.{suffix}"
        if raw.is_file():
            info[f"tap_{suffix}_bytes"]=raw.stat().st_size
            with raw.open("rb") as src,gzip.open(d/f"ares.tap.{suffix}.gz","wb") as dst:
                shutil.copyfileobj(src,dst)
            raw.unlink()
    raw_learn=d/"ares.learn.jsonl"
    if raw_learn.is_file():
        info["learn_log_bytes"]=raw_learn.stat().st_size
        with raw_learn.open("rb") as src,gzip.open(d/"ares.learn.jsonl.gz","wb") as dst:
            shutil.copyfileobj(src,dst)
        raw_learn.unlink()
    info["seconds"]=round(time.monotonic()-started,2)
    if args.fixture:
        info["intervention"]=args.fixture
    write(d/"summary.json",info)
    print(index,name,side,opponent,planner,free,style,seed,swap,info["outcome"],info.get("frames"),info["seconds"],flush=True)
    return info


def cli():
    from squads_fixture import SQUADS
    from v3_fixture import V3_CASES
    from mind_fixture import MIND_CASES
    from rotation_fixture import ROTATIONS
    from trade_fixture import TRADES
    from campaign_fixture import CAMPAIGNS
    from return_fixture import RETURNS
    from calibration_fixture import CALIBRATION
    from extension_fixture import EXTENSIONS
    from clearance_fixture import CLEARANCE
    from fixtures import REAR_FIXTURES, AIR_FIXTURES, BREACHES, CARRIERS, FIELDS, INFILTRATION, NAMES, OUTPOSTS, REPAIRS, TOWERS, VOLLEYS
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out",type=Path,required=True)
    for k,default in [("host",HOME/f"judge-rust/release/ra-arena-vera{EXE}"),("judge",HOME/f"judge-main/RaArena{EXE}"),
                      ("bot",HOME/f"target/fast/ares-bot{EXE}"),("game",ROOT/"runtime/yr"),
                      ("baseline",HOME/f"m2-baseline{EXE}"),("stage",ROOT/"runtime/cpp-bots"),
                      ("rules",ROOT/"ini/rulesmd.ini"),("art",ROOT/"ini/artmd.ini")]:
        p.add_argument("--"+k,type=Path,default=default)
    p.add_argument("--layer",action="append",type=Path,default=[])
    p.add_argument("--entrants",type=Path,help="verified local stage from entrants.py")
    p.add_argument("--jobs",type=int,default=2,choices=range(1,33))
    p.add_argument("--frames",type=int,default=60000)
    p.add_argument("--timeout",type=int,default=1200)
    p.add_argument("--map",nargs="+",choices=MAPS,default=["PCOFDUNE.MAP"])
    p.add_argument("--fixture",choices=NAMES,help="authored intervention on a local map copy, never a stock result")
    p.add_argument("--waypoints",nargs=2,type=int,metavar=("FIRST","SECOND"),
                   help="explicit distinct map waypoints before any seat swap")
    p.add_argument("--side",nargs="+",type=int,choices=range(10),default=[6])
    p.add_argument("--enemy-side",nargs="+",type=int,choices=range(10),default=[0])
    p.add_argument("--opponent",nargs="+",default=["native-brutal"])
    p.add_argument("--seed",type=int,nargs="+",default=[42])
    p.add_argument("--planner",choices=[*PLANNERS,"baseline"],nargs="+",default=["asymmetric"])
    p.add_argument("--style",choices=STYLES,nargs="+",default=["balanced"])
    p.add_argument("--nodes",type=int,default=192)
    p.add_argument("--free",type=int,nargs="+",default=[4],choices=range(9))
    p.add_argument("--units",type=int,default=0)
    p.add_argument("--credits",type=int,default=10000)
    p.add_argument("--mode")
    p.add_argument("--entry", choices=("adaptive","direct","relay","ride"), default="adaptive",
                   help="engineer opening. direct retains ordinary captures, relay tries barracks, ride adds a carrier")
    p.add_argument("--focus",default="adaptive",choices=("adaptive","power","oil","factory","yard","refinery"))
    p.add_argument("--record-economy",action="store_true",help="write current-seat economic telemetry")
    p.add_argument("--public-defender",action="store_true",help="withhold atlas, tiles and private layers from the reference Ares seat")
    p.add_argument("--seat",choices=("normal","swap","both"))
    p.add_argument("--ablate",action="append",default=[])
    p.add_argument("--tune",action="append",default=[])
    p.add_argument("--params",type=Path,help="JSON params file for the Ares seat, passed to --params")
    p.add_argument("--tap",action="store_true",help="record stdin/stdout of the Ares seat per game (gzipped)")
    p.add_argument("--learn-log",action="store_true",help="record structured per-step learning log for the Ares seat (gzipped)")
    p.add_argument("--response-from",type=int,default=0,help="first frame to allow the Ares early-response module")
    p.add_argument("--director-tau",type=int,default=0,help="director softmax exploration temperature in 0..100000")
    p.add_argument("--director-seed",type=int,default=0,help="director softmax exploration RNG seed (>= 0)")
    p.add_argument("--shroud",action=argparse.BooleanOptionalAction,default=True)
    p.add_argument("--fog",action="store_true")
    p.add_argument("--short-game",action=argparse.BooleanOptionalAction,default=True)
    p.add_argument("--terrain",type=Path,help="validated terrain directory, files named MAPNAME.MAP.json")
    p.add_argument("--redeploy",action=argparse.BooleanOptionalAction,default=True)
    for flag in ("superweapons","swap","trace","public","crates"):
        p.add_argument("--"+flag,action="store_true")
    p.add_argument("--diagnostics",action=argparse.BooleanOptionalAction,default=True)
    a=p.parse_args()
    if a.fixture and (a.public or a.terrain or a.map!=["PCOFDUNE.MAP"] or a.waypoints or
                      a.entrants or a.layer or "baseline" in a.planner+a.opponent or
                      any(op not in (*PLANNERS,*DIFFICULTY) for op in a.opponent)):
        p.error("fixtures need PCOFDUNE stock seats, no extra layers or --terrain and local planners or AI")
    from drop_fixture import DROP_CASES
    if a.fixture in DROP_CASES:
        if (a.side != [0] or a.enemy_side != [6] or a.crates or a.units or a.swap
                or a.seat in ("swap","both") or any(op not in DIFFICULTY for op in a.opponent)):
            p.error("airdrop interventions require side 0 against native side 6, no crates or starting force")
    elif a.fixture in TOWERS:
        if (a.side != [0] or a.enemy_side != [6] or a.crates or a.units or a.swap
                or a.seat in ("swap","both") or any(op not in DIFFICULTY for op in a.opponent)):
            p.error("tower interventions require side 0 against native side 6, no crates or starting force")
    elif a.fixture in MIND_CASES:
        if (a.side != [9] or a.enemy_side != [6] or a.crates or a.units or a.swap
                or a.seat in ("swap","both") or a.opponent != ["script"]):
            p.error("mind interventions require side 9 against script side 6 without starting troops or crates")
    elif a.fixture in (*RETURNS, *CAMPAIGNS, *CLEARANCE, *TRADES, *ROTATIONS, *V3_CASES, *VOLLEYS, *SQUADS, *CALIBRATION, *EXTENSIONS):
        if (a.side != [0] or a.enemy_side != [6] or a.crates or a.units or a.swap
                or a.seat in ("swap","both") or a.opponent != ["script"]):
            p.error("this intervention requires side 0 against script side 6, no crates or starting force")
    elif a.fixture in OUTPOSTS:
        if (a.side != [6] or a.enemy_side != [0] or a.crates or a.units or a.swap
                or a.seat in ("swap","both") or a.opponent != ["script"]):
            p.error("outpost interventions require side 6 against script side 0, no crates or starting force")
    elif a.fixture in BREACHES:
        if (a.crates or a.units or a.swap or a.seat in ("swap","both") or a.side!=[0] or a.enemy_side!=[6] or
                any(op not in (*DIFFICULTY,"script") for op in a.opponent)):
            p.error("breach fixtures require side 0 against 6, AI or script in the second seat, no crates or starting units")
    elif a.fixture in (*REAR_FIXTURES, *AIR_FIXTURES, *REPAIRS, *CARRIERS, *FIELDS, *INFILTRATION):
        if a.crates or a.units or a.swap or a.seat in ("swap","both") or any(op not in DIFFICULTY for op in a.opponent):
            p.error("repair and carrier fixtures require native AI in the second seat and no crates or starting force")
    elif a.fixture and not a.crates:
        p.error("crate fixtures require --crates")
    if a.waypoints and (len(a.map)!=1 or len(set(a.waypoints))!=2 or
                        any(x<0 or x>7 for x in a.waypoints)):
        p.error("select a single map and distinct waypoints in 0..7")
    a.roster={}
    if a.entrants:
        from entrants import load_roster
        a.roster=load_roster(a.entrants)
        a.stage=a.entrants
        if a.opponent==["entrants"]:
            a.opponent=list(a.roster)
        if any(op not in a.roster for op in a.opponent):
            p.error("use --opponent entrants or explicit entrantNN keys with --entrants")
    elif any(o not in (*DIFFICULTY,*PLANNERS,"baseline","hydrogen") for o in a.opponent):
        p.error("unknown opponent")
    if a.public_defender and not all(o in PLANNERS for o in a.opponent):
        p.error("--public-defender requires an independent Ares reference planner")
    if a.record_economy and (not a.diagnostics or "baseline" in a.planner+a.opponent):
        p.error("economic recording needs current bot and diagnostics")
    if a.seat and a.swap:
        p.error("choose --seat or --swap")
    if len(set(a.ablate))!=len(a.ablate):
        p.error("duplicate ablation")
    if not 0<=a.response_from<=0xffffffff or a.response_from and "baseline" in a.planner:
        p.error("--response-from needs a valid u32 frame and a current Ares planner")
    if not 0<=a.director_tau<=100_000:
        p.error("--director-tau must be in 0..100000")
    if a.director_seed<0:
        p.error("--director-seed must be >= 0")
    if "baseline" in a.planner and (a.ablate or a.tune or a.params or a.entry!="adaptive" or a.focus!="adaptive" or a.tap or a.learn_log or a.director_tau or a.director_seed):
        p.error("baseline cannot apply experimental overrides")
    try:
        a.registry_doc=registry.load(a.bot)
    except (ValueError,OSError,subprocess.SubprocessError,json.JSONDecodeError):
        a.registry_doc=None
    a.registry=a.registry_doc.digest if a.registry_doc else None
    if a.ablate or a.tune or a.params:
        if a.registry_doc is None:
            p.error("--ablate/--tune/--params require a bot answering --describe")
        try:
            a.registry_doc.check_ablate(a.ablate)
            merged=list(a.tune)
            if a.params:
                merged+=[f"{k}={v}" for k,v in read_params(a.params).items()]
            a.registry_doc.check_tune(merged)
        except (ValueError,OSError):
            p.error("invalid --ablate, --tune or --params for this binary's registry")
    if not 160<=a.frames<=200000 or a.frames%16 or not 0<=a.nodes<=4096:
        p.error("use a multiple of 16 within 160..200000 and 0..4096 nodes")
    if a.public and a.layer:
        p.error("public fallback excludes static layers")
    for k,v in vars(a).items():
        if isinstance(v,Path):
            setattr(a,k,v.resolve())
    a.layer=[v.resolve() for v in a.layer]
    if not a.out.is_relative_to((ROOT/"runs").resolve()):
        p.error("use a fresh subdirectory of runs")
    return a


def main():
    a=cli()
    seat=a.seat or ("both" if a.swap else "normal")
    seats={"normal":[False],"swap":[True],"both":[False,True]}[seat]
    if a.roster:
        tasks=[(m,side,enemy,op,seed,swap,planner,free,style)
               for m,side,op in itertools.product(a.map,a.side,a.opponent)
               for enemy,seed,swap,planner,free,style in itertools.product(
                    a.roster[op]["sides"],a.seed,seats,a.planner,a.free,a.style)]
    else:
        tasks=list(itertools.product(a.map,a.side,a.enemy_side,a.opponent,a.seed,seats,
                                     a.planner,a.free,a.style))
    a.out.mkdir(parents=True)
    # Fingerprint the immutable copy that both seats actually execute, even
    # if the source was a named snapshot or rebuilt during the experiment.
    files=[a.judge,a.host,a.out/f"ares-bot{EXE}"]
    if a.judge.with_suffix(".dll").exists():
        files.append(a.judge.with_suffix(".dll"))
    stamp=a.judge.parent/"commit.txt"
    revision=stamp.read_text().strip() if stamp.exists() else None
    if a.fixture:
        fixture_snapshot(a.bot, a.out / f"ares-bot{EXE}", HOME / "fixture-binaries")
    else:
        shutil.copy2(a.bot,a.out/f"ares-bot{EXE}")
    if a.params:
        # The seat reads the frozen copy; the source may move or be edited later.
        target=a.out/"params.json"
        with target.open("xb") as f:
            f.write(a.params.read_bytes())
        a.params=target
        files.append(target)
    if "baseline" in a.opponent+a.planner:
        files.append(a.baseline)
        shutil.copy2(a.baseline,a.out/f"baseline{EXE}")
    if not a.public:
        files.extend([a.rules,a.art,*a.layer])
        sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"rules"))
        from atlas import build,load_map
        a.maps={}
        for name in a.map:
            if a.terrain:
                files.append(a.terrain/(name+".json"))
            raw=load_map(a.game/"multimd.mix",name)
            if a.fixture:
                from fixtures import prepare
                raw=prepare(raw,a.rules.read_bytes(),name,a.fixture)
                with (a.out/"fixture.map").open("xb") as f:
                    f.write(raw)
                files.append(a.out/"fixture.map")
            data=build(raw,a.rules.read_bytes(),a.waypoints or MAPS[name])
            a.maps[name]=data
            write(a.out/(name+".json"),data)
    write(a.out/"inputs.json",dict(tasks=tasks,judge_revision=revision,shroud=a.shroud,
                                  registry=a.registry,
                                  params=str(a.params) if a.params else None,
                                  entrants=a.roster,waypoints=a.waypoints,fixture=a.fixture,
                                  seat=seat,tune=a.tune,ablate=a.ablate,interval=16,mode=a.mode,entry=a.entry,
                                  record_economy=a.record_economy,public_defender=a.public_defender,focus=a.focus,
                                  tap=a.tap,learn_log=a.learn_log,response_from=getattr(a,"response_from",0),
                                  director_tau=a.director_tau,director_seed=a.director_seed,
                                  nodes=a.nodes,max_frames=a.frames,superweapons=a.superweapons,short_game=a.short_game,
                                  starting_credits=a.credits,units=a.units,redeploy=a.redeploy,crates=a.crates,
                                  fog_of_war=a.fog,sha256={str(f):sha(f) for f in files}))
    with ThreadPoolExecutor(max_workers=a.jobs) as pool:
        rows=list(pool.map(lambda t:play(a,t),enumerate(tasks)))
    summary=totals(rows)
    if a.fixture:
        summary=dict(intervention=a.fixture,valid=summary["valid"])
    write(a.out/"summary.json",dict(summary=summary,rows=rows,seat=seat,tune=a.tune,ablate=a.ablate,
                                    judge_revision=revision,shroud=a.shroud,fog_of_war=a.fog))
    print(summary)
    if summary["valid"]+summary.get("opponent_forfeits",0)!=len(rows):
        raise SystemExit(1)


if __name__=="__main__":
    main()
