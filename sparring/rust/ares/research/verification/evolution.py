"""Deterministic, paired evolutionary search. All learning is external to Ares."""
from collections import Counter, defaultdict
from dataclasses import dataclass, replace
from hashlib import sha256
import json
from math import ceil, isfinite
from random import Random
from statistics import fmean

import experiment
from experiment import Arm, check
from league import STYLES

# Reversed order is applied by the runner for the other leg of each pair.
TRAIN = {
    "PCOFDUNE.MAP": ((0, 1),),
    "TOUROFEGYPT.MAP": ((1, 4), (0, 5), (2, 3)),
    "XMP32S8.MAP": ((0, 6), (1, 3), (4, 7), (0, 2)),
    "XMP03T4.MAP": ((0, 2), (1, 3), (0, 1)),
    "XMP05T4.MAP": ((0, 3), (1, 2), (0, 2)),
    "XMP15S4.MAP": ((0, 2), (1, 3), (2, 3)),
}
UNSEEN = {
    "XHAILMARY.MAP": ((0, 1),),
    "XTN04T2.MAP": ((0, 1),),
    "XMP20T6.MAP": ((0, 5), (1, 2), (3, 4)),
}
BASE = Arm(nodes=96)
# Never make an ablation, opponent ID, map name, budget or seed a gene.
GENES = {
    "style": STYLES,
    "kiting.speed_margin_pct": (1, 5, 10, 20, 30, 50),
    "kiting.range_margin_pct": (1, 5, 10, 15, 25, 50),
    "armor_line.pack_count": (3, 4, 5, 6, 8),
    "armor_line.pack_radius": (2, 3, 4, 5, 6, 7),
    "armor_line.support_radius": (8, 12, 16, 20, 22, 24, 28, 32),
    "posture.rad_return_pct": (5, 10, 15, 25, 40, 60),
    "campaign.push_offset": (-2, -1, 0, 1, 2, 3),
    "economy.reserve_calm": (600, 900, 1200, 1500, 1800, 2200),
    "campaign.raid_share_pct": (0, 10, 15, 20, 25, 30, 35, 40),
    "operations.caution_pct": (40, 65, 85, 100, 115, 140, 165, 190),
    "fronts.gate_risk_pct": (40, 65, 85, 100, 115, 140, 165, 190),
    "intercept.missile_layers": (1, 2, 3, 4),
    "timing.gate_discount_cap_pct": (10, 18, 24, 28, 30),
    "reactions.cvar_risk_pct": (10, 25, 40, 60, 80),
    "director.aggression_pct": (75, 90, 100, 115, 130),
}
DEFAULT = {"style": "balanced", "campaign.push_offset": 0,
           "economy.reserve_calm": 1200, "campaign.raid_share_pct": 25,
           "operations.caution_pct": 100, "fronts.gate_risk_pct": 100,
           "intercept.missile_layers": 2, "timing.gate_discount_cap_pct": 28,
           "reactions.cvar_risk_pct": 40, "director.aggression_pct": 100,
           "kiting.speed_margin_pct": 1, "kiting.range_margin_pct": 1,
           "armor_line.pack_count": 4, "armor_line.pack_radius": 4,
           "armor_line.support_radius": 22, "posture.rad_return_pct": 15}


def validate_genes(reg):
    """Fail before any game if the frozen binary's registry drifted."""
    check(set(GENES["style"]) <= set(reg.styles), "style drift")
    for k, choices in GENES.items():
        if k == "style":
            continue
        check(k in reg.params, f"unknown gene {k}")
        low, high = reg.bounds(k)
        check(all(low <= v <= high for v in choices), f"gene out of bounds {k}")
        check(reg.default(k) == DEFAULT[k], f"gene default drift {k}")


def digest(obj):
    data = json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return sha256(data.encode()).hexdigest()


@dataclass(frozen=True)
class Case:
    map: str
    seats: tuple[int, int]
    own: int
    enemy: int
    opponent: str
    seed: int
    shroud: bool
    frames: int
    credits: int
    units: int


def scenarios(seed, first, count, frames, blind=False):
    """One block contains all ten countries. Map, enemy and visibility rotate."""
    table = UNSEEN if blind else TRAIN
    maps = tuple(table)
    check(0 < seed <= 100_000_000 and 0 <= first < 80 and 0 < count <= 30, "bad design")
    check(frames > 0 and frames % 16 == 0, "deadline is not aligned")
    cases = []
    for b in range(first, first + count):
        for i in range(10):
            name = maps[(i * 5 + b) % len(maps)]
            layouts = table[name]
            seats = layouts[(b // len(maps) + i) % len(layouts)]
            if blind:
                opponent = ("pgs", "uniform", "native-brutal")[(i + b) % 3]
            else:
                opponent = ("script", "native-brutal", "sss", "native-brutal")[(i + b // 2 + b) % 4]
            shroud = (i // 2 + b) % 2 == 0
            rich = (i + b // 2) % 2 == 0
            # Distinct seeds across stages and independent from the search RNG.
            scenario = seed + 1 + b * 10 + i + (100000 if blind else 0)
            cases.append(Case(name, seats, i, (i * 3 + b * 7 + 2) % 10, opponent,
                              scenario, shroud, frames, 20000 if rich else 10000,
                              10 if (i // 3 + b) % 2 == 0 else 0))
    return cases


def vera_cases(seed, first, count, frames, blind=False):
    """Ten countries face Adaptive. Repeat each holdout on the same
    map and starting cells against the companion Hard commander. The
    opponent seat is the only changed input other than the scenario seed.
    Ordinary runs and the published cloud design keep their existing pools.
    """
    original = scenarios(seed, first, count, frames, blind=blind)
    adaptive = [replace(c, opponent="native-vera") for c in original]
    if not blind:
        return adaptive
    return adaptive + [replace(c, opponent="native-brutal", seed=c.seed + 200000)
                       for c in adaptive]


def policy(d):
    check(set(d) == set(DEFAULT), "missing gene")
    check(all(x == DEFAULT[k] or x in GENES[k] for k, x in d.items()), "unknown gene")
    tune = tuple(sorted((k, v) for k, v in d.items()
                        if k != "style" and v != DEFAULT[k]))
    if not tune and d["style"] == BASE.style:
        return BASE
    return replace(BASE, name="p" + digest(d)[:12], style=d["style"], tune=tune)


def genome(arm):
    return {**DEFAULT, "style": arm.style, **dict(arm.tune)}


def population(seed, generation, count, parents=(), elite=0):
    """Stratified first generation, then crossover plus per-coordinate mutation."""
    check(1 <= count <= 32 and 0 <= elite <= min(count, len(parents)), "population size")
    check(all(not a.ablate and a == policy(genome(a)) for a in parents), "foreign parent")
    rng = Random(seed * 501 + generation)
    members = {BASE.name: BASE}
    for arm in parents[:elite]:
        members[arm.name] = arm
    columns = {}
    for k, choices in GENES.items():
        col = list(choices) * ceil(count / len(choices))
        rng.shuffle(col)
        columns[k] = col
    for attempt in range(1024):
        if len(members) >= count + 1:
            break
        if not parents and attempt < count:
            genes = {k: col[attempt] for k, col in columns.items()}
        else:
            pool = parents[:max(2, elite)] or (BASE,)
            left, right = (genome(rng.choice(pool)) for _ in range(2))
            genes = {k: rng.choice((left[k], right[k])) for k in GENES}
            for k in rng.sample(list(GENES), k=rng.choice((1, 2, 2, 3))):
                choices = GENES[k]
                if k != "style" and genes[k] in choices and rng.random() < .65:
                    j = choices.index(genes[k])
                    choices = choices[max(0, j - 1):j + 2]
                genes[k] = rng.choice(choices)
        arm = policy(genes)
        members[arm.name] = arm
    check(len(members) == count + 1, "population exhausted")
    return list(members.values())


def assets(player):
    """Bounded credit equivalent. Excludes cash, spent, kills and free production."""
    stats = player["stats"]
    fleet, fixed = (stats[field] for field in ("unitValue", "buildingValue"))
    check(all(type(x) is int and 0 <= x < 100_000_000 for x in (fleet, fixed)), "bad assets")
    goods = 0
    # An active factory has future value, but a pile of duplicate structures
    # must not keep growing the strategic bonus or count as multiple armies.
    for codes, weight in ((("GACNST", "NACNST", "YACNST"), 1250),
                          (("GAWEAP", "NAWEAP", "YAWEAP"), 1000),
                          (("GAREFN", "NAREFN", "YAREFN"), 750)):
        goods += weight * max((max(0, min(100, o[3])) / 100 for o in player["objects"]
                              if o[0] in codes), default=0)
    return fleet + .45 * fixed + goods


def reward(outcome, snapshots):
    check(outcome in experiment.VALID, "fault is not a loss")
    if outcome in ("win", "loss", "draw"):
        return {"win": 1., "loss": -1., "draw": 0.}[outcome]
    check(snapshots, "missing verified snapshots")
    values = []
    for snap in snapshots[-5:]:
        a, b = (assets(snap["players"][k]) for k in ("p1", "p2"))
        values.append((a - b) / (a + b + 4000.))
    return .20 * fmean(values)


def index(arms, cases, rows):
    expected = {(a.name, c.seed, swap) for a in arms for c in cases for swap in (False, True)}
    check(len(expected) == len(arms) * len(cases) * 2, "non-unique design")
    data = defaultdict(dict)
    for row in rows:
        key = name, seed, swap = (row["arm"], row["seed"], row["swap"])
        check(type(swap) is bool and key in expected, "duplicate or unexpected game")
        expected.remove(key)
        outcome, score = row["outcome"], row["score"]
        check(outcome in experiment.VALID and isfinite(score), "invalid game")
        if outcome == "timeout":
            check(abs(score) <= .20, "timeout reward escaped its cap")
        else:
            check(score == reward(outcome, []), "inconsistent result")
        data[name][seed, swap] = row
    check(not expected, "incomplete paired block")
    return data


def paired(rows, base, cases):
    def avg(c, field):
        return fmean(field(rows[c.seed, s]) - field(base[c.seed, s]) for s in (False, True))
    def won(r):
        return int(r["outcome"] == "win")
    scores = [avg(c, lambda r: r["score"]) for c in cases]
    wins = [avg(c, won) for c in cases]
    tally = Counter(rows[c.seed, s]["outcome"] for c in cases for s in (False, True))
    # Penalize an arm that only works on a few maps or a few countries.
    margins = []
    for key in ("map", "own", "opponent", "shroud"):
        groups = defaultdict(list)
        for c, score in zip(cases, scores):
            groups[getattr(c, key)].append(score)
        margins.append(min(fmean(g) for g in groups.values()))
    fitness = .80 * fmean(scores) + .20 * fmean(margins)
    return dict(games=2 * len(cases), outcomes=dict(tally), win_rate=tally["win"] / (2 * len(cases)),
                win_delta=fmean(wins), score_delta=fmean(scores), fitness=fitness,
                score_pairs=scores, win_pairs=wins)


def select(arms, cases, rows):
    check(arms[0] == BASE and all(c.map in TRAIN for c in cases), "holdout or baseline error")
    data = index(arms, cases, rows)
    scores = {a.name: paired(data[a.name], data["base"], cases) for a in arms}
    def rank(arm):
        s = scores[arm.name]
        return s["fitness"], s["win_delta"], arm == BASE
    return sorted(arms, key=rank, reverse=True), scores


def uncertainty(values):
    """Paired bootstrap over scenarios, keeping both starting positions together."""
    check(values, "missing paired deltas")
    rng = Random(12577)
    samples = sorted(fmean(rng.choices(values, k=len(values))) for _ in range(4000))
    return [samples[99], samples[3899]]


def holdout(arms, cases, rows):
    check(len(arms) == 2 and arms[0] == BASE and arms[1] != BASE, "holdout requires a challenger")
    check(all(c.map in UNSEEN for c in cases), "contaminated holdout")
    data = index(arms, cases, rows)
    base, challenge = (data[a.name] for a in arms)

    def group(subset):
        ref = paired(base, base, subset)
        alt = paired(challenge, base, subset)
        return dict(games_per_arm=ref["games"], baseline=ref["outcomes"],
                    candidate=alt["outcomes"], delta=alt["win_delta"],
                    score_delta=alt["score_delta"])

    result = group(cases)
    result["strata"] = {
        field: {str(v): group([c for c in cases if getattr(c, field) == v])
                for v in sorted({getattr(c, field) for c in cases})}
        for field in ("map", "own", "enemy", "opponent", "shroud", "units", "credits")}
    deltas = paired(challenge, base, cases)
    result["scenario_win_interval"] = uncertainty(deltas["win_pairs"])
    result["scenario_score_interval"] = uncertainty(deltas["score_pairs"])
    novel = [c for c in cases if c.opponent in ("pgs", "uniform")]
    if novel:
        result["unseen_planners"] = group(novel)
    # Even a positive decision here is a recommendation for a new on-host
    # trial. Never rewrite a runtime profile based on the holdout.
    country = result["strata"]["own"]
    result["recommend_retest"] = (
        len(cases) >= 30 and len(country) == 10 and len(result["strata"]["map"]) >= 3
        and result["scenario_win_interval"][0] > 0
        and result["score_delta"] > 0 and bool(novel)
        and result["unseen_planners"]["delta"] >= 0
        and all(v["delta"] >= -1 / 3 for v in country.values()))
    return result
