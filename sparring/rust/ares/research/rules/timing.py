"""Stock timing slices for RA Arena. See TIMING.md for assumptions and checks."""
import argparse
from fractions import Fraction
import json
from pathlib import Path
import struct

from carrier import chop
from check_economy import load
from variants import layer


def stock_dock_click(*, actor, contact, online=True, constructing=False, selling=False,
                     target_warped=False, capability=True, own_visible=True):
    """Restricted fixture: stock ground miner + own one-slot GAREFN/NAREFN.

    contact is internal state used only to exhibit ambiguity in the public view.
    """
    return (capability and own_visible and online and not constructing and not selling
            and not target_warped and contact in (None, actor))


def cashout_candidate(last, current, capacity, *, elapsed, observed_cycle, sole_miner,
                      capability, stable_visible_dock, outstanding):
    """Risk filter only. Cannot certify hidden contact, mission or building state."""
    return (elapsed == 16 and observed_cycle and sole_miner and capability
            and stable_visible_dock and not outstanding
            and last is not None and current is not None and 0 <= last < current < capacity)


def turn(initial, desired, rot):
    """FacingClass turn duration. The input angle is in 1/65536 turns."""
    if not 0 <= rot <= 127:
        raise ValueError('ROT outside ordinary range')
    delta = abs((desired - initial + 32768) % 65536 - 32768)
    return delta // (rot << 8) if rot else 0


def first_shot(order_tail, next_ready, aim_frames, range_frame):
    """Ideal earliest frame when a turret can turn in parallel with approach."""
    if min(order_tail, next_ready, aim_frames, range_frame) < 0:
        raise ValueError('negative frame')
    return max(order_tail + 1 + aim_frames, next_ready, range_frame)


def assignment(index, previous, requested, fix=False):
    return 0 if previous and not requested and not fix else index


def cooldown(rof, burst, index, *, house=1., veteran=1., delays=()):
    """Post-shot timer interval for ordinary positive ROF. index is zero based before shot."""
    if min(rof, burst, house, veteran) <= 0 or not 0 <= index < burst:
        raise ValueError('invalid ordinary shot')
    if index + 1 < burst:
        fixed = delays[index] if index < min(4, len(delays)) else -1
        return (fixed, fixed) if fixed != -1 else (3, 5)
    scaled = chop(Fraction(house) * rof, 53)
    return tuple(int(chop(int(chop(scaled + jitter, 53)) * Fraction(veteran), 53))
                 for jitter in (0, 2))


def schedule(rof, burst, shots, *, start=0, **modifiers):
    """Earliest/latest timer windows, assuming all other gates pass immediately."""
    if not 1 <= shots <= 256 or start < 0:
        raise ValueError('invalid horizon')
    windows = []
    lo = hi = start
    for shot in range(shots):
        windows.append([lo, hi])
        minimum, maximum = cooldown(rof, burst, shot % burst, **modifiers)
        lo, hi = lo + minimum, hi + maximum
    return windows


def foundation(x, y, width, height, nominal, arcing):
    """Coordinates are the observed NW cell. Result uses lepton units."""
    if min(width, height) < 1 or nominal < 0:
        raise ValueError('invalid foundation')
    return (256*x + 128*width, 256*y + 128*height,
            nominal + (0 if arcing else 64*(width+height)))


def load_interval(rate):
    if rate <= 0:
        raise ValueError('inactive stage')
    return 9 * rate + 1


def observed_bale(previous, now, rate=2):
    """Given one cut in (previous,now], the next on-cell productive gate."""
    if previous < 0 or now <= previous:
        raise ValueError('need increasing samples')
    gap = load_interval(rate)
    return previous + 1 + gap, now + gap


def deposit_history(row):
    armed = paid = cleared = arrival = None
    for step in row['steps']:
        before, after = step['before'], step['after']
        if step['input']['op'] == 'arrival' and arrival is None:
            arrival = after['frame']
        if after['unloading'] and not before['unloading']:
            armed = after['frame']
        if after['balance'] > before['balance'] and paid is None:
            paid = after['frame']
        if before['unloading'] and not after['unloading']:
            cleared = after['frame']
    return dict(name=row['input']['name'], start=row['before']['frame'],
                arrival=arrival, armed=armed, paid=paid, cleared=cleared,
                amount=row['after']['balance'] - row['before']['balance'])


def profile(rules, actor):
    unit = rules[actor]
    result = {}
    for rank in (0, 1, 3):
        slot = unit.get('ElitePrimary', unit['Primary']) if rank == 3 else unit['Primary']
        weapon = rules[slot]
        burst = int(weapon.get('Burst', 1))
        rof = int(weapon['ROF'])
        abilities = unit.get('VeteranAbilities', '') if rank else ''
        if rank == 3:
            abilities += ',' + unit.get('EliteAbilities', '')
        factor = float(rules['General']['VeteranROF']) if 'ROF' in abilities.split(',') else 1.
        delays = [int(unit.get('BurstDelay'+str(i), -1)) for i in range(4)]
        result[rank] = dict(weapon=slot, rot=int(unit['ROT']), burst=burst, rof=rof,
                            windows=schedule(rof, burst, burst+1, veteran=factor, delays=delays))
    return result


def rof_trial(i):
    """Test the possible interval, not the original random draw."""
    if {'bunker', 'garrison', 'direct', 'no_weapon', 'building_ammo',
            'spark', 'fire', 'railgun'} & i.keys():
        return None
    def bits(key, default):
        return struct.unpack('>d', bytes.fromhex(i.get(key, default)))[0]
    house = bits('house_bits', '3ff0000000000000')
    veteran = bits('veteran_bits', '3fe3333340000000')
    rank = i.get('veterancy', 0)
    if not (rank >= 1 and i.get('veteran_ability') or rank >= 2 and i.get('elite_ability')):
        veteran = 1.
    burst = i.get('burst', 1)
    index = i.get('burst_index', 1)-1
    rof = i.get('rof', 50)
    if not (1 <= rof <= 10000 and 0 < house <= 10 and 0 < veteran <= 10
            and 0 <= index < burst):
        return None
    delays = i.get('unit_delays', ()) if i.get('class') == 1 else ()
    if any(d < -1 or d > 10000 for d in delays):
        return None
    return cooldown(rof, burst, index, house=house, veteran=veteran, delays=delays)


def audit(folder):
    def read(name):
        return json.loads(load(folder / (name+'.json')))
    results = {}
    def check(name, rows, expected):
        passed = skipped = 0
        errors = []
        for n, row in enumerate(rows):
            pair = expected(row)
            if pair is None:
                skipped += 1
            elif pair[0] == pair[1]:
                passed += 1
            else:
                errors.append([n, *pair])
        if passed + len(errors) == 0:
            raise ValueError('no applicable rows')
        results[name] = dict(passed=passed, skipped=skipped, errors=errors)
    def duration(r):
        i = r['input']
        return ([i['frame'], int(i['rof']/2) if i['berserk'] else i['rof']],
                [r['start'], r['duration']])
    def alignment(r):
        i = r['input']
        if not i['name'].startswith('aim_init'):
            return None
        first = r['frames'][0]
        return turn(i['turret_init'], first['turret'][1], i['turret_rot']), first['turret'][4]
    def fits(r):
        bounds = rof_trial(r['input'])
        if bounds is not None:
            return bounds[0] <= r['output'] <= bounds[1], True
    check('rearm_write', read('rearm_timer')['fire'], duration)
    check('burst_index', read('techno_target_burst'), lambda r: (
        assignment(r['index'], r['previous'], r['requested']), r['next_index']))
    check('initial_turn', read('turret_cadence'), alignment)
    check('rof_window', read('techno_rearm'), fits)
    result = [deposit_history(r) for r in read('refinery_dock')['deposit_histories']]
    return results, result


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('rules', type=Path)
    p.add_argument('oracle', type=Path)
    args = p.parse_args()
    rules = layer(load(args.rules))
    checks, deposits = audit(args.oracle)
    actors = {a: profile(rules, a) for a in ('MTNK','HTNK','APOC','FV','HARV')}
    print(json.dumps(dict(verify=checks, deposits=deposits, actors=actors), indent=2))
    raise SystemExit(int(any(v['errors'] for v in checks.values())))
