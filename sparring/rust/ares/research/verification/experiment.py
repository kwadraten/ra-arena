"""Paired offline Ares evaluation. No games without --run --allow-training."""
import argparse
from collections import Counter, defaultdict
from dataclasses import asdict, dataclass
from hashlib import sha256
from itertools import product
import json
import math
from pathlib import Path
import re
import subprocess
import sys

import league
import registry

ROOT = league.ROOT
VALID = ("win", "loss", "draw", "timeout")
OUTCOMES = (*VALID, "error", "invalid", "unverified")
EVENTS = ("opportunities", "triggered", "submitted", "verified", "effects", "interrupted")
LIMIT = 8192
KEY = ("map", "side", "enemy_side", "opponent", "seed", "swap", "shroud")


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def _is_opp_forfeit(row):
    return bool(row.get("opponent_forfeit")) and row.get("outcome") == "invalid"


def read(path, limit=32 << 20):
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    check(len(data) <= limit, f"oversized {path}")
    return json.loads(data.decode("utf-8-sig"))


@dataclass(frozen=True)
class Arm:
    name: str = "base"
    planner: str = "asymmetric"
    style: str = "balanced"
    free: int = 4
    nodes: int = 192
    ablate: tuple = ()
    tune: tuple = ()

    def flags(self):
        return ["--planner", self.planner, "--style", self.style, "--free", str(self.free),
                "--nodes", str(self.nodes),
                *(x for tag in self.ablate for x in ("--ablate", tag)),
                *(x for k, v in self.tune for x in ("--tune", f"{k}={v}"))]


def parse_arm(spec, reg=None):
    check(len(spec) <= 512, "candidate too long")
    name, *fields = spec.split(",")
    check(re.fullmatch("[a-z][a-z0-9_-]{0,31}", name) and name != "base", "bad candidate name")
    opts, tune, off = {}, {}, []
    for item in fields:
        k, _, v = item.partition("=")
        check(v and k not in opts and k not in tune, f"bad field {item}")
        if k == "ablate":
            check(re.fullmatch("[a-z][a-z0-9-]{0,63}", v) and v not in off, f"bad ablation {v}")
            if reg:
                check(v in reg.modules, f"bad ablation {v}")
            off.append(v)
        elif k in ("planner", "style"):
            check(v in (league.PLANNERS if k == "planner" else league.STYLES), f"bad {item}")
            opts[k] = v
        elif k in ("free", "nodes"):
            low, high = dict(free=(0, 8), nodes=(0, 4096))[k]
            check(re.fullmatch("[0-9]{1,4}", v) and low <= int(v) <= high, f"out of bounds {item}")
            opts[k] = int(v)
        else:
            check(re.fullmatch("[a-z][a-z0-9_.]{0,63}", k) and re.fullmatch("-?[0-9]{1,9}", v),
                  f"bad {item}")
            if reg:
                check(k in reg.params, f"bad {item}")
                low, high = reg.bounds(k)
                check(low <= int(v) <= high, f"out of bounds {item}")
            tune[k] = int(v)
    arm = Arm(name, ablate=tuple(sorted(off)), tune=tuple(sorted(tune.items())), **opts)
    if reg:
        reg.check_tune(arm.tune)
    return arm


def parse(argv, reg=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path)
    p.add_argument("--run", action="store_true")
    p.add_argument("--allow-training", action="store_true")
    p.add_argument("--judge-revision")
    p.add_argument("--train-seed", type=int, nargs="+", required=True)
    p.add_argument("--holdout-seed", type=int, nargs="+", required=True)
    p.add_argument("--candidate", action="append", required=True)
    p.add_argument("--map", choices=league.MAPS, nargs="+", default=["PCOFDUNE.MAP"])
    p.add_argument("--side", type=int, choices=range(10), nargs="+", default=[6])
    p.add_argument("--enemy-side", type=int, choices=range(10), nargs="+", default=[0])
    p.add_argument("--opponent", nargs="+", choices=[*league.DIFFICULTY, *league.PLANNERS],
                   default=["native-brutal"])
    p.add_argument("--frames", type=int, default=60000)
    p.add_argument("--jobs", type=int, choices=range(1, 33), default=1)
    p.add_argument("--timeout", type=int, default=1200)
    for k in ("host", "judge", "game", "bot", "terrain", "rules", "art"):
        p.add_argument("--" + k, type=Path)
    p.add_argument("--redeploy", action=argparse.BooleanOptionalAction, default=True)
    for k in ("superweapons", "fog", "trace"):
        p.add_argument("--" + k, action="store_true")
    a = p.parse_args(argv)
    for xs in (a.map, a.side, a.enemy_side, a.opponent, a.train_seed, a.holdout_seed):
        check(len(xs) == len(set(xs)) and len(xs) <= 256, "duplicate or oversized axis")
    check(not set(a.train_seed).intersection(a.holdout_seed), "seed leakage")
    check(all(0 < s < 2**31 for s in a.train_seed + a.holdout_seed), "invalid seed")
    check(160 <= a.frames <= 200000 and not a.frames % 16, "invalid frames")
    check(1 <= a.timeout <= 7200, "invalid timeout")
    check(len(a.candidate) <= 32, "too many candidates")
    arms = [Arm(), *(parse_arm(c, reg) for c in a.candidate)]
    check(len(set(x.name for x in arms)) == len(arms), "duplicate name")
    check(len(set(tuple(x.flags()) for x in arms)) == len(arms), "duplicate configuration")
    count = 4 * len(a.map) * len(a.side) * len(a.enemy_side) * len(a.opponent)
    a.games = count * (len(a.train_seed) * len(arms) + 2 * len(a.holdout_seed))
    check(a.games <= LIMIT, f"more than {LIMIT} games")
    if a.run:
        check(a.allow_training and a.out, "require --allow-training and --out")
        check(re.fullmatch("[0-9a-f]{40}", a.judge_revision or ""), "pin main judge revision")
        a.out = a.out.resolve()
        check(a.out.is_relative_to((ROOT / "runs").resolve()) and not a.out.exists()
              and a.out != (ROOT / "runs").resolve(), "use fresh subdirectory of runs")
        reg = reg or registry.load(a.bot or league.HOME / "target/fast/ares-bot.exe")
    a.registry = reg.digest if reg else None
    if reg:
        for arm in arms:
            reg.check_ablate(arm.ablate)
            reg.check_tune(arm.tune)
    return a, arms


def keys(a, seeds, shroud):
    return set(product(a.map, a.side, a.enemy_side, a.opponent, seeds, (False, True), [shroud]))


def command(a, arm, seeds, shroud, out):
    args = [sys.executable, "-B", str(Path(league.__file__).resolve()), "--out", str(out),
            "--seat", "both", "--shroud" if shroud else "--no-shroud", "--diagnostics",
            "--seed", *map(str, seeds), "--map", *a.map, "--side", *map(str, a.side),
            "--enemy-side", *map(str, a.enemy_side), "--opponent", *a.opponent,
            "--frames", str(a.frames), "--timeout", str(a.timeout), "--jobs", str(a.jobs),
            *arm.flags()]
    for k in ("host", "judge", "game", "bot", "terrain", "rules", "art"):
        if value := getattr(a, k):
            args.extend(("--" + k, str(value.resolve())))
    return args + ["--" + k for k in ("superweapons", "redeploy", "fog", "trace") if getattr(a, k)]


def preflight(a):
    judge = a.judge or league.HOME / "judge-main/RaArena.exe"
    with (judge.parent / "commit.txt").open("rb") as f:
        revision = f.read(128)
    check(len(revision) < 128 and revision.decode("ascii").strip() == a.judge_revision,
          "expected pinned judge before starting games")

def validate_config(cfg, key, arm, a):
    name, side, enemy, foe, seed, swap, shroud = key
    seats = league.MAPS[name][::-1] if swap else league.MAPS[name]
    expected = dict(map=name, intervalFrames=16, maxFrames=a.frames, scenarioSeed=seed,
                    shroud=shroud, fogOfWar=a.fog, superweapons=a.superweapons,
                    mcvRedeploy=a.redeploy, shortGame=True, repeats=1, rules="full",
                    lineup=[dict(bot="ares", side=side, waypoint=seats[0]),
                            dict(bot=foe, side=enemy, waypoint=seats[1])])
    check(all(cfg[k] == v for k, v in expected.items()), f"config mismatch {key}")
    for bot, expected_arm in [("ares", arm), (foe, Arm(planner=foe))]:
        if bot in league.DIFFICULTY:
            continue
        flags = cfg["bots"][bot]["args"]
        check(isinstance(flags, list) and len(flags) <= 256, "bad bot flags")
        want = expected_arm.flags()
        for flag in ("--planner", "--style", "--free", "--nodes", "--ablate", "--tune"):
            def values(items):
                return sorted(items[i+1] for i, v in enumerate(items) if v == flag)
            check(values(flags) == values(want), f"flag mismatch {bot} {flag}")


def digest_manifest(info, a, shroud):
    check(info["judge_revision"] == a.judge_revision, "judge revision changed")
    check(info["shroud"] is shroud and info["fog_of_war"] is a.fog, "visibility mismatch")
    hashes = info["sha256"]
    check(isinstance(hashes, dict) and 3 <= len(hashes) <= 128 and
          all(re.fullmatch("[0-9a-f]{64}", h) for h in hashes.values()), "bad input hashes")
    normalized = {Path(k).name: v for k, v in hashes.items()}
    return sha256(json.dumps(normalized, sort_keys=True).encode()).hexdigest()


def provenance(out, a, shroud, arm):
    info = read(out / "inputs.json")
    check(info["seat"] == "both" and info["interval"] == 16 and info["max_frames"] == a.frames
          and info["nodes"] == arm.nodes and sorted(info["ablate"]) == list(arm.ablate)
          and sorted(info["tune"]) == [f"{k}={v}" for k, v in arm.tune], "wrong experiment arm")
    inputs = [digest_manifest(info, a, shroud)]
    for name in a.map:
        inputs.append(league.sha(out / (name + ".json")))
    inputs.extend(league.sha(Path(p)) for p in (__file__, league.__file__))
    return sha256("".join(inputs).encode()).hexdigest()


def index_rows(rows, expected, arm, shroud):
    result = {}
    check(len(rows) == len(expected), "missing or surplus results")
    for i, r in enumerate(rows):
        key = tuple(r[k] for k in KEY[:-1]) + (shroud,)
        check(type(r["swap"]) is bool and all(type(r[k]) is int for k in ("index", "seed", "side", "enemy_side"))
              and r["index"] == i and key in expected and key not in result, f"unexpected row {i}: {key}")
        check((r["planner"], r["free"], r["style"]) == (arm.planner, arm.free, arm.style),
              f"wrong arm {key}")
        check(r["outcome"] in OUTCOMES, f"unrecognized outcome {key}")
        result[key] = r
    return result


def collect(a, arms, seeds, stage, pinned=None):
    data = {}
    for i, arm in enumerate(arms):
        indexed = {}
        for shroud in (False, True):
            out = a.out / f"{stage}-{i:02d}-shroud{int(shroud)}"
            argv = command(a, arm, seeds, shroud, out)
            league.write(out.with_suffix(".json"), argv)
            preflight(a)
            job = subprocess.run(argv, cwd=ROOT, check=False)
            check(job.returncode in (0, 1) and (out / "summary.json").is_file(),
                  f"league failed {out}")
            fingerprint = provenance(out, a, shroud, arm)
            if pinned is None:
                pinned = fingerprint
            check(pinned == fingerprint, f"changed binaries or rules: {out}")
            rows = index_rows(read(out / "summary.json")["rows"], keys(a, seeds, shroud), arm, shroud)
            for key, row in rows.items():
                folder = out / f"{row['index']:04d}"
                validate_config(read(folder / "config.json", 1 << 20), key, arm, a)
                if row["outcome"] in VALID:
                    raw = read(folder / "match/results.jsonl", 4 << 20)
                    check(row["code"] in (0, 2) and league.verdict(raw, row["opponent"]) == row["outcome"],
                          f"unconfirmed outcome {folder}")
                elif _is_opp_forfeit(row):
                    raw = read(folder / "match/results.jsonl", 4 << 20)
                    check(row["code"] in (0, 2) and league.verdict(raw, row["opponent"]) == "invalid"
                          and league.is_opponent_forfeit(raw, row["opponent"]),
                          f"unconfirmed opponent forfeit {folder}")
            check(job.returncode == 0 or any(r["outcome"] not in VALID for r in rows.values()),
                  f"unexplained league failure {out}")
            indexed.update(rows)
        data[arm.name] = indexed
    return data, pinned


def event_role(k):
    if k in ("submitted", "interrupted", "opportunities", "verified", "triggered", "effects"):
        return k
    if k.endswith(("_claim", "_selected", "_attempt", "_order")):
        return "trigger"
    if k.endswith(("_interrupted", "_lost", "_abort", "_gap", "_unconfirmed", "_expired")):
        return "interruption"
    if k in {"skill_tank_sheltered", "skill_garrison_added", "skill_capture_observed",
             "skill_rank_increased", "skill_repair_hp_up", "skill_mcv_redeployed",
             "skill_miner_emptied", "skill_evasion_offset_observed", "skill_preserve_moved",
             "skill_mobility_offer_returned", "skill_sortie_target_hp_down",
             "skill_sortie_return_offset"}:
        return "observed_state_change"
    return "unclassified"


def stats(rows):
    counts = Counter(r["outcome"] for r in rows)
    valid = sum(counts[k] for k in VALID)
    opponent_forfeits = sum(1 for r in rows if _is_opp_forfeit(r))
    events, coverage, with_event = Counter(), Counter(), Counter()
    for r in rows:
        if r["outcome"] not in VALID:
            continue
        bucket = r.get("diags", {})
        check(isinstance(bucket, dict) and len(bucket) <= 512, "bad diagnostics")
        for k, n in bucket.items():
            if k in EVENTS or k.startswith("skill_"):
                check(type(n) is int and 0 <= n <= 10**12 and len(k) <= 96, f"bad event {k}")
                events[k] += n
                coverage[k] += 1
                with_event[k] += int(n > 0)
    return dict(attempts=len(rows), valid=valid, excluded=len(rows)-valid,
                opponent_forfeits=opponent_forfeits,
                outcomes={k: counts[k] for k in OUTCOMES},
                win_rate=counts["win"]/valid if valid else None,
                descriptive_wilson95=league.interval(counts["win"], valid),
                diagnostics={k: dict(role=event_role(k), total=v, reported_games=coverage[k],
                                     positive_games=with_event[k])
                             for k, v in sorted(events.items())})


def compare(base, other):
    check(base.keys() == other.keys() and base, "incomplete pairing")
    changes = Counter()
    clusters = defaultdict(list)
    for k, row in base.items():
        lhs, rhs = row["outcome"], other[k]["outcome"]
        if lhs not in VALID or rhs not in VALID:
            changes["excluded"] += 1
            if (lhs in VALID or _is_opp_forfeit(row)) and (rhs in VALID or _is_opp_forfeit(other[k])):
                changes["opponent_forfeits"] += 1
            continue
        d = int(rhs == "win") - int(lhs == "win")
        changes[{1: "gained", -1: "lost", 0: "same_win_indicator"}[d]] += 1
        clusters[k[4]].append(d)
    n = len(base) - changes["excluded"]
    delta = (changes["gained"] - changes["lost"]) / n if n else None
    ci = None
    if not changes["excluded"]:
        check(len({len(v) for v in clusters.values()}) == 1, "unequal cluster sizes")
        margin = math.sqrt(2 * math.log(40) / len(clusters))
        ci = [max(-1, delta - margin), min(1, delta + margin)]
    only_opp = bool(changes["excluded"] and changes["opponent_forfeits"] == changes["excluded"])
    return dict(pairs=n, counts=dict(changes), seed_clusters=len(clusters), delta_win=delta,
                seed_hoeffding95=ci, opponent_forfeits=changes["opponent_forfeits"],
                excluded_only_opponent_forfeits=only_opp)


def report(data):
    def segment(keys):
        subset = {name: {k: rows[k] for k in keys} for name, rows in data.items()}
        return {name: dict(stats=stats(list(rows.values())), paired=compare(subset["base"], rows))
                for name, rows in subset.items()}
    base = data["base"]
    check(all(r.keys() == base.keys() for r in data.values()), "unpaired arm")
    out = {"all": segment(base.keys())}
    for j, label in enumerate(KEY):
        if label != "seed":
            out[label] = {str(v): segment([k for k in base if k[j] == v])
                          for v in sorted({k[j] for k in base})}
    return out


def choose(arms, data):
    """One predeclared challenger. Never promote an ablation to the policy."""
    for rows in data.values():
        for r in rows.values():
            check(r["outcome"] in VALID or _is_opp_forfeit(r), "invalid train cells; do not select")
    forfeit_keys = {k for rows in data.values() for k, r in rows.items() if _is_opp_forfeit(r)}
    valid_keys = [k for k in data[arms[0].name] if k not in forfeit_keys]
    check(valid_keys, "invalid train cells; do not select")
    def score(arm):
        counts = Counter(data[arm.name][k]["outcome"] for k in valid_keys)
        return counts["win"], -counts["loss"], -counts["timeout"]
    tunable = [x for x in arms[1:] if not x.ablate]
    challenger = max(tunable or arms[1:], key=score)
    policy = challenger if tunable and score(challenger) > score(arms[0]) else arms[0]
    return challenger, policy


def execute(a, arms, runner=collect):
    spec = dict(schema=1, games=a.games, interval=16, shroud=[False, True], seat="both",
                arms=list(map(asdict, arms)), options={k: str(v) if isinstance(v, Path) else v
                                                      for k, v in vars(a).items()})
    if not a.run:
        print(json.dumps(spec, indent=2))
        return
    check(a.allow_training, "offline training not authorized")
    check(not set(a.train_seed).intersection(a.holdout_seed), "seed leakage")
    a.out.mkdir(parents=True, exist_ok=False)
    league.write(a.out / "plan.json", spec)
    train, pinned = runner(a, arms, a.train_seed, "train")
    league.write(a.out / "train.json", report(train))
    challenger, policy = choose(arms, train)
    lock = a.out / "locked.json"
    league.write(lock, dict(schema=1, inputs=pinned, plan=league.sha(a.out / "plan.json"),
                            training=league.sha(a.out / "train.json"), challenger=asdict(challenger),
                            policy_table=[dict(scope="global", options=asdict(policy))]))
    frozen = league.sha(lock)
    holdout, identity = runner(a, [arms[0], challenger], a.holdout_seed, "holdout", pinned)
    check(league.sha(lock) == frozen and identity == pinned, "changed policy or environment")
    result = report(holdout)
    complete = (
        all(v["stats"]["excluded"] == v["stats"]["opponent_forfeits"] for v in result["all"].values())
        and all(v["paired"]["pairs"] >= 1 for v in result["all"].values())
    )
    league.write(a.out / "holdout.json", dict(lock=frozen, complete=complete, results=result))
    check(complete, "invalid holdout cells; result incomplete")
    print(json.dumps(result["all"], indent=2))


if __name__ == "__main__":
    try:
        execute(*parse(sys.argv[1:]))
    except (ValueError, OSError, KeyError, TypeError, IndexError) as error:
        sys.exit(f"experiment failed: {error}")
