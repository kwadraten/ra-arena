"""Build audited early-response pairs from two real RA Arena runs per case.

From this directory (replace R with a directory under runs):
  python -B response_trials.py --train R/screen --holdout R/blind --out R/trials
  python -B response_trials.py --train R/run1 R/run2 --holdout-seeds 73 91 --out R/trials2
  python -B response_trials.py --league-base R/off --league-new R/on --holdout-seeds 73 --out R/trials3

The last form reads two completed league.py --tap --diagnostics runs in place.
Use --ablate early-response only on the same-build baseline. Supported stock
runs retain all hashed files under runtime/, ini/ or their own run directory.
Use native AI, registered entrants, or an unchanged Ares reference opponent.
Public mode, fixtures and unpinned opponents are unsupported.

Each --train/--holdout root contains MAP.base.OPP.SWAP.SEED and MAP.new.OPP.SWAP.SEED. Use
--base-arm off for MAP.off.* made by the new binary with --ablate early-response.
Each game must retain cfg.json, build.json (player, opponent, host, judge, rules,
art SHA-256), match/{manifest.json,results.jsonl,replays/round-1.json}, Ares
p.in/out[.gz] and candidate ares.jsonl. Never run a binary named by these files.

The verification here checks recorded hashes, verdict and the common Ares tap
prefix, not independent engine replay or equivalence of two different builds.
State labels use the last non-unknown response at most 128 frames before
or at the first differing order. Delayed effects may confound them.
No orders after the divergence are used to select or label an intervention.
Inspect audit.json for exclusions before interpreting search.json.
"""
import argparse
from collections import Counter, defaultdict
import gzip
from hashlib import sha256
import json
from pathlib import Path
import re

import league
from path_search import OUTCOME, check, first_difference, label, line, number, search, validate

ARMS = {"base": ["early-response"], "new": []}
STATES = {"unknown", "hold", "anti-foot", "anti-armor", "probe", "grow"}
SHA = re.compile("[a-f0-9]{64}")
GAME = re.compile(r"([\w-]+)\.([\w-]+)\.([\w-]+)\.([01])\.(0|[1-9]\d{0,19})")
LOGS = {"--tap", "--metrics", "--diagnostics", "--learn-log"}


def read(file, limit=2 << 20, **options):
    with file.open("rb") as stream:
        raw = stream.read(limit + 1)
    check(len(raw) <= limit, f"oversized {file.name}")
    doc = json.loads(raw.decode("utf-8-sig"), **options)
    check(isinstance(doc, dict), f"bad object in {file.name}")
    return doc


def digest(data):
    return sha256(json.dumps(data, sort_keys=True, allow_nan=False).encode()).hexdigest()


def normalize(args):
    check(isinstance(args, list) and all(map(label, args)), "bad Ares arguments")
    filtered, disabled, start = [], False, None
    check(args.count("--tap") == 1 and args.count("--diagnostics") == 1, "missing tap or diagnostics")
    it = iter(args)
    for token in it:
        if token in LOGS:
            path = next(it, "")
            check(path and not path.startswith("--"), "invalid logging path")
            filtered.append(token)
        elif token == "--response-from":
            value = next(it, "")
            check(start is None and re.fullmatch(r"[0-9]{1,10}", value)
                  and int(value) < 2**32, "bad response gate")
            start = int(value)
            filtered.extend([token, value])
        elif token == "--ablate":
            check(not disabled and next(it, "") == "early-response", "unexpected ablation")
            disabled = True
        else:
            filtered.append(token)
    return filtered, disabled, start or 0


def game(folder, opponent, seed, panel=None):
    m = folder/"match"
    options = {"object_pairs_hook":unique} if panel else {}
    man, result = read(m/"manifest.json",**options), read(m/"results.jsonl",**options)
    if panel is None:
        cfg, build = read(folder/"cfg.json"), read(folder/"build.json")
        tap = "p"
    else:
        cfg, build = panel.record(folder, man, result)
        tap = "ares.tap"
    outcome = league.verdict(result, opponent)
    check(outcome in OUTCOME and not any(result["platformStalls"]),
          f"unusable verdict {outcome}: {result.get('status')} {str(result.get('faults'))[:160]}")
    check(opponent != "native-brutal" or result["nativeBrutalVerified"] is True, "native proof")
    check(all(SHA.fullmatch(build[k]) for k in ("player","opponent","judge","host","rules","art")),
          "bad build digest")
    check(man["bots"]["ares"]["sha256"] == build["player"], "wrong Ares binary")
    if opponent in league.DIFFICULTY:
        check(build["opponent"] == build["host"], "wrong native host")
    else:
        check(man["bots"][opponent]["sha256"] == build["opponent"], "wrong opponent binary")
    if panel is None and opponent.startswith("entrant"):
        args = cfg["bots"][opponent]["args"]
        check(len(args) == 2 and args[0] == opponent and SHA.fullmatch(args[1]), "bad entrant pin")
    player = cfg["bots"]["ares"]
    check(player["kind"] == "exe" and player.pop("path"), "missing Ares executable")
    player["args"], disabled, start = normalize(player["args"])
    if panel:
        check(start == panel.info.get("response_from", 0), "league response gate mismatch")
    lineup = cfg["lineup"]
    check([p["bot"] for p in lineup] == ["ares", opponent] and cfg["repeats"] == 1,
          "unexpected lineup")
    settings = man["settings"]
    check(all(settings[k] == v for k,v in cfg.items() if k not in ("lineup","bots"))
          and len(settings["lineup"]) == 2
          and all(p.items() <= q.items() for p,q in zip(lineup, settings["lineup"])),
          "configuration differs from manifest")
    slots = {"p1": lineup[0]["waypoint"], "p2": lineup[1]["waypoint"]}
    check(result["waypoints"] == slots and slots["p1"] != slots["p2"], "seat mismatch")
    check(man["map"] == cfg["map"] and SHA.fullmatch(man["mapSha256"])
          and man["timingMode"] == "lockstep" and not man["ranked"]
          and not man["timing"]["noCpuLimit"], "uncontrolled match")
    check(seed == cfg["scenarioSeed"] == result["seed"] == man["rounds"][0]["seed"],
          "seed mismatch")
    end, cap, step = result["frames"][0], cfg["maxFrames"], cfg["intervalFrames"]
    check(number(end) and 0 < end <= cap and end == result["gameTimeFrames"]
          and (outcome != "timeout" or end == cap) and 0 < step <= 1024, "bad result frames")
    replay = read(m/"replays"/"round-1.json", 64 << 20)
    header, ticks = replay["header"], replay["ticks"]
    check(header["seed"] == seed and header["map_name"] == cfg["map"]
          and replay["startup"]["map_sha256"] == man["mapSha256"]
          and len(ticks) >= end and all(t["tick"] == i and number(t["state_hash"])
                                        for i,t in enumerate(ticks[:end], 1))
          and ticks[-1]["tick"] == end and ticks[-1]["state_hash"] == replay["ending"]["state_hash"]
          and f'{replay["ending"]["state_hash"]:016x}' == result["stateHash"], "replay mismatch")
    # The controller may receive an extra score-only tail in the referee
    # replay. Only regular decision steps belong in the own-seat recording.
    total = (end + step - 1) // step
    check(total == result["decisions"], "decision count mismatch")
    for ext in ("in", "out"):
        check(sum((folder/(tap+"."+ext+suffix)).is_file() for suffix in ("",".gz")) == 1,
              "missing or ambiguous tap")
    out = folder/(tap+".out")
    with (out.open("rb") if out.exists() else gzip.open(str(out)+".gz","rb")) as stream:
        for _ in range(total + 1):
            check(line(stream), "incomplete replies")
        check(line(stream) is None, "extra replies")
    frozen = build.pop("player")
    controls = digest([cfg, build, settings, man["timing"], man["mapSha256"], header])
    return dict(controls=controls, player=frozen, disabled=disabled, outcome=outcome, frames=end, start=start,
                step=step, seats=f'{slots["p1"]}-{slots["p2"]}', map=cfg["map"],
                opponent_hash=cfg["bots"][opponent]["args"][1] if panel is None and opponent.startswith("entrant")
                else build["opponent"], final=result["stateHash"],
                hashes=[row["state_hash"] for row in ticks[:end]])


def response(folder, frame, gate=0):
    state, since, previous = "unknown", None, -1
    if frame is not None:
        with (folder/"ares.jsonl").open("rb") as stream:
            while raw := stream.readline((4 << 20) + 1):
                check(len(raw) <= 4 << 20, "oversized diagnostic")
                doc = json.loads(raw)
                at, choice = doc["frame"], doc.get("response", "unknown")
                check(number(at) and previous < at <= frame and choice in STATES,
                      "invalid diagnostic clock or response")
                previous = at
                if choice != "unknown":
                    check(at >= gate, "diagnostic before response gate")
                    state, since = choice, at
                if at == frame:
                    break
        check(previous == frame, "missing diagnostic at divergence")
    # Avoid attributing a delayed, unrelated difference to a stale signal.
    if since is not None and frame - since > 128:
        return "unknown", None
    return state, since


def paired(left, right, opponent, seed, split, epoch, panels=None):
    a, b = (game(folder, opponent, seed, panel)
            for folder,panel in zip((left,right), panels or (None,None)))
    check(a["controls"] == b["controls"], "changed opponent, rules, lineup, arguments or budget")
    check(not b["disabled"] and a["disabled"] == (a["player"] == b["player"]),
          "expected a frozen older baseline or an exact same-build ablation")
    tap = "ares.tap" if panels else "p"
    frame, prefix, old, new = first_difference(left/tap, right/tap)
    if frame is None:
        check(a["final"] == b["final"], "identical actions but different final hash")
        check(a["hashes"] == b["hashes"], "different replay state prefix despite identical orders")
    else:
        check(frame >= a["start"], "divergence before response gate")
        check(frame % a["step"] == 0 and frame < min(a["frames"], b["frames"]), "off-clock branch")
        check(a["hashes"][:frame] == b["hashes"][:frame], "different replay state prefix")
    state, since = response(right, frame, a["start"])
    context = digest([a["controls"], a["player"], b["player"]])

    self_play = opponent in (*league.PLANNERS, "baseline") if panels else opponent in ("self","frozen")

    def arm(path, run, name, ids):
        return dict(id=str(path), arm=name, map=run["map"], seat=run["seats"],
                    seed=seed, context=context, opponent=opponent, self_play=self_play,
                    frame=frame, prefix=prefix, orders=ids, outcome=run["outcome"], frames=run["frames"],
                    player_sha256=run["player"], opponent_sha256=run["opponent_hash"],
                    final_hash=run["final"], verified=True, forfeit=False)

    pair = dict(split=split, round=epoch, state=state, response_frame=since, response_from=a["start"],
                comparison="ablation" if a["disabled"] else "frozen",
                base=arm(left,a,"base",old), candidate=arm(right,b,"new",new))
    return next(validate([pair], ARMS))


def collect(train, holdout=(), holdout_seeds=(), base_arm="base", epoch=0):
    check(base_arm != "new", "same arm twice")
    excluded, pairs, seen, builds = [], [], set(), set()
    # Never allow a holdout seed to enter training through a different root,
    # even if its reserved game is still missing a partner or was invalid.
    reserved = set(holdout_seeds)
    for root in holdout:
        for path in root.iterdir():
            match = GAME.fullmatch(path.name)
            if match and path.is_dir() and match[2] in (base_arm, "new"):
                reserved.add(int(match[5]))
    for partition, roots in (("train", train), ("holdout", holdout)):
        for root in roots:
            groups = defaultdict(dict)
            for path in sorted(root.iterdir()):
                if not path.is_dir():
                    continue
                match = GAME.fullmatch(path.name)
                if not match or match[2] not in (base_arm, "new"):
                    excluded.append(dict(paths=[str(path)], reason="unrecognised directory or arm"))
                    continue
                alias, arm, opponent, swap, seed = match.groups()
                groups[alias, opponent, swap, int(seed)][arm] = path
            for (_, opponent, _, seed), paths in groups.items():
                split = "holdout" if seed in holdout_seeds else partition
                try:
                    check(split == "holdout" or seed not in reserved, "training uses holdout seed")
                    check(len(paths) == 2, "missing partner")
                    p = paired(paths[base_arm], paths["new"], opponent, seed, split, epoch)
                    a,b = p["base"], p["candidate"]
                    key = a["map"], opponent, a["seat"], seed
                    check(key not in seen, "duplicate trial")
                    seen.add(key)
                    builds.add((a["player_sha256"], b["player_sha256"]))
                    pairs.append(p)
                except (ValueError, OSError, EOFError, TypeError, KeyError, IndexError, AttributeError) as error:
                    excluded.append(dict(paths=list(map(str,paths.values())), reason=str(error)))
    if len(builds) > 1:
        excluded.extend(dict(paths=[p["base"]["id"],p["candidate"]["id"]],
                             reason="mixed player builds, split panels") for p in pairs)
        pairs = []
    audit = dict(accepted=len(pairs), excluded=excluded, player_builds=sorted(builds),
                 states=Counter(p["state"] for p in pairs if p["base"]["frame"] is not None),
                 verification="Recorded results, hashes and own-seat tap prefix. No independent replay.")
    return pairs, audit


TASK = ("map","side","enemy_side","opponent","seed","swap","planner","free","style")
ERRORS = (ValueError, OSError, EOFError, TypeError, KeyError, IndexError, AttributeError)


def unique(items):
    obj = dict(items)
    check(len(obj) == len(items), "duplicate league metadata key")
    return obj


class LeagueRun:
    """Validate pinned league inputs once. Never execute a recorded command."""

    def __init__(self, root):
        root = self.root = root.resolve()
        i = self.info = read(root/"inputs.json", object_pairs_hook=unique)
        check(i["tap"] is True and i["fixture"] is None and not i["public_defender"]
              and i["interval"] == 16 and i["ablate"] in ([], ["early-response"]),
              "unsupported league mode, tap or ablation")
        if i["registry"] is not None or i["ablate"] or i["params"] or i["tune"]:
            check(SHA.fullmatch(i["registry"] or ""), "invalid registry")
        summary = read(root/"summary.json", 64 << 20, object_pairs_hook=unique)
        check(all(summary[k] == i[k] for k in ("ablate","seat","tune","judge_revision","shroud","fog_of_war")),
              "league summary settings mismatch")
        self.rows, self.games = summary["rows"], {}
        check(0 < len(i["tasks"]) == len(self.rows) <= 8192, "incomplete league summary")
        for n, task in enumerate(i["tasks"]):
            name,side,enemy,op,seed,swap,planner,free,style = task
            check(name in league.MAPS and planner in league.PLANNERS and style in league.STYLES
                  and type(swap) is bool and (i["seat"]=="both" or i["seat"]==("swap" if swap else "normal"))
                  and all(number(v) for v in (side,enemy,seed,free)) and max(side,enemy)<10 and free<=8
                  and (op in (*league.DIFFICULTY, *league.PLANNERS, "baseline")
                       or re.fullmatch("entrant[0-9]{2,5}",op) and op in i["entrants"]),
                  "unsupported league task or unpinned opponent")
            check(tuple(task) not in self.games, "duplicate league task")
            self.games[tuple(task)] = root/f"{n:04d}"
        check({p for p in root.iterdir() if p.is_dir() and not p.is_symlink()} == set(self.games.values()),
              "missing or unlisted league directories")

        # Restrict all input-directed hashing to known kinds of local assets.
        self.paths, frozen = {}, {}
        check(isinstance(i["sha256"],dict) and 5 <= len(i["sha256"]) <= 128, "missing league hashes")
        for key, value in i["sha256"].items():
            p = Path(key)
            name = p.stem if p.suffix == ".exe" else p.name
            check(SHA.fullmatch(value) and name not in frozen and p.is_absolute()
                  and p.resolve() == p and p.is_file(), "bad or missing league input")
            if name in ("ares-bot","params.json"):
                check(p.parent == root, "unfrozen player or params")
            else:
                check((p.is_relative_to(league.ROOT/"runtime") or p.is_relative_to(league.ROOT/"ini"))
                      and (name in ("RaArena","RaArena.dll","ra-arena-vera","ra-arena-vera-adaptive",
                                    "m2-baseline","baseline-bot") or p.suffix.lower() == ".ini"
                           or name.removesuffix(".json") in league.MAPS), "unsupported league asset")
            check(league.sha(p) == value, f"league input hash mismatch: {name}")
            self.paths[name], frozen[name] = key, value
        host, = (k for k in frozen if k in ("ra-arena-vera","ra-arena-vera-adaptive"))
        dll = Path(self.paths["RaArena"]).with_suffix(".dll")
        check((str(dll) if dll.exists() else None) == self.paths.get("RaArena.dll"),
              "untracked judge assembly")
        check(i["params"] == self.paths.get("params.json"), "params pin mismatch")
        self.build = dict(player=frozen.pop("ares-bot"),host=frozen[host],judge=frozen["RaArena"],
                          rules=frozen["rulesmd.ini"],art=frozen["artmd.ini"],assets=frozen,
                          revision=i["judge_revision"])
        if any(t[3] == "baseline" for t in self.games):
            baseline, = (value for k,value in frozen.items() if k in ("m2-baseline","baseline-bot"))
            file = root/f"baseline{league.EXE}"
            check(file.resolve() == file and league.sha(file) == baseline, "wrong baseline snapshot")
            self.baseline = baseline
        self.atlas = {}
        for name in {t[0] for t in self.games}:
            file = root/(name+".json")
            check(file.resolve() == file, "linked atlas")
            atlas = read(file, 16 << 20)
            check(atlas["schema"] == 1 and atlas["rules"] == self.build["rules"]
                  and SHA.fullmatch(atlas["source"]), "unverified atlas")
            self.atlas[name] = (atlas["source"],league.sha(file))

    def record(self, folder, man, result):
        i, n = self.info, int(folder.name)
        t = dict(zip(TASK,i["tasks"][n]))
        op, name = t["opponent"], t["map"]
        seats = i["waypoints"] or league.MAPS[name]
        seats = list(seats[::-1] if t["swap"] else seats)
        row = read(folder/"summary.json", object_pairs_hook=unique)
        check(row == self.rows[n] and row["index"] == n and row["code"] in (0,2)
              and all(row[k] == v for k,v in t.items()) and row["waypoints"] == seats
              and not row["faults"] and row["opponent_forfeit"] is False
              and row["hash"] == result["stateHash"] and row["frames"] == result["frames"][0]
              and row["outcome"] == league.verdict(result,op), "league task or result mismatch")
        cfg = read(folder/"config.json", object_pairs_hook=unique)
        expected = dict(map=name,scenarioSeed=t["seed"],rules="full",intervalFrames=i["interval"],
                        maxFrames=i["max_frames"],botMs=600,shroud=i["shroud"],fogOfWar=i["fog_of_war"],
                        startingCredits=i["starting_credits"],unitCount=i["units"],crates=i["crates"],
                        superweapons=i["superweapons"],shortGame=i["short_game"],mcvRedeploy=i["redeploy"],
                        lineup=[dict(bot="ares",side=t["side"],waypoint=seats[0]),
                                dict(bot=op,side=t["enemy_side"],waypoint=seats[1])])
        check(cfg.get("gameMode") == i["mode"] and all(cfg[k] == v for k,v in expected.items()),
              "league configuration mismatch")
        source, atlas_hash = self.atlas[name]
        check(man["mapSha256"] == source, "atlas map mismatch")
        for ext in ("in","out"):
            with (folder/f"ares.tap.{ext}.gz").open("rb") as tap:
                tap.seek(-4,2)
                size = row[f"tap_{ext}_bytes"]
                check(number(size) and size > 0 and int.from_bytes(tap.read(4),"little") == size % (1<<32),
                      "tap byte count mismatch")
        check((folder/"ares.jsonl").is_file(), "missing Ares diagnostics")
        bots = cfg["bots"]
        check(set(bots) == ({"ares"} if op in league.DIFFICULTY else {"ares",op}), "unexpected bot")
        build = dict(self.build,atlas=atlas_hash)
        if op in league.DIFFICULTY:
            build["opponent"] = build["host"]
        elif op.startswith("entrant"):
            entry = i["entrants"][op]
            check(entry["key"] == op and entry["state"] == "ready" and t["enemy_side"] in entry["sides"]
                  and set(bots[op]) == {"kind","path"} and bots[op]["kind"] == "cpp"
                  and Path(bots[op]["path"]).name == op
                  and man["bots"][op]["kind"] == "cpp", "unverified entrant")
            build["opponent"] = entry["receipt"]["binarySha256"]
        elif op == "baseline":
            build["opponent"] = self.baseline
        else:
            build["opponent"] = build["player"]
        for bot, spec in bots.items():
            if bot == op and op.startswith("entrant"):
                continue
            check(set(spec) == {"kind","path","args"} and spec["kind"] == man["bots"][bot]["kind"] == "exe",
                  "wrong bot kind")
            exe = str(self.root/f"baseline{league.EXE}") if bot=="baseline" else self.paths["ares-bot"]
            check(spec["path"] == exe, "unfrozen Ares")
            args = spec["args"]
            check(isinstance(args,list) and len(args) <= 256 and all(map(label,args)), "bad league flags")
            def values(flag):
                return [args[j+1] for j,v in enumerate(args) if v == flag]
            pins = {"--atlas":str(self.root/(name+".json")), "--metrics":str(folder/(bot+".tsv")),
                    "--params":None,"--tap":None,"--learn-log":None}
            if bot == "baseline":
                check(len(args)==5, "unexpected baseline flags")
            else:
                pins.update({"--rules":self.paths["rulesmd.ini"], "--art":self.paths["artmd.ini"],
                             "--diagnostics":str(folder/(bot+".jsonl")), "--planner":bot,
                             "--style":"balanced","--nodes":"192","--free":"4"})
            if bot == "ares":
                pins.update({"--tap":str(folder/"ares.tap"),"--params":i["params"],
                             "--learn-log":str(folder/"ares.learn.jsonl") if i["learn_log"] else None,
                             "--planner":t["planner"],"--style":t["style"],
                             "--free":str(t["free"]),"--nodes":str(i["nodes"])})
                check(values("--ablate") == i["ablate"] and values("--tune") == i["tune"],
                      "wrong league ablation or tuning")
            check(all(values(k) == ([] if v is None else [v]) for k,v in pins.items())
                  and args[args.index("--atlas")+2] == source+"-"+build["rules"]
                  and all(path in i["sha256"] for f in ("--layer","--terrain") for path in values(f)),
                  "league arguments or hashes mismatch")
            # Canonicalize only checked run-local paths. All remaining arguments
            # and the concrete assets stay in the shared comparison fingerprint.
            args[args.index("--atlas")+1] = atlas_hash
            if values("--params"):
                args[args.index("--params")+1] = build["assets"]["params.json"]
            if bot != "ares":
                spec["path"] = build["opponent"]
                for flag in ("--metrics","--diagnostics"):
                    if values(flag):
                        args[args.index(flag)+1] = bot
        return cfg, build


def collect_league(base, new, holdout_seeds=(), epoch=0):
    pairs, excluded = [], []
    audit = dict(accepted=0,excluded=excluded,player_builds=[],states=Counter(),
                 verification="Rehashed league inputs, recorded results, replay and own-seat prefix. No independent replay.")
    try:
        a,b = LeagueRun(base), LeagueRun(new)
        hashes = [p.build["player"] for p in (a,b)]
        audit["player_builds"].append(hashes)
        audit["inputs_sha256"] = [league.sha(p.root/"inputs.json") for p in (a,b)]
        check(hashes[0] != hashes[1] or a.info["registry"] == b.info["registry"], "registry mismatch")
    except ERRORS as error:
        excluded.append(dict(paths=[str(base),str(new)],reason=f"invalid league panel: {error}"))
        return pairs, audit
    for task in sorted(a.games.keys() | b.games.keys()):
        paths = [run.games[task] for run in (a,b) if task in run.games]
        try:
            check(len(paths)==2, "missing league partner")
            seed = task[4]
            split = "holdout" if seed in holdout_seeds else "train"
            p = paired(*paths,task[3],seed,split,epoch,(a,b))
            pairs.append(p)
            if p["base"]["frame"] is not None:
                audit["states"][p["state"]] += 1
        except ERRORS as error:
            excluded.append(dict(paths=list(map(str,paths)),reason=str(error)))
    audit["accepted"] = len(pairs)
    return pairs, audit


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for arg in ("--train","--holdout"):
        cli.add_argument(arg, nargs="+", type=Path, action="extend", default=[])
    cli.add_argument("--league-base",type=Path)
    cli.add_argument("--league-new",type=Path)
    cli.add_argument("--holdout-seeds", nargs="+", type=int, default=[])
    cli.add_argument("--out", type=Path, required=True)
    cli.add_argument("--base-arm", default="base")
    cli.add_argument("--round", type=int, default=0)
    cli.add_argument("--budget", type=int, default=8)
    args = cli.parse_args()
    if args.league_base or args.league_new:
        if not (args.league_base and args.league_new) or args.train or args.holdout or args.base_arm != "base":
            cli.error("use --league-base and --league-new together, without --train, --holdout or --base-arm")
        pairs, audit = collect_league(args.league_base,args.league_new,args.holdout_seeds,args.round)
    elif not args.train and not args.holdout:
        cli.error("supply a training or holdout root")
    else:
        pairs, audit = collect(args.train, args.holdout, args.holdout_seeds, args.base_arm, args.round)
    report = search(pairs, ARMS, args.budget)
    args.out.mkdir(parents=True, exist_ok=False)
    with (args.out/"pairs.jsonl").open("x", encoding="utf8") as f:
        for p in pairs:
            print(json.dumps(p,sort_keys=True), file=f)
    for name, value in (("arms", ARMS), ("audit",audit), ("search", report)):
        league.write(args.out/(name+".json"), value)
    print(f"accepted={len(pairs)} excluded={len(audit['excluded'])} audit={args.out/'audit.json'}")
    return 0 if pairs else 2


if __name__ == "__main__":
    raise SystemExit(main())
