"""Conditional stock YR building effects and bounded attack schedules."""
from fractions import Fraction
from functools import lru_cache
from itertools import permutations

from economy import chopped, stock_rate
from interactions import boolean


def sale(general, building, side, refund, *, captured, no_survivor=False):
    """Conditional on an accepted normal sale, before placement. Stock crew lists."""
    if refund < 0 or not 0 <= side <= 255:
        raise ValueError("invalid refund or side")
    if boolean(building, "unsellable"):
        raise ValueError("not a player sale")
    if side > 2 or no_survivor or not boolean(building, "crewed"):
        return 0, Fraction(0)
    key = ("allied", "soviet", "third")[side] + "survivordivisor"
    divisor = int(general[key]) * (2 if captured else 1)
    if divisor < 0:
        raise ValueError("unsupported divisor")
    n = min(5, max(1, refund // divisor)) if divisor else 0
    yard = building.get("factory", "").lower() == "buildingtype"
    return n, 1 - Fraction(3, 4)**n if yard and not captured else Fraction(0)


def heal(hp, strength, gain, amount, period, start, end):
    """One eligible living object, constant ownership over (start, end]."""
    if not (0 <= hp <= strength and 0 <= start <= end and period > 0 and min(gain, amount) >= 0):
        raise ValueError("invalid healing state")
    ticks = end // period - start // period
    return min(strength - hp, gain * amount * ticks) if hp else 0


def tech(rules, code):
    b = rules[code]
    result = dict(capturable=boolean(b, "capturable"), unsellable=boolean(b, "unsellable"),
                  repair=boolean(b, "unitrepair"), primary=b.get("primary"),
                  infantry=int(b.get("infantrygainselfheal", 0)),
                  units=int(b.get("unitsgainselfheal", 0)), special=b.get("superweapon"))
    sw = rules.get(result["special"], {})
    if sw.get("type", "").lower() == "paradrop":
        result["minutes"] = float(sw["rechargetime"])
        g = rules["General"]
        result["payloads"] = {}
        for side in ("ally", "sov", "yuri"):
            key = side + "paradrop"
            names = g[key + "inf"].split(",")
            counts = [int(x) for x in g[key + "num"].split(",")]
            if min(counts) <= 0:
                raise ValueError("invalid payload")
            result["payloads"][side] = [(n.strip(), c) for n, c in zip(names, counts, strict=True)]
    return result


def generation(power, hp, strength):
    if not (0 <= hp <= strength and strength > 0 and power >= 0):
        raise ValueError("invalid generator")
    return int(chopped(power * chopped(Fraction(hp, strength))))


def compare(rules, sites, orders, queues, *, supply, drain, hits, interval, horizon, switch=0):
    """sites maps instance to type; queues maps sole factory to (product, progress, due).
    Each order contains (site, positive shot limit or None for full commitment).
    Returned metrics are enemy outputs. Compare against the empty order.
    """
    if not (0 < len(sites) <= 32 and 0 <= horizon <= 100000 and interval > 0
            and min(supply, drain, switch) >= 0 and len(orders) <= 128):
        raise ValueError("out of scenario bounds")
    strengths = {k: int(rules[b]["strength"]) for k, b in sites.items()}
    powers = {k: int(rules[b].get("power", 0)) for k, b in sites.items()}
    if min(strengths.values()) <= 0:
        raise ValueError("invalid strength")
    for k, (_, progress, due) in queues.items():
        if k not in sites or not 0 <= progress < 54 or due < 1:
            raise ValueError("invalid queue")
    for plan in orders:
        if len(plan) > 32 or any(k not in sites or hits[k] <= 0 or
                                 (n is not None and n < 1) for k, n in plan):
            raise ValueError("invalid plan")

    @lru_cache(maxsize=4096)
    def rate(product, output, load):
        return stock_rate(rules, product, output, load)

    def simulate(plan):
        hp = strengths.copy()
        progress = {k: p for k, (_, p, _) in queues.items()}
        due = {k: t for k, (_, _, t) in queues.items()}
        finished = {k: [] for k in queues}
        destroyed = {}
        changes = []
        index = shots = next_hit = off = 0
        dirty = True
        for t in range(horizon + 1):
            if t == next_hit and index < len(plan):
                k, limit = plan[index]
                if not hp[k]:
                    raise ValueError("revisit destroyed site")
                hp[k] = max(0, hp[k] - hits[k])
                dirty = True
                shots += 1
                next_hit += interval
                if not hp[k]:
                    destroyed[k] = t
                if not hp[k] or shots == limit:
                    index += 1
                    shots = 0
                    next_hit += switch
            if dirty:
                output = supply + sum(generation(p, hp[k], strengths[k])
                                      for k, p in powers.items() if p > 0)
                load = drain - sum(p for k, p in powers.items() if p < 0 and hp[k])
                if not changes or changes[-1][1:] != (output, load):
                    changes.append((t, output, load))
                dirty = False
            off += int(t < horizon and output < load)
            for k, (product, _, _) in queues.items():
                if hp[k] and t == due[k]:
                    progress[k] += 1
                    if progress[k] == 54:
                        finished[k].append(t)
                        progress[k] = 0
                    due[k] += rate(product, output, load)
        value = sum(len(times) * int(rules[queues[k][0]]["cost"]) for k, times in finished.items())
        return dict(plan=plan, destroyed=destroyed, remaining=hp, power=changes, low_frames=off,
                    finished=finished, nominal_output=value)

    baseline = simulate([])
    results = [simulate(plan) for plan in orders]
    for r in results:
        r["denied"] = baseline["nominal_output"] - r["nominal_output"]
    return baseline, results


def full_orders(targets):
    if not 1 <= len(targets) <= 5 or len(set(targets)) != len(targets):
        raise ValueError("need one to five distinct site IDs")
    return [[(k, None) for k in seq] for seq in permutations(targets)]
