"""Pair-preserving rules for continuing a frozen screen. See OFFLINE.md."""
from collections import Counter
from dataclasses import asdict, replace

from evolution import BASE, digest, index, scenarios, select
from experiment import check, read


def long_cases(seed, block, count, frames):
    # Match interval stays at 16 frames even at the longer deadline.
    return [replace(c, frames=max(86400, c.frames)) if c.map == "XMP32S8.MAP" else c
            for c in scenarios(seed, block, count, frames)]


def panel(arms, cases, rows, *, blind=False):
    """A forfeit never becomes a score. Drop both seats together.

    An invalid challenger in training is ineligible even if it won every
    other game. With no valid control or a faulty opponent, exclude the
    entire scenario for all arms. Any blind fault bars recommendation.
    """
    expected = Counter((a.name, c.seed, s) for c in cases for s in (False, True) for a in arms)
    actual = Counter((r["arm"], r["seed"], r["swap"]) for r in rows)
    check(actual == expected and all(n == 1 for n in actual.values()), "incomplete panel")
    rejected, omitted, faults = set(), set(), []
    opponent_forfeits = 0
    for row in rows:
        if row["outcome"] != "invalid":
            continue
        fault = row["faults"]
        check(row["score"] is None and row["verified"] is False and isinstance(fault, dict) and fault
              and set(fault) <= {"p1", "p2"}, "unexpected failure in panel")
        if set(fault) == {"p2"}:
            reason = fault["p2"]
            check(isinstance(reason, str) and bool(reason.strip()), "unexpected failure in panel")
            opponent_forfeits += 1
        else:
            check(set(fault.values()) == {"invalid_action"}, "unexpected failure in panel")
        if "p1" in fault and row["arm"] != BASE.name and not blind:
            rejected.add(row["arm"])
        if blind or row["arm"] == BASE.name or "p2" in fault:
            omitted.add(row["seed"])
        faults.append({k:row[k] for k in ("arm", "seed", "swap", "faults", "frames")})
    remaining = [a for a in arms if a.name not in rejected]
    both = [c for c in cases if c.seed not in omitted]
    valid = [r for r in rows if r["arm"] not in rejected and r["seed"] not in omitted]
    check(remaining[0] == BASE and len(remaining)>1 and both, "no complete challenger or control")
    index(remaining, both, valid)
    audit = dict(attempted=len(rows), verified=len(rows)-len(faults), compared=len(valid),
                 opponent_forfeits=opponent_forfeits,
                 disqualified=sorted(rejected), excluded_seeds=sorted(omitted), faults=faults)
    return remaining, both, valid, audit


def advance(arms, cases, rows):
    eligible, cases, paired, audit = panel(arms, cases, rows)
    ranked, scores = select(eligible, cases, paired)
    return ranked, dict(ranked=[arm.name for arm in ranked], scores=scores, audit=audit)


def screen(path, seed, index_hash):
    """Audit old generations as training-only parents, never load their code."""
    from offline import SIZES, cached, population, rejected_game, validate
    record = read(path / "run.json")
    check(record["size"] == "large" and record["seed"] == seed and record["interval"] == 16
          and digest(record["index"]) == index_hash, "incompatible previous screen")
    check(not any((path / q).exists() for q in ("test", "frozen.json", "train-2")),
          "cannot import a screen after later matches")
    identity = digest(record)
    parents, block, stages = [], 0, []
    for g, (count, elite, n, frames) in enumerate(SIZES["large"][:2]):
        arms = population(seed, g, count, parents, elite)
        cases = scenarios(seed, block, n, frames)
        block += n
        root = path / f"train-{g}"
        tasks = [(a,c,s) for c in cases for s in (False, True) for a in arms]
        plan = dict(arms=list(map(asdict, arms)), cases=list(map(asdict, cases)), games=len(tasks))
        check(digest(read(root/"plan.json")) == digest(plan), "previous plan drift")
        rows = []
        for i, (arm, c, swap) in enumerate(tasks):
            folder = root / f"{i:04d}"
            summary = read(folder/"summary.json")
            signature = digest([identity,asdict(c),asdict(arm),swap])
            file = root/"scores"/f"{i:04d}.json"
            if file.exists():
                r = cached(file,folder,signature)
                validate(folder, c, swap, arm, summary, record["index"])
                check(r["index"] == i and r["arm"] == arm.name and r["seed"] == c.seed
                      and r["swap"] is swap, "screen row mismatch")
            else:
                r = rejected_game(folder, c, swap, arm, summary, record["index"], signature, i)
            rows.append(r)
        ranked, report = advance(arms, cases, rows)
        parents = [a for a in ranked if a != BASE]
        stages.append(dict(**report, results_hash=digest(rows)))
    return parents, dict(source=identity, stages=stages, next_block=block)
