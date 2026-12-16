"""Stock yard sale, expansion clocks and prerequisite probes. See YARD.md."""
import argparse
import json
from pathlib import Path

from check_economy import load
from mobility import eta, speed
from rules_model import parse, enabled


def refund(cost, human=True, *, percent=50, soylent=0, country=100, plant=100):
    """Integer-percent scenarios. Exact for tested 100/100 modifiers and 50% refund."""
    if min(cost, percent, soylent, country, plant) < 0:
        raise ValueError('negative input')
    if soylent:
        return soylent * country // 100
    normal = cost * country * plant // 10000
    return normal * percent // 100 if human else normal


def crew(value, side, *, captured=False, crewed=True, no_survivor=False,
         divisors=(500, 250, 750)):
    if no_survivor or not crewed or side not in (0, 1, 2):
        return 0
    divisor = divisors[side] * (2 if captured else 1)
    return min(5, max(1, value // divisor)) if divisor > 0 else 0


def alive(short_game, buildings, base_units, active_mobile, special_refinery=0):
    """Post-sale tracking counts, including MCV in active_mobile in long games."""
    if min(buildings, base_units, active_mobile, special_refinery) < 0:
        raise ValueError('negative count')
    return bool(buildings + (base_units if short_game else active_mobile + special_refinery))


def ready(rules, code, owned):
    """Only ordinary prerequisite conjunctions. No upgrades, country or production checks."""
    general = rules['General']
    for raw in rules[code].get('prerequisite', '').split(','):
        key = raw.strip()
        if not key or key in owned:
            continue
        members = general.get('prerequisite' + key.lower(), '')
        if key == 'PROC' and general.get('prerequisiteprocalternate') in owned:
            continue
        if not any(x.strip() in owned for x in members.split(',') if x.strip()):
            return False
    return True


def opened(raw_speed, distance, *, pack, deploy, buildup, production, first_trip, fraction=1.0,
           admitted=True):
    """Serial branch model. Every latency supplied by the caller is measured in frames."""
    if min(pack, deploy, buildup, production, first_trip, distance) < 0:
        raise ValueError('invalid frame count')
    travel = eta(distance, speed(raw_speed), fraction)
    if not admitted or travel is None:
        return None
    yard = pack + travel + deploy + buildup
    return dict(travel=travel, yard_ready=yard, first_income=yard + production + first_trip)


def margin(horizon, start, cycle, income, investment, foregone):
    """Incremental cash at horizon vs staying, using discrete extra settlements."""
    if min(horizon, start, income, investment, foregone) < 0 or cycle <= 0:
        raise ValueError('invalid cashflow')
    count = 0 if horizon < start else 1 + (horizon - start) // cycle
    return count * income - investment - foregone


def audit(path):
    rows = json.loads(load(path))
    out = {}
    for group in ('refund', 'crew'):
        errors = []
        if not rows[group]:
            raise ValueError('missing oracle rows')
        for r in rows[group]:
            i = r['input']
            player = i.get('human', True) or (i.get('game_mode') == 0 and i.get('player_control'))
            value = refund(i['cost'], player)
            if group == 'refund':
                actual, expected = value, r['refund']
            else:
                actual = crew(value, i['side'], captured=i.get('captured', False),
                              crewed=i.get('crewed', True), no_survivor=i.get('no_survivor', False))
                expected = sum(e[0] == 'construct' for e in r['events'])
            if actual != expected:
                errors.append(dict(inputs=i, expected=expected, actual=actual))
        out[group] = dict(match=len(rows[group])-len(errors), errors=errors)
    return out


def stock(rules):
    g = rules['General']
    div = tuple(int(g[k + 'survivordivisor']) for k in ('allied', 'soviet', 'third'))
    pct = int(g['refundpercent'].removesuffix('%'))
    records = {}
    for side, mcv in enumerate(g['baseunit'].split(',')[:3]):
        obj = rules[mcv]
        name = obj['deploysinto']
        yard = rules[name]
        if yard['undeploysinto'] != mcv:
            raise ValueError('asymmetric yard conversion')
        sale = refund(int(yard['cost']), percent=pct, soylent=int(yard.get('soylent', 0)))
        attempts = crew(sale, side, crewed=enabled(yard, 'crewed'), divisors=div)
        records[name] = dict(mcv=mcv, price=int(obj['cost']), rebuild=obj['prerequisite'],
                             refund=sale, crew_attempts=attempts,
                             crew_type=g[('allied', 'soviet', 'third')[side] + 'crew'],
                             travel_10_cells=eta(2560, speed(obj['speed'])),
                             direct_dependencies=sorted(
                                 k for k, v in rules.items()
                                 if name in v.get('prerequisite', '').split(',')))
    return records


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('rules', type=Path)
    p.add_argument('oracle', type=Path)
    args = p.parse_args()
    result = audit(args.oracle)
    print(json.dumps(dict(stock=stock(parse(load(args.rules))[0]), oracle=result), indent=2))
    raise SystemExit(int(any(v['errors'] for v in result.values())))
