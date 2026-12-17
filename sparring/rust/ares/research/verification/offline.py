"""Build an immutable input set and run paired, opt-in, offline Ares matches.
See OFFLINE.md. No cloud credentials, opponent files or saved games enter a bot.
"""
import argparse
import collections
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import asdict
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
from types import SimpleNamespace

from evolution import (BASE, TRAIN, UNSEEN, GENES, digest, holdout, population,
                       reward, scenarios, validate_genes)
from experiment import check, read
from screening import advance, long_cases, panel, screen
import league
import registry
from evolution import vera_cases
from league import ROOT, sha, write

# (challengers, retained, ten-country blocks, frames). The blind phase always
# uses a single, already committed challenger. No arm is adapted during a block.
SIZES = {
    "smoke": ((1, 0, 1, 512),),
    "vera": ((2, 0, 1, 60000),),
    "mini": ((4, 0, 1, 8192), (3, 1, 1, 14656), (1, 1, 2, 23040)),
    "standard": ((7, 0, 1, 12032), (5, 2, 2, 16128), (3, 2, 2, 23040), (2, 2, 2, 34560)),
    "long": ((4, 2, 3, 34560), (2, 2, 3, 51840)),
    "large": ((10, 0, 2, 12672), (6, 3, 2, 19456), (4, 2, 3, 25344), (2, 2, 3, 34560)),
}
BLIND = {"vera": (1, 60000), "long": (6, 64800), "smoke": (1, 512), "mini": (3, 23040), "standard": (3, 34560), "large": (6, 34560)}
STOCK = ("gamemd.exe", "ra2.mix", "ra2md.mix", "multimd.mix", "expandmd01.mix", "langmd.mix", "language.mix")


def atlas_name(name, seats):
    return f"{name}.{seats[0]}-{seats[1]}.json"


def prepare(a):
    """Only this offline preparation step needs the MIX reader."""
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
    from atlas import build, load_map
    pack = a.pack
    pack.mkdir(parents=True)
    (pack / "terrain").mkdir()
    for p, name in [(a.rules, "rulesmd.ini"), (a.art, "artmd.ini")]:
        shutil.copyfile(p, pack / name)
    maps = {}
    for name, poses in (TRAIN | UNSEEN).items():
        file = a.terrain / (name + ".json")
        terrain = read(file)
        raw = load_map(a.game / "multimd.mix", name)
        for pair in poses:
            atlas = build(raw, a.rules.read_bytes(), pair)
            check(atlas["source"] == terrain["source"] and atlas["rules"] == terrain["rules"]
                  and terrain["art_sha256"] == sha(a.art), f"stale terrain {name}")
            check(atlas["rules"] == sha(a.rules), f"stale rules {name}")
            write(pack / atlas_name(name, pair), atlas)
            maps[name] = atlas["source"]
        shutil.copyfile(file, pack / "terrain" / file.name)
    check(len(set(maps.values())) == len(maps), "identical train and test maps")
    files = {p.relative_to(pack).as_posix(): sha(p) for p in sorted(pack.rglob("*")) if p.is_file()}
    write(pack / "index.json", dict(maps=maps, files=files, stock={k: sha(a.game / k) for k in STOCK}))
    print(f"prepared {len(maps)} terrains, {sum(map(len, (TRAIN | UNSEEN).values()))} spawn pairs")


def checked_pack(pack, game):
    index = read(pack / "index.json")
    check(set(index["maps"]) == set(TRAIN) | set(UNSEEN), "changed map pool")
    check(len(set(index["maps"].values())) == len(index["maps"]), "holdout map collision")
    expected = {"rulesmd.ini", "artmd.ini"}
    for name, pairs in (TRAIN | UNSEEN).items():
        expected.add("terrain/" + name + ".json")
        for pair in pairs:
            path = atlas_name(name, pair)
            expected.add(path)
            meta = read(pack / path)
            check(meta["source"] == index["maps"][name] and meta["rules"] == index["files"]["rulesmd.ini"]
                  and sorted(map(int, meta["starts"])) == sorted(pair), "atlas mismatched")
    check(set(index["files"]) == expected and set(index["stock"]) == set(STOCK), "incomplete pack")
    for folder, files in [(pack, index["files"]), (game, index["stock"])]:
        for path, checksum in files.items():
            check(sha(folder / path) == checksum, f"file changed: {path}")
    return index


def validate(folder, c, swap, arm, row, index, *, fault=False):
    """Reject frame-budget, identity, provenance, map and perspective changes."""
    seats = list(c.seats[::-1] if swap else c.seats)
    cfg = read(folder / "config.json")
    result = read(folder / "match/results.jsonl")
    man = read(folder / "match/manifest.json")
    settings = man["settings"]
    actual = [(x["bot"], x["side"], x["waypoint"]) for x in settings["lineup"]]
    check(actual == [("ares", c.own, seats[0]), (c.opponent, c.enemy, seats[1])], "lineup drift")
    opts = cfg["bots"]["ares"]["args"]
    for k, v in (("style", arm.style), ("nodes", arm.nodes), ("planner", arm.planner),
                 ("free", arm.free)):
        check(opts.count("--" + k) == 1 and opts[opts.index("--" + k)+1] == str(v), "algorithm drift")
    check([opts[j+1] for j, x in enumerate(opts) if x == "--tune"] == [f"{k}={v}" for k, v in arm.tune]
          and "--ablate" not in opts and "--params" not in opts
          and "--director-tau" not in opts and "--director-seed" not in opts
          and "--tune" not in cfg["bots"].get(c.opponent, {}).get("args", []),
          "parameter leak")
    fixed = dict(intervalFrames=16, scenarioSeed=c.seed, shroud=c.shroud, rules="full",
                 maxFrames=c.frames, unitCount=c.units, startingCredits=c.credits, shortGame=True,
                 mcvRedeploy=True, fogOfWar=False, superweapons=False, gameMode="yr:battle", crates=False)
    check(all(settings[k] == v and cfg[k] == v for k, v in fixed.items()), "settings drift")
    check(man["map"] == c.map and man["mapSha256"] == index["maps"][c.map]
          and man["nativePaths"] and not man["ranked"] and man["timingMode"] == "lockstep"
          and not man["timing"]["noCpuLimit"], "arena settings drift")
    outcome = league.verdict(result, c.opponent)
    if fault:
        check(row.get("outcome") == outcome == "invalid" and result.get("status") == "forfeit"
              and result["seed"] == c.seed and result["frames"][0] == row["frames"]
              and 0 <= row["frames"] < c.frames and not any(result["platformStalls"])
              and isinstance(result.get("faults"), dict) and result["faults"]
              and set(result["faults"]) <= {"p1", "p2"}, "not a protocol forfeit")
        if league.is_opponent_forfeit(result, c.opponent):
            reason = result["faults"]["p2"]
            check(isinstance(reason, str) and bool(reason.strip()), "not a protocol forfeit")
        else:
            check(set(result["faults"].values()) == {"invalid_action"}, "not a protocol forfeit")
        return result
    check(outcome in ("win", "loss", "draw", "timeout") and outcome == row["outcome"]
          and result["seed"] == c.seed and result["frames"][0] == row["frames"]
          and 0 < row["frames"] <= c.frames and result["stateHash"] == row["hash"]
          and not any(result["platformStalls"]), "invalid or unstable match")
    check(outcome != "timeout" or row["frames"] == c.frames, "early timeout")
    if c.opponent == "native-brutal":
        check(result["nativeBrutalVerified"] is True, "native opponent not confirmed")
    elif c.opponent == "native-vera":
        check(result["nativeBrutalVerified"] is False and
              result["nativeAiProof"]["difficulty"] == "vera", "wrong VERA profile")
    return result


def rejected_game(folder, c, swap, arm, row, index, signature, i):
    result = validate(folder, c, swap, arm, row, index, fault=True)
    evidence = {name: sha(folder/name) for name in
                ("config.json", "summary.json", "match/manifest.json", "match/results.jsonl")}
    return dict(signature=signature, index=i, arm=arm.name, seed=c.seed, swap=swap,
                verified=False, outcome="invalid", score=None, frames=row["frames"],
                faults=result["faults"],
                opponent_forfeit=league.is_opponent_forfeit(result, c.opponent),
                evidence=evidence)


def verified(a, folder, row):
    """Independent engine replay. Nothing below is available to either seat."""
    match = folder / "match"
    snapshots = folder / "positions.jsonl"
    job = subprocess.run([str(a.host), "verify", "--ra2-dir", str(a.game),
                          "--config", str(match / "engine/round-1.json"),
                          "--replay", str(match / "replays/round-1.json"),
                          "--review-snapshots", str(snapshots)],
                         timeout=a.timeout, capture_output=True, text=True, errors="replace")
    message = job.stdout + job.stderr
    (folder / "verify.log").write_text(message, encoding="utf8")
    proof = re.search(r"verified hashes=(\d+) final_tick=(\d+) hash=([a-fA-F0-9]+)", message)
    check(job.returncode == 0 and proof and int(proof[1]) >= row["frames"]
          and int(proof[2]) == row["frames"] and int(proof[3], 16) == int(row["hash"], 16),
          f"replay diverged {folder}")
    tail = collections.deque(maxlen=5)
    with snapshots.open(encoding="utf8") as stream:
        for line in stream:
            snap = json.loads(line)
            check(not tail or tail[-1]["frame"] < snap["frame"], "unordered snapshots")
            tail.append(snap)
    check(tail and tail[-1]["frame"] == row["frames"], "wrong snapshot horizon")
    return list(tail)


def play(a, c, arm, swap, root, idx):
    path = a.pack / atlas_name(c.map, c.seats)
    args = SimpleNamespace(
        out=root, waypoints=c.seats, atlas_path=path, frozen=a.out / a.bot.name,
        maps={c.map: read(path)}, game=a.game, judge=a.judge, host=a.host,
        terrain=a.pack / "terrain", rules=a.pack / "rulesmd.ini", art=a.pack / "artmd.ini",
        frames=c.frames, units=c.units, credits=c.credits, shroud=c.shroud, nodes=arm.nodes,
        tune=[f"{k}={v}" for k, v in arm.tune], mode="yr:battle", timeout=a.timeout, trace=False,
        ablate=[], params=None, tap=False, learn_log=False, director_tau=0, director_seed=0,
        entry="adaptive", focus="adaptive", diagnostics=False, record_economy=False,
        public=False, public_defender=False, layer=[], redeploy=True, superweapons=False, crates=False,
        short_game=True, fog=False, fixture=None)
    task = (c.map, c.own, c.enemy, c.opponent, c.seed, swap, arm.planner, arm.free, arm.style)
    return league.play(args, (idx, task))


def seal(path, data):
    """Exclusive publication or identical content on resume."""
    if path.exists():
        check(digest(read(path)) == digest(data), f"immutable record changed: {path}")
    else:
        temp = path.with_suffix(".writing")
        with temp.open("w", encoding="utf8") as f:
            json.dump(data, f, sort_keys=True, ensure_ascii=False, indent=1, allow_nan=False)
        temp.replace(path)


EVIDENCE = ("config.json", "match/manifest.json", "match/results.jsonl",
            "match/replays/round-1.json", "match/engine/round-1.json", "positions.jsonl")


def evidence_for(folder):
    return {p: sha(folder / p) for p in EVIDENCE}


def cached(record, folder, signature):
    data = read(record)
    check(data["signature"] == signature and data["verified"] is True, "resume mismatch")
    check(data["evidence"] == evidence_for(folder), "cached evidence changed")
    result = read(folder / "match/results.jsonl")
    tail = collections.deque(maxlen=5)
    with (folder / "positions.jsonl").open(encoding="utf-8") as f:
        for line in f:
            tail.append(json.loads(line))
    check(data["hash"] == result["stateHash"] and tail[-1]["frame"] == data["frames"]
          and data["outcome"] == league.verdict(result, result["bots"]["p2"])
          and data["score"] == reward(data["outcome"], list(tail)), "cached result changed")
    return data


class Run:
    def __init__(self, a, index, identity):
        self.a, self.index, self.identity = a, index, identity
        self.end = time.monotonic() + a.minutes * 60

    def one(self, root, i, task):
        arm, c, swap = task
        start = time.monotonic()
        signature = digest([self.identity, asdict(c), asdict(arm), swap])
        record = root / "scores" / f"{i:04d}.json"
        if record.exists():
            return cached(record, root / f"{i:04d}", signature)
        if start >= self.end:
            raise TimeoutError("compute window exhausted, resume this run in the same directory")
        check(shutil.disk_usage(root).free >= 512 << 20, "insufficient free space")
        # Preserve incomplete attempts for diagnosis. An unverified match cannot
        # be silently replaced on a resume and never receives a fitness.
        folder = root / f"{i:04d}"
        if folder.exists():
            check((folder / "summary.json").is_file(), f"incomplete attempt: {folder}")
            row = read(folder / "summary.json")
        else:
            row = play(self.a, c, arm, swap, root, i)
        if row.get("outcome") == "invalid":
            res_path = folder / "match/results.jsonl"
            is_opp_forfeit = res_path.is_file() and league.is_opponent_forfeit(read(res_path), c.opponent)
            if self.a.size == "long" or is_opp_forfeit:
                rejected = rejected_game(folder, c, swap, arm, row, self.index, signature, i)
                (root / "faults").mkdir(exist_ok=True)
                seal(root / "faults" / record.name, rejected)
                return rejected
        check(row.get("outcome") in ("win", "draw", "loss", "timeout"), f"failed game: {folder}")
        result = validate(folder, c, swap, arm, row, self.index)
        tail = verified(self.a, folder, row)
        evidence = evidence_for(folder)
        score = dict(signature=signature, index=i, arm=arm.name, seed=c.seed, swap=swap,
                     hash=row["hash"], verified=True, outcome=row["outcome"],
                     score=reward(row["outcome"], tail), frames=row["frames"], evidence=evidence,
                     seconds=round(time.monotonic() - start, 2), simulation=row["seconds"],
                     orders=sum(row["orders"].values()), memory=row["memory"],
                     native=result.get("nativeAiProof"))
        seal(record, score)
        return score

    def block(self, name, arms, cases):
        root = self.a.out / name
        (root / "scores").mkdir(exist_ok=True, parents=True)
        tasks = [(arm, c, swap) for c in cases for swap in (False, True) for arm in arms]
        seal(root / "plan.json", dict(arms=list(map(asdict, arms)), cases=list(map(asdict, cases)),
                                      games=len(tasks)))
        shard_k, shard_n = getattr(self.a, "shard_pair", (0, 1))
        active = [(i, t) for i, t in enumerate(tasks) if i % shard_n == shard_k]
        rows = {}
        started = time.monotonic()
        with ThreadPoolExecutor(max_workers=self.a.jobs) as group:
            jobs = {group.submit(self.one, root, i, t): i for i, t in active}
            try:
                for fut in as_completed(jobs):
                    rows[jobs[fut]] = fut.result()
            except BaseException:
                for fut in jobs:
                    fut.cancel()
                raise
        if shard_n > 1:
            print(name, f"shard {shard_k}/{shard_n} done ({len(rows)} games)", round(time.monotonic() - started, 1), flush=True)
            return [rows[i] for i, _ in active]
        data = [rows[i] for i in range(len(tasks))]
        seal(root / "results.json", data)
        print(name, "verified", sum(r["verified"] for r in data), "of", len(data), "seconds", round(time.monotonic() - started, 1), flush=True)
        return data

    def train(self):  # The test block is never used to generate or select parents.
        a = self.a
        if a.size == "pilot":
            cases = scenarios(a.seed, 40, 2, 8192)
            rows = self.block("pilot", [BASE], cases)
            return dict(pilot=True, games=len(rows), seconds=sum(r["seconds"] for r in rows))
        if a.size == "probe":
            cases = scenarios(a.seed, 42, 1, 512)[:2]
            arms = [BASE, population(a.seed, 0, 2)[1]]
            rows = self.block("probe", arms, cases)
            return dict(probe=True, games=len(rows), verified=all(r["verified"] for r in rows))
        winners, block, games, offset = (), 0, 0, 0
        if a.size == "long" and a.screen is not None:
            winners, prior = screen(a.screen, a.seed, digest(self.index))
            seal(a.out/"screen.json", prior)
            block, offset = prior["next_block"], len(prior["stages"])
        verified_training = 0
        train_opponent_forfeits = 0
        n, horizon = BLIND[a.size]
        suite = vera_cases if a.size == "vera" else scenarios
        test = suite(a.seed, 0, n, horizon, blind=True)
        seal(a.out / "holdout.json", list(map(asdict, test)))
        seen = set()
        for iteration, (count, elite, blocks, frames) in enumerate(SIZES[a.size]):
            arms = population(a.seed, iteration + offset, count, winners, min(elite, len(winners)))
            design = long_cases if a.size == "long" else suite
            train = design(a.seed, block, blocks, frames)
            block += blocks
            check(not seen.intersection(c.seed for c in train), "reused training sample")
            seen.update(c.seed for c in train)
            name = f"train-{iteration}"
            rows = self.block(name, arms, train)
            games += len(rows)
            ranked, report = advance(arms, train, rows)
            scores = report["scores"]
            verified_training += report["audit"]["verified"]
            train_opponent_forfeits += report["audit"].get("opponent_forfeits", 0)
            winners = [arm for arm in ranked if arm != BASE]
            seal(a.out / name / "ranking.json", report)
            print("ranking", name, [(x.name, round(scores[x.name]["fitness"], 4))
                                    for x in ranked], flush=True)
        challenger = winners[0]
        check(not seen.intersection(c.seed for c in test), "reused validation sample")
        # Commit the single finalist before any blind match. Reopening a
        # completed session uses the identical candidate on the identical suite.
        final = dict(arm=asdict(challenger), flags=challenger.flags(), selected=ranked[0] != BASE,
                     baseline=asdict(BASE), training_games=games, identity=self.identity)
        seal(a.out / "frozen.json", final)
        rows = self.block("test", [BASE, challenger], test)
        arms, paired, valid, audit = panel([BASE, challenger], test, rows, blind=True)
        results = holdout(arms, paired, valid)
        has_holdout_fault = len(audit["faults"]) > audit.get("opponent_forfeits", 0)
        if has_holdout_fault or (verified_training + train_opponent_forfeits) != games:
            results["recommend_retest"] = False
        return dict(training_games=games, holdout_games=len(rows), games=games+len(rows),
                    verified=verified_training + audit["verified"], holdout_audit=audit,
                    challenger=final, evaluation=results, recommended=bool(
                        final["selected"] and results["recommend_retest"]))


def schedule(size):
    if size in ("pilot", "probe"):
        return dict(games=40 if size == "pilot" else 8, purpose=size)
    train = [dict(challengers=n, retain=e, frames=f, games=(n+1)*20*b)
             for n, e, b, f in SIZES[size]]
    blind = BLIND[size][0] * (80 if size == "vera" else 40)
    plan = dict(training=train, blind=blind, blind_frames=BLIND[size][1],
                games=blind+sum(t["games"] for t in train))
    if size == "vera":
        plan.update(training_opponents=["native-vera"],
                    blind_opponents=["native-vera", "native-brutal"],
                    requires="separately verified Adaptive and Hard commander build",
                    diagnostic_only=True)
    if size == "long":
        plan["training_overrides"] = {"XMP32S8.MAP": 86400}
    return plan


def parse(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["plan", "prepare", "run"])
    parser.add_argument("--pack", type=Path)
    parser.add_argument("--screen", type=Path, help="two training rounds of a large run, long only")
    parser.add_argument("--game", type=Path, default=ROOT / "runtime/yr")
    parser.add_argument("--terrain", type=Path, default=league.HOME / "terrain")
    parser.add_argument("--rules", type=Path, default=ROOT / "ini/rulesmd.ini")
    parser.add_argument("--art", type=Path, default=ROOT / "ini/artmd.ini")
    for key in ("out", "judge", "host", "bot"):
        parser.add_argument("--" + key, type=Path)
    parser.add_argument("--seed", type=int, default=637211)
    parser.add_argument("--size", choices=("probe", "pilot", *SIZES), default="standard")
    parser.add_argument("--allow-training", action="store_true")
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--jobs", type=int, default=1, choices=range(1, 49))
    parser.add_argument("--shard", default="0/1", help="multi-VPS shard k/N (0 <= k < N)")
    parser.add_argument("--timeout", type=int, default=1200)
    parser.add_argument("--minutes", type=int, default=180)
    a = parser.parse_args(argv)
    for k, v in vars(a).items():
        if isinstance(v, Path):
            setattr(a, k, v.resolve())
    check(0 < a.seed <= 100_000_000 and 0 < a.minutes <= 1440
          and 30 <= a.timeout <= 3600, "invalid run limits")
    parts = a.shard.split("/")
    check(len(parts) == 2 and parts[0].isdigit() and parts[1].isdigit(), "bad --shard k/N")
    sk, sn = int(parts[0]), int(parts[1])
    check(sn >= 1 and 0 <= sk < sn, "invalid --shard bounds")
    a.shard_pair = (sk, sn)
    check(not a.screen or a.command == "run" and a.size == "long" and a.screen.is_dir(),
          "screen requires long training and an existing screen directory")
    if a.command != "plan":
        check(a.pack, "pack directory missing")
    if a.command == "run":
        check(a.allow_training and a.out, "explicit --allow-training and --out required")
        check(all(p and p.is_file() for p in (a.judge, a.host, a.bot)), "missing binaries")
        check(not a.out.exists() if not a.resume else (a.out / "run.json").exists(),
              "choose a new --out or --resume an initialized session")
    return a


def main(argv=None):
    a = parse(argv)
    spec = dict(schema=1, seed=a.seed, size=a.size, plan=schedule(a.size),
                train=TRAIN, holdout=UNSEEN, interval=16, genes=GENES)
    if a.command == "plan":
        print(json.dumps(spec, indent=2))
        return
    if a.command == "prepare":
        prepare(a)
        return
    index = checked_pack(a.pack, a.game)
    binaries = dict(bot=sha(a.bot), judge=sha(a.judge), host=sha(a.host))
    dll = a.judge.with_suffix(".dll")
    if dll.is_file():
        binaries["dll"] = sha(dll)
    code = {s: sha(Path(__file__).with_name(s)) for s in
            ("offline.py", "evolution.py", "league.py", "experiment.py", "openings.py",
             "screening.py", "registry.py")}
    reg = registry.load(a.bot)
    validate_genes(reg)
    if a.screen:
        spec["screen"] = digest(read(a.screen / "run.json"))
    tag = a.judge.parent / "commit.txt"
    manifest = dict(**spec, index=index, binaries=binaries, code=code, registry=reg.digest,
                    judge_base=tag.read_text().strip() if tag.is_file() else None)
    a.out.mkdir(exist_ok=a.resume, parents=True)
    seal(a.out / "run.json", manifest)
    frozen = a.out / a.bot.name
    if not frozen.exists():
        shutil.copy(a.bot, frozen)
    check(sha(frozen) == binaries["bot"], "frozen executable changed")
    summary = Run(a, index, digest(manifest)).train()
    check(sha(frozen) == binaries["bot"] and sha(a.host) == binaries["host"]
          and sha(a.judge) == binaries["judge"]
          and (not binaries.get("dll") or sha(dll) == binaries["dll"]), "runtime changed")
    check(summary["games"] == spec["plan"]["games"], "schedule mismatch")
    seal(a.out / "summary.json", summary)
    print("verified games", summary.get("verified", summary["games"]), "recommended", summary.get("recommended"), flush=True)


if __name__ == "__main__":
    main()
