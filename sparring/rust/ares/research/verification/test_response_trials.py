"""Synthetic judge records only. Run python -B -m unittest test_response_trials."""
import gzip
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import league
from response_trials import ARMS, collect, collect_league, main, paired, read, response, search

OPP = "entrant01"


def write(path, obj):
    path.write_text(json.dumps(obj), encoding="utf8")


def game(root, arm, seed=61, change=True, enemy=OPP):
    p = root / f"dune.{arm}.{enemy}.0.{seed}"
    m = p/"match"
    (m/"replays").mkdir(parents=True)
    build = dict(player=("a" if arm=="base" else "b")*64, opponent="c"*64,
                 host="d"*64, judge="e"*64, rules="f"*64, art="0"*64)
    write(p/"build.json", build)
    flags = ["--planner","asymmetric","--tap",str(p/"p"),"--diagnostics",str(p/"ares.jsonl")]
    if arm == "off":
        flags.extend(["--ablate","early-response"])
    bots = {"ares":dict(kind="exe",path=f"ares-{arm}",args=flags),
            enemy:dict(kind="exe",path="opp",args=[enemy,"3"*64])}
    settings = dict(map="dune",scenarioSeed=seed,maxFrames=48,intervalFrames=16,repeats=1,
                    lineup=[dict(bot="ares",side=6,waypoint=0),dict(bot=enemy,side=0,waypoint=1)])
    write(p/"cfg.json",dict(settings,bots=bots))
    identities = {"ares":{"sha256":build["player"]}, enemy:{"sha256":build["opponent"]}}
    write(m/"manifest.json",dict(map="dune",mapSha256="1"*64,bots=identities,settings=settings,
          timingMode="lockstep",timing=dict(noCpuLimit=False),ranked=False,rounds=[dict(seed=seed)]))
    active = arm=="new" and change
    final = 123 if active else 456
    write(m/"results.jsonl", dict(bots={"p1":"ares","p2":enemy},waypoints={"p1":0,"p2":1},
          seed=seed,platformStalls=[0,0],status="finished" if active else "timeout",
          winner="p1" if active else None,frames=[48,48],gameTimeFrames=48,decisions=3,
          stateHash=f"{final:016x}"))
    ticks = [dict(tick=i,state_hash=i if i<48 else final) for i in range(1,49)]
    write(m/"replays"/"round-1.json",dict(header=dict(seed=seed,map_name="dune",rules_hash=2),
          startup=dict(map_sha256="1"*64),ticks=ticks,ending=dict(state_hash=final)))
    with gzip.open(p/"p.in.gz","wt",encoding="utf8") as views, \
            gzip.open(p/"p.out.gz","wt",encoding="utf8") as replies, \
            (p/"ares.jsonl").open("w",encoding="utf8") as diagnostic:
        print("BOOT", file=views)
        print('{"type":"ready"}',file=replies)
        for i, label in enumerate(["probe","unknown","grow"]):
            print(json.dumps(dict(frame=16*i,tick=i)),file=views)
            orders = ["u1"] if active and i == 1 else []
            print(json.dumps(dict(type="act",tick=i,actionIds=orders)),file=replies)
            print(json.dumps(dict(frame=i*16,response=label)),file=diagnostic)
    return p


class Trials(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_holdout_is_not_training_and_only_last_prior_label_is_used(self):
        for seed in (61,73):
            game(self.root,"base",seed)
            n = game(self.root,"new",seed)
        rows,audit = collect([self.root],holdout_seeds=[73])
        self.assertEqual(audit["excluded"],[])
        self.assertEqual([r["split"] for r in rows],["train","holdout"])
        self.assertEqual(response(n,32),("grow",32))
        self.assertEqual(rows[0]["response_frame"],0)
        self.assertEqual(rows[0]["state"],"probe")
        self.assertEqual(rows[0]["candidate"]["frame"],16)
        self.assertEqual(rows[0]["candidate"]["opponent_sha256"],"3"*64)
        report=search(rows,ARMS)
        for stats in (report["edges"][0],report["holdout"]["new"]):
            self.assertEqual((stats["pairs"],stats["censored"],stats["wins_delta"]),(0,1,0))
            self.assertIsNone(stats["mean"])
        self.assertEqual([(q["seed"],q["reason"]) for q in report["queue"]],[(61,"extend")])

    def test_same_build_needs_explicit_flag_and_no_change_never_counts_as_evidence(self):
        a = game(self.root,"off",enemy="self")
        b = game(self.root,"new",change=False,enemy="self")
        p = paired(a,b,"self",61,"train",0)
        self.assertEqual(p["comparison"],"ablation")
        self.assertEqual(p["state"],"unknown")
        self.assertTrue(p["base"]["self_play"])
        self.assertFalse(search([p],ARMS)["edges"])
        cfg=read(a/"cfg.json")
        del cfg["bots"]["ares"]["args"][-2:]
        write(a/"cfg.json",cfg)
        with self.assertRaisesRegex(ValueError,"ablation"):
            paired(a,b,"self",61,"train",0)

    def test_incomplete_failed_and_corrupt_games_are_explicit(self):
        game(self.root,"base",60)
        for seed,kind in enumerate(["cpu","runner","seat","build","command","clock","replay"],61):
            game(self.root,"base",seed)
            p = game(self.root,"new",seed)
            if kind=="cpu":
                file=p/"match"/"results.jsonl"
                row=read(file)
                row.update(status="forfeit",faults={"p1":"cpu"})
            elif kind=="build":
                file=p/"build.json"
                row=dict(read(file),player="e"*64)
            elif kind=="replay":
                file=p/"match"/"replays"/"round-1.json"
                row=read(file)
                row["ticks"][0]["state_hash"]=99
            elif kind=="clock":
                file=p/"ares.jsonl"
                row=dict(frame=32,response="hold")
            else:
                file=p/"cfg.json"
                row=read(file)
                if kind=="seat":
                    row["lineup"][0]["waypoint"]=3
                elif kind=="runner":
                    row["bots"][OPP]["args"][1]="7"*64
                else:
                    row["bots"]["ares"]["args"][1]="baseline"
            write(file,row)
        pairs,audit=collect([self.root])
        self.assertEqual(pairs,[])
        self.assertEqual(len(audit["excluded"]),8)
        reasons=str(audit["excluded"])
        for entry in ["missing partner","cpu","configuration","wrong Ares","changed opponent",
                      "diagnostic clock","replay state prefix"]:
            self.assertIn(entry,reasons)

    def test_a_reserved_seed_cannot_leak_even_if_the_holdout_is_incomplete(self):
        train, test = self.root/"tr", self.root/"te"
        game(train,"base")
        game(train,"new")
        game(test,"base",enemy="self")
        rows,audit = collect([train],[test])
        self.assertFalse(rows)
        self.assertEqual(len(audit["excluded"]),2)
        self.assertIn("holdout seed",audit["excluded"][0]["reason"])

    def test_no_divergence_is_accepted_before_the_requested_intervention(self):
        left, right = (game(self.root, arm) for arm in ("off","new"))
        for at, message in [(17,"divergence before"),(16,"diagnostic before"),(-1,"bad response")]:
            for folder in (left, right):
                cfg = read(folder/"cfg.json")
                args = cfg["bots"]["ares"]["args"]
                if "--response-from" in args:
                    args.pop()
                    args.pop()
                args.extend(["--response-from",str(at)])
                write(folder/"cfg.json",cfg)
            with self.assertRaisesRegex(ValueError,message):
                paired(left,right,OPP,61,"train",0)

    def test_stale_response_is_not_the_label_of_a_later_order(self):
        game_dir = self.root
        (game_dir/"ares.jsonl").write_text(
            '{"frame":0,"response":"probe"}\n{"frame":144,"response":"unknown"}\n')
        self.assertEqual(response(game_dir,144),("unknown",None))

    def test_equal_orders_and_results_can_hide_an_intermediate_world_change(self):
        game(self.root,"base")
        n = game(self.root,"new",change=False)
        file = n/"match"/"replays"/"round-1.json"
        doc = read(file)
        doc["ticks"][0]["state_hash"] = 11
        write(file,doc)
        pairs,audit = collect([self.root])
        self.assertFalse(pairs)
        self.assertIn("despite identical orders",audit["excluded"][0]["reason"])

    def test_mixed_candidates_fail_closed(self):
        for seed in (61,62):
            game(self.root,"base",seed)
            p=game(self.root,"new",seed)
        write(p/"build.json",dict(read(p/"build.json"),player="9"*64))
        file=p/"match"/"manifest.json"
        m=read(file)
        m["bots"]["ares"]["sha256"]="9"*64
        write(file,m)
        rows,audit=collect([self.root])
        self.assertFalse(rows)
        self.assertEqual(len(audit["excluded"]),2)


def league_run(root, arm, seeds=(61,), opponent=OPP):
    """Tiny league.py-shaped output. All executables are inert text files."""
    d = root/"runs"/arm
    d.mkdir(parents=True)
    runtime = root/"runtime"
    runtime.mkdir(exist_ok=True)
    bot = d/("ares-bot"+league.EXE)
    bot.write_bytes(b"old" if arm == "base" else b"new")
    judge, host = (runtime/(v+league.EXE) for v in ("RaArena","ra-arena-vera"))
    rules, art = runtime/"rulesmd.ini",runtime/"artmd.ini"
    for f in (judge,host,rules,art,judge.with_suffix(".dll")):
        f.write_bytes(f.name.encode())
    pins = {str(f):league.sha(f) for f in [bot,judge,host,rules,art,judge.with_suffix(".dll")]}
    if opponent == "baseline":
        original = runtime/("m2-baseline"+league.EXE)
        original.write_bytes(b"fixed")
        (d/("baseline"+league.EXE)).write_bytes(b"fixed")
        pins[str(original)] = league.sha(original)
    name = "PCOFDUNE.MAP"
    atlas = d/(name+".json")
    write(atlas, dict(schema=1,source="1"*64,rules=pins[str(rules)]))
    tasks = [[name,6,0,opponent,s,False,"asymmetric",4,"balanced"] for s in seeds]
    ablate = ["early-response"] if arm == "off" else []
    shared = dict(ablate=ablate,seat="normal",tune=[],judge_revision=None,shroud=True,fog_of_war=False)
    entrants = {OPP:dict(key=OPP,state="ready",sides=[0],receipt=dict(binarySha256="c"*64))}
    write(d/"inputs.json", dict(**shared,tap=True,fixture=None,params=None,registry="8"*64,
          public_defender=False,learn_log=False,interval=16,tasks=tasks,entrants=entrants,waypoints=None,
          nodes=192,mode=None,max_frames=160,starting_credits=10000,units=0,crates=False,
          superweapons=False,short_game=True,redeploy=True,sha256=pins))
    rows = []
    for n,seed in enumerate(seeds):
        p = game(d,arm,seed,enemy=opponent).rename(d/f"{n:04d}")
        m = p/"match"
        cfg,man,result = (read(f) for f in (p/"cfg.json",m/"manifest.json",m/"results.jsonl"))
        (p/"cfg.json").unlink()
        (p/"build.json").unlink()
        cfg.update(map=name,rules="full",maxFrames=160,botMs=600,shroud=True,fogOfWar=False,
                   startingCredits=10000,unitCount=0,crates=False,superweapons=False,
                   shortGame=True,mcvRedeploy=True,trace="none")
        man.update(map=name,settings={k:v for k,v in cfg.items() if k!="bots"})
        def player(label):
            args=["--atlas",str(atlas),"1"*64+"-"+pins[str(rules)],"--metrics",str(p/(label+".tsv")),
                  "--planner","asymmetric" if label=="ares" else label,"--style","balanced",
                  "--nodes","192","--free","4","--short-game"]
            if label=="ares":
                if ablate:
                    args+=["--ablate",ablate[0]]
                args+=["--tap",str(p/"ares.tap")]
            args+=["--rules",str(rules),"--art",str(art),"--redeploy","--diagnostics",str(p/(label+".jsonl"))]
            cfg["bots"][label] = dict(kind="exe",path=str(bot),args=args)
            man["bots"][label] = dict(kind="exe",sha256=pins[str(bot)])
        player("ares")
        if opponent == OPP:
            cfg["bots"][opponent] = dict(kind="cpp",path=str(runtime/opponent))
            man["bots"][opponent]["kind"]="cpp"
        elif opponent in league.DIFFICULTY:
            del cfg["bots"][opponent],man["bots"][opponent]
            result.update(nativeBrutalVerified=True,nativeAiProof=dict(difficulty="hard",
                          nonPassiveHouses=2,human=False,commandDriven=False))
        elif opponent == "baseline":
            cfg["bots"][opponent]=dict(kind="exe",path=str(d/("baseline"+league.EXE)),
                args=["--atlas",str(atlas),"1"*64+"-"+pins[str(rules)],"--metrics",str(p/"baseline.tsv")])
            man["bots"][opponent]=dict(kind="exe",sha256=pins[str(original)])
        else:
            player(opponent)
        result.update(status="finished",winner="p1" if arm=="new" else "p2")
        write(p/"config.json",cfg)
        write(m/"manifest.json",man)
        write(m/"results.jsonl",result)
        replay = read(m/"replays"/"round-1.json")
        replay["header"]["map_name"]=name
        write(m/"replays"/"round-1.json",replay)
        row=dict(index=n,code=0,map=name,side=6,enemy_side=0,opponent=opponent,seed=seed,swap=False,
                 planner="asymmetric",free=4,style="balanced",waypoints=[0,1],faults={},
                 opponent_forfeit=False,hash=result["stateHash"],frames=48,
                 outcome="win" if arm=="new" else "loss")
        for ext in ("in","out"):
            f=(p/f"p.{ext}.gz").rename(p/f"ares.tap.{ext}.gz")
            row[f"tap_{ext}_bytes"]=len(gzip.decompress(f.read_bytes()))
        write(p/"summary.json",row)
        rows.append(row)
    write(d/"summary.json",dict(**shared,rows=rows))
    return d


class LeagueTrials(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.enterContext(patch.object(league,"ROOT",self.root))

    def test_frozen_entrant_shuffled_tasks_and_holdout(self):
        a = league_run(self.root,"base",(73,61))
        b = league_run(self.root,"new",(61,73,91))
        pairs,audit=collect_league(a,b,[73])
        self.assertEqual(len(pairs),2,audit)
        self.assertIn("missing league partner",audit["excluded"][0]["reason"])
        self.assertEqual([p["split"] for p in pairs],["train","holdout"])
        self.assertEqual(pairs[0]["base"]["id"],str(a/"0001"))
        self.assertEqual(pairs[0]["candidate"]["id"],str(b/"0000"))
        self.assertEqual(pairs[0]["comparison"],"frozen")
        self.assertEqual(pairs[0]["base"]["opponent_sha256"],"c"*64)
        self.assertEqual(search(pairs,ARMS)["edges"][0]["mean"],2)
        self.assertEqual(audit["player_builds"][0],
                         [league.sha(p/("ares-bot"+league.EXE)) for p in (a,b)])

    def test_native_and_self_play_ablation(self):
        for op in ("native-brutal","baseline","script"):
            with self.subTest(op=op):
                a,b = (league_run(self.root/"runtime"/op,arm,opponent=op) for arm in ("off","new"))
                pairs,audit=collect_league(a,b)
                self.assertEqual(len(pairs),1,audit)
                self.assertEqual(pairs[0]["comparison"],"ablation")
                self.assertEqual(pairs[0]["base"]["self_play"],op!="native-brutal")
                self.assertEqual(audit["states"],{"probe":1})
        old = league_run(self.root/"runtime"/"script","base",opponent="script")
        pairs,audit=collect_league(old,b)
        self.assertEqual(pairs,[])
        self.assertIn("changed opponent",audit["excluded"][0]["reason"])

    def test_reject_unsupported_or_tampered_league_inputs(self):
        for kind,reason in (("binary","input hash"),("assembly","input hash"),("entry","wrong opponent"),
                            ("params","arguments"),("result","task or result"),("task","duplicate"),
                            ("fixture","unsupported"),("command","ablation"),("tap","tap byte")):
            with self.subTest(kind=kind):
                root=self.root/"runtime"/kind
                a,b = (league_run(root,arm,(61,62)) for arm in ("off","new"))
                file = b/"inputs.json"
                i = read(file)
                if kind=="binary":
                    (b/("ares-bot"+league.EXE)).write_bytes(b"oops")
                elif kind=="assembly":
                    (root/"runtime"/"RaArena.dll").write_bytes(b"changed")
                elif kind=="entry":
                    i["entrants"][OPP]["receipt"]["binarySha256"]="b"*64
                elif kind=="fixture":
                    i["fixture"]="unsupported"
                elif kind=="task":
                    i["tasks"][1]=i["tasks"][0]
                elif kind=="params":
                    i["nodes"]=99
                elif kind=="command":
                    i["ablate"]=["early-response"]
                    summary=read(b/"summary.json")
                    write(b/"summary.json",dict(summary,ablate=i["ablate"]))
                else:
                    summary=read(b/"summary.json")
                    for n,row in enumerate(summary["rows"]):
                        if kind=="result":
                            row["outcome"]="loss"
                        else:
                            row["tap_in_bytes"]+=1
                        write(b/f"{n:04d}"/"summary.json",row)
                    write(b/"summary.json",summary)
                write(file,i)
                pairs,audit = collect_league(a,b)
                self.assertFalse(pairs)
                self.assertIn(reason,audit["excluded"][0]["reason"])

    def test_cli_preserves_input_and_separates_holdout(self):
        a,b = (league_run(self.root,arm,(61,73)) for arm in ("off","new"))
        out=self.root/"trials"
        def fingerprints():
            return {f:league.sha(f) for f in (self.root/"runs").rglob("*") if f.is_file()}
        before=fingerprints()
        argv=["response_trials.py","--league-base",str(a),"--league-new",str(b),
              "--holdout-seeds","73","--out",str(out)]
        with patch("sys.argv",argv), patch("builtins.print"):
            self.assertEqual(main(),0)
        self.assertEqual(before,fingerprints())
        self.assertEqual(read(out/"audit.json")["accepted"],2)
        report=read(out/"search.json")
        self.assertEqual(report["coverage"]["train"]["pairs"],1)
        self.assertEqual(report["coverage"]["holdout"]["pairs"],1)


if __name__=="__main__":
    unittest.main()
