"""Local two-seat Ares experiments. Originals, bot binaries, traces and reports stay outside the source tree."""
import argparse
from collections import Counter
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

HOME=ROOT/"runtime/ares"
PLANNERS=("script","sss","pgs","uniform","asymmetric")
# Optional research builds must prove a distinct profile. Never turn a
# failed native-vera request into a native-brutal comparison.
DIFFICULTY={"native-easy":"easy","native-medium":"normal","native-brutal":"hard","native-vera":"vera"}
STYLES=("balanced","pressure","economy","control")
ABLATIONS=("memory","opponent","disruption","scouting","security","fronts","economy","micro","specials",
           "projectiles","routing","superweapons","formation","crates","emergency","captured","reserve-defense","breach","escort","maintain-fire","maintain-move","steady-posts","district-cover","relay-pace","relay-screen","barracks-door",
           "field-repair","infiltration","spy-raids","spy-entry","counterespionage","income-search","oil-race","direct-approach","oil-escort","engineer-survey","miner-safety","miner-restart","miner-cycle","mining-range","raid-intercept","raid-spacing","tech-path","expansion-cash","early-fund","long-haul","spy-grid","guard-network","mcv-handoff","convoy-strength","empty-miner","factory-exit","slave-mining","search-scale","search-pool","campaign-muster","recon-support","veteran-evasion","slave-capacity","field-exposure","column-memory","mutation","kiting","ferry-crush","volley","air-cover",
           "expansion","field-race","containment","lanes","pickets","map-budget","outpost","air-priority","squads","towers","extension",
           "airdrop","association","provenance","descent","exchange","spawn-control",
           "mind","mind-follow","planning","rotation","doctrine","multistep","joint","adversarial","reuse","adaptive","timing",
           "shift","support-window","procurement","strategy-search","campaign-search","campaign-pressure","campaign-follow","campaign-gains","native-paths","missile-defense","production-search","recovery","unload","haul","expansion-fund",
           "base-trade","directions","development","pursuit","disengage","strike-exit","cover-exit","safe-return","exit-corridor","sentry-route","outnumbered","motion-track","wounded-rear","peel","fragments","cadence","convoy","clearance",
           "technology","opportunity","siege-shift","chrono","carrier-crew","amphibious",
           "bayesian-intel","lanchester-power","timing-windows","macro-director",
           "reaction-evpi","strategic-pomcp","bridge-repair","opening-mcv","armor-line")
KNOBS={"push":(2,12),"reserve":(0,6000),"raid":(0,50),"risk":(0,200),"screen":(1,4),
       "timing_discount":(0,30),"cvar_risk":(0,100),"aggression":(50,150),
       "kite_speed":(1,50),
       "kite_range":(1,50),
       "pack_count":(3,8),
       "pack_radius":(2,7),
       "support_radius":(8,32),
       "rad_return":(5,60)}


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
            shutil.copyfile(source, draft)
            if sha(draft) != digest:
                raise ValueError("bot changed while snapshotting")
            try:
                os.link(draft, cached)
            except FileExistsError:
                pass
            except OSError:
                with draft.open("rb") as original, destination.open("xb") as out:
                    shutil.copyfileobj(original, out)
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


def write(path,data):
    with path.open("x",encoding="utf8") as file:
        json.dump(data,file,ensure_ascii=False,indent=2)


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
    return dict(outcomes=dict(counts),valid=valid,win_interval_95=interval(counts["win"],valid))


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
            return dict(kind="exe",path=str(args.out/"baseline.exe"),args=opts)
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
        return dict(kind="exe",path=str(getattr(args,"frozen",args.out/"ares-bot.exe")),args=opts)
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
        result=json.loads((d/"match/results.jsonl").read_text(encoding="utf-8-sig"))
        outcome=verdict(result,opponent) if job.returncode in (0,2) else "invalid"
        info.update(outcome=outcome,reason=result["reason"],proof=result.get("nativeAiProof"),
                    frames=result["frames"][0],orders=result["ordersByKind"][0],
                    memory=(result.get("peakCommitBytes") or [None])[0],hash=result.get("stateHash"))
        if (d/"ares.tsv").is_file():
            info["first"],frames=summarize(d/"ares.tsv")
            info["samples"]=len(frames)
        info["diags"]=diagnostics(d/"ares.jsonl")
    except (OSError,subprocess.SubprocessError,KeyError,ValueError,IndexError) as error:
        info.update(outcome="error",reason=str(error))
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
    for k,default in [("host",HOME/"judge-rust/release/ra-arena-vera.exe"),("judge",HOME/"judge-main/RaArena.exe"),
                      ("bot",HOME/"target/fast/ares-bot.exe"),("game",ROOT/"runtime/yr"),
                      ("baseline",HOME/"m2-baseline.exe"),("stage",ROOT/"runtime/cpp-sparring"),
                      ("rules",ROOT/"ini/rulesmd.ini"),("art",ROOT/"ini/artmd.ini")]:
        p.add_argument("--"+k,type=Path,default=default)
    p.add_argument("--layer",action="append",type=Path,default=[])
    p.add_argument("--entrants",type=Path,help="verified local stage from entrants.py")
    p.add_argument("--jobs",type=int,default=2,choices=range(1,33))
    p.add_argument("--frames",type=int,default=27008)
    p.add_argument("--timeout",type=int,default=600)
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
    p.add_argument("--ablate",choices=ABLATIONS,action="append",default=[])
    p.add_argument("--tune",action="append",default=[])
    p.add_argument("--shroud",action=argparse.BooleanOptionalAction,default=True)
    p.add_argument("--fog",action="store_true")
    p.add_argument("--short-game",action=argparse.BooleanOptionalAction,default=True)
    p.add_argument("--terrain",type=Path,help="validated terrain directory, files named MAPNAME.MAP.json")
    for flag in ("superweapons","redeploy","swap","trace","public","crates"):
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
    elif any(o not in (*DIFFICULTY,*PLANNERS,"baseline","iron","stardust","themelios","turtle","hydrogen") for o in a.opponent):
        p.error("unknown opponent")
    if a.public_defender and not all(o in PLANNERS for o in a.opponent):
        p.error("--public-defender requires an independent Ares reference planner")
    if a.record_economy and (not a.diagnostics or "baseline" in a.planner+a.opponent):
        p.error("economic recording needs current bot and diagnostics")
    if a.seat and a.swap:
        p.error("choose --seat or --swap")
    if len(set(a.ablate))!=len(a.ablate):
        p.error("duplicate ablation")
    if "baseline" in a.planner and (a.ablate or a.tune or a.entry!="adaptive"):
        p.error("baseline cannot apply experimental overrides")
    changed=set()
    for param in a.tune:
        k,_,v=param.partition("=")
        if k not in KNOBS or k in changed or not (v.isascii() and v.isdecimal()) or len(v)>5 or not KNOBS[k][0]<=int(v)<=KNOBS[k][1]:
            p.error("invalid --tune, expected a unique bounded key=value")
        changed.add(k)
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
    files=[a.judge,a.host,a.out/"ares-bot.exe"]
    if a.judge.with_suffix(".dll").exists():
        files.append(a.judge.with_suffix(".dll"))
    stamp=a.judge.parent/"commit.txt"
    revision=stamp.read_text().strip() if stamp.exists() else None
    if a.fixture:
        fixture_snapshot(a.bot, a.out / "ares-bot.exe", HOME / "fixture-binaries")
    else:
        shutil.copy(a.bot,a.out/"ares-bot.exe")
    if "baseline" in a.opponent+a.planner:
        files.append(a.baseline)
        shutil.copy(a.baseline,a.out/"baseline.exe")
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
                                  entrants=a.roster,waypoints=a.waypoints,fixture=a.fixture,
                                  seat=seat,tune=a.tune,ablate=a.ablate,interval=16,mode=a.mode,entry=a.entry,
                                  record_economy=a.record_economy,public_defender=a.public_defender,focus=a.focus,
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
    if summary["valid"]!=len(rows):
        raise SystemExit(1)


if __name__=="__main__":
    main()
