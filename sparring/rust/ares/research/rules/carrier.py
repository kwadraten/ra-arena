"""Stock RA Arena rule probes. See CARRIER.md for the evidence and limits."""
import argparse
from fractions import Fraction
import json
import math
from pathlib import Path
import struct

from check_economy import load
from rules_model import enabled, parse


def chop(value, precision):
    """Round a rational toward zero to precision significant binary digits."""
    if not value:
        return Fraction()
    x = abs(value)
    exponent = x.numerator.bit_length() - x.denominator.bit_length()
    step = Fraction(2) ** exponent
    if x < step:
        step /= 2
    step /= 1 << (precision - 1)
    return int(value / step) * step


def award(start_bits, cost, points, ratio, cap, *, native_add=False):
    """Model the finite normal stock path with nonnegative ratio and cap."""
    start, = struct.unpack('<f', start_bits.to_bytes(4, 'little'))
    if not all(map(math.isfinite, (start, ratio, cap))) or ratio <= 0 or cap < 0:
        raise ValueError('unsupported rank input')
    if points <= 0 and not native_add:
        return start_bits
    denom = chop(Fraction(ratio) * cost, 53)
    value = Fraction(cap)
    if denom:
        delta = chop(Fraction(points) / denom, 53)
        value = min(value, chop(Fraction(start) + delta, 53))
    if value and not 2 ** -126 <= abs(value) < 2 ** 128:
        raise ValueError('outside normal single precision')
    return int.from_bytes(struct.pack('<f', float(chop(value, 24))), 'little')


def progression(cost, victims, ratio=3.0, cap=2.0):
    raw = 0
    result = []
    for price, rank, ally in victims:
        points = max(price, 0) * {0: 1, 1: 2, 3: 3}[rank] if not ally else 0
        raw = award(raw, cost, points, ratio, cap)
        xp, = struct.unpack('<f', raw.to_bytes(4, 'little'))
        result.append((xp, 3 if xp >= 2 else 1 if xp >= 1 else 0))
    return result


def recipient(killer, trainable, open_carrier=None):
    """Stock FV (killer = vehicle), free actor, or an OpenTopped passenger."""
    if open_carrier is not None and trainable[open_carrier]:
        return open_carrier
    return killer if trainable[killer] else None


def radio(capacity, cargo_sizes, passenger_size, size_limit, **flags):
    """Unit CAN_LOAD. 0 = silence, 10 = negative, 1 = affirmative."""
    if not capacity or (flags.get('other_house') and not flags.get('allied')):
        return 0
    if any(flags.get(k) for k in ('no_sender', 'warped', 'building', 'controlled',
                                  'parasite', 'controlling')):
        return 0
    total = 0
    for size in cargo_sizes:
        total = int(chop(total + Fraction(size), 53))
        if not -(2**31) <= total < 2**31:
            raise ValueError('unsupported cargo overflow')
    occupied = chop(total + Fraction(passenger_size), 53)
    return 1 if occupied <= capacity and passenger_size <= size_limit else 10


def board_gate(reply, *, own=True, moving=False, hover_infantry=False, ready=True):
    return bool(reply == 1 and own and ready and not moving and not hover_infantry)


def drone(event, *, remaining=0, damage=0, threshold=5, own_bite=False,
          full=False, funds=True, protected=False):
    """Attached, non-naval DRON. 'exit' still requires successful placement."""
    if event == 'damage':
        if damage < 0:
            return 'removed', 0
        if not own_bite and damage > threshold:
            remaining = 2 * damage - threshold
        return 'attached', remaining
    if event == 'repair':
        return ('attached', remaining) if full or not funds else ('removed', 0)
    if event in ('iron_curtain', 'grinder'):
        return 'removed', 0
    if event == 'expired':
        return ('removed' if remaining > 0 and not protected else 'exit'), 0
    if event in ('sonic', 'teleport'):
        return ('removed' if remaining > 0 else 'exit'), 0
    if event == 'self_heal':
        return 'attached', remaining
    raise ValueError('unknown event')


def attached(frame, end, *, limbo=False, removed=False, fatal_hit=False):
    """Existing stock Ivan timer, within one signed frame interval."""
    if removed:
        return 'silent'
    if limbo:
        return 'silent' if fatal_hit else 'wait'
    return 'trigger' if fatal_hit or frame > end else 'wait'


def fatal(rules, unit, rider=None):
    """Normal rookie fatal receiver only. UnInit of cargo is a different path."""
    obj = rules[unit]
    current = obj.get('primary')
    if enabled(obj, 'gunner'):
        mode = int(rules[rider].get('ifvmode', 0)) if rider else 0
        current = obj['weapon' + str(mode + 1)]
    if not (enabled(obj, 'explodes') or enabled(rules.get(current, {}), 'suicide')):
        return dict(current=current, kill_passengers=False, death=None)
    selected = obj.get('deathweapon', current)
    if selected not in rules:
        raise ValueError('no resolved death slot')
    multiplier = Fraction(obj.get('deathweapondamagemodifier', '1'))
    raw = int(multiplier * int(rules[selected]['damage']))
    trigger = enabled(rules.get(rules[selected].get('warhead'), {}), 'ivanbomb')
    return dict(current=current, kill_passengers=True, death=selected, nominal=raw,
                effect=int(rules['CombatDamage']['ivandamage']) if trigger else raw)


def compare(root):
    result = {}
    for name in ('unit_transport_can_enter', 'veterancy_add'):
        data = json.loads(load(root / (name + '.json')))
        rows = data['rows'] if isinstance(data, dict) else data
        if not 0 < len(rows) <= 10000:
            raise ValueError('invalid oracle size')
        errors, deviations = [], []
        for i, row in enumerate(rows):
            inputs = row['input']
            if name == 'veterancy_add':
                args = {k: v for k, v in inputs.items() if k not in ('chain', 'step')}
                actual, expected = award(**args, native_add=True), int(row['result_bits'], 16)
                if award(**args) != expected:
                    deviations.append(dict(index=i, inputs=inputs, expected=expected,
                                           vera_model=award(**args)))
            else:
                actual, expected = radio(**inputs), row['reply']
            if actual != expected:
                errors.append(dict(index=i, inputs=inputs, expected=expected, actual=actual))
        result[name] = dict(match=len(rows) - len(errors), mismatch=len(errors), errors=errors)
        if name == 'veterancy_add':
            result[name]['vera_vs_native'] = deviations
    return result


def report(rules):
    general = rules['General']
    vehicles = sorted(set(rules['VehicleTypes'].values()) & rules.keys())
    cargo = ['IVAN', 'DTRUCK', 'TERROR', 'JUMPJET', 'ENGINEER', 'SENGINEER', 'YENGINEER']
    candidates = {}
    for unit in vehicles:
        obj = rules[unit]
        cap = int(obj.get('passengers', 0))
        if cap <= 0:
            continue
        limit = float(obj['sizelimit'])
        candidates[unit] = {r: board_gate(
            radio(cap, [], float(rules[r].get('size', 1)), limit),
            hover_infantry=r != 'DTRUCK' and enabled(rules[r], 'balloonhover'))
            for r in cargo}
    progression_cases = {}
    for actor in ('FV', 'JUMPJET'):
        price = int(rules[actor]['cost'])
        progression_cases[actor] = progression(price, [(price, 0, False)] * 7,
                                                float(general['veteranratio']),
                                                float(general['veterancap']))
    return dict(empty_stationary_candidates=candidates,
                rookie_fv={r or 'empty': fatal(rules, 'FV', r)
                           for r in ('IVAN', 'TERROR', 'ENGINEER', None)},
                ivan_timed_delay=int(rules['CombatDamage']['ivantimeddelay']),
                normal_fatal={u: fatal(rules, u) for u in ('IVAN', 'TERROR', 'DTRUCK', 'HTK')},
                repair_bay=general['repairbay'].split(','),
                unit_repair=sorted(n for n, a in rules.items() if enabled(a, 'unitrepair')),
                suppression=int(rules['DRON']['suppressionthreshold']),
                repair_damage=int(rules[rules['FV']['weapon2']]['damage']),
                same_cost_kills=progression_cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rules', type=Path)
    parser.add_argument('oracle', type=Path)
    args = parser.parse_args()
    rows = compare(args.oracle)
    print(json.dumps(dict(model=report(parse(load(args.rules))[0]), oracle=rows),
                     indent=2, allow_nan=False))
    raise SystemExit(int(any(r['mismatch'] for r in rows.values())))
