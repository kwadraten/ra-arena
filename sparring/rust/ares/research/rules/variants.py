"""Independent partial gates for stock variant auditing, see VARIANTS.md."""
import argparse
import json
from pathlib import Path
import struct

from check_economy import load


def passive(i):
    """One scan eligibility query, not a guarantee of acquisition or a shot."""
    kind = i.get('class', 'infantry')
    foot = i.get('foot', kind != 'building')
    human = i.get('human', True)
    team = i.get('team', {})
    move = i.get('mission', 'move') == 'move'
    if (move and foot and not i.get('target') and not human and team.get('aggressive')
            and not team.get('suicide')):
        return True
    if any(i.get(k) for k in ('warping', 'slave', 'capture_full')):
        return False
    if not i.get('can_passive_acquire', True) or not i.get('armed', True):
        return False
    if kind == 'building' and i.get('can_be_occupied') and not i.get('occupants'):
        return False
    if kind == 'infantry' and human and i.get('engineer'):
        return False
    if move:
        balloon = i.get('balloon_hover', True)
        if balloon and not foot:
            return False
        parked = i.get('nav_com', 'own') == 'own' and i.get('token', 0) <= 0
        if parked and (balloon or (kind == 'unit' and i.get('simple_deployer'))):
            return True
    if i.get('opportunity_fire'):
        return True
    return i.get('mission') == 'guard' and not (
        i.get('area_fire') and i.get('select_weapon') == i.get('weapon_slot'))


def fire(i):
    """Native verdict numbers for isolated U7–12 / I4–7. Zero only passes this slice."""
    f, t, q = (i.get(k, {}) for k in ('firer', 'firer_type', 'verdicts'))
    nav = f.get('navcom')
    w = i.get('weapons', [{}])[0]
    if i['class'] == 'infantry':
        speed = f.get('speed_fraction', 0)
        if isinstance(speed, str):
            speed, = struct.unpack('>d', bytes.fromhex(speed[2:]))
        if speed > .1 or (nav and f.get('sequence') in (5, 7, 27, 31, 32)):
            return 7
        if (t.get('jumpjet') and t.get('jumpjet_turn') and q.get('jumpjet_locomotor')
                and q.get('locomotor_moving')):
            return 7
        return 7 if nav and w.get('use_fire_particles') else 0
    if i['class'] != 'unit':
        raise ValueError('unsupported class')
    if nav and not t.get('mobile_fire', True):
        return 7
    moving = q.get('locomotor_moving') if t.get('balloon_hover') else nav
    if moving and not w.get('fire_while_moving', True):
        return 7
    if nav and (w.get('use_spark_particles') or w.get('use_fire_particles') or f.get('temporal')):
        return 7
    homing = i.get('projectile', {}).get('rot', 0) != 0
    if f.get('turret_rotation_latch') and not f.get('firing_sequence') and not homing:
        return 4
    if not (w.get('omni_fire') or t.get('large_visceroid') or t.get('small_visceroid')):
        current = f.get('secondary_facing' if t.get('turret') else 'primary_facing', 0)
        angle = (current - q.get('direction_to_target', 0) + 32768) % 65536 - 32768
        if abs(angle) > (4096 if homing else 2048):
            return 2
    return 0


def flag(section, name, default=False):
    raw = section.get(name, '')[:1].upper()
    if not raw:
        return default
    return True if raw in '1TY' else False if raw in '0FN' else default


def layer(data):
    """Small exact-key probe only. The production reader also has CRC and registry rules."""
    out, s = {}, None
    for row in data.decode('utf-8-sig').splitlines():
        line = row.partition(';')[0].strip()
        if line.startswith('[') and ']' in line:
            s = out.setdefault(line[1:line.index(']')], {})
        elif s is not None and '=' in line:
            name, value = map(str.strip, line.split('=', 1))
            if name and value:
                s[name] = value
    return out


def probe(layers, code, index=0, elite=False):
    """Selected existing Unit and one slot. Caller supplies the physical ID spelling."""
    if not 0 <= index < 18:
        raise ValueError('unrepresentable slot')
    obj, records = {}, {}
    base = high = None
    for doc in layers:
        for name, fields in doc.items():
            records.setdefault(name, {}).update(fields)
        if code not in doc:
            continue
        patch = doc[code]
        obj.update(patch)
        numbered = int(obj.get('TurretCount', 0)) > 0
        if numbered and index < int(obj.get('WeaponCount', 0)):
            key = 'Weapon' + str(index + 1)
        elif not numbered and index < 2:
            key = ('Primary', 'Secondary')[index]
        else:
            key = None
        if key:
            base, high = patch.get(key, base), patch.get('Elite' + key, high)
        if index < 2 and flag(obj, 'ClearAllWeapons'):
            base = high = None
    key = high if elite and high and high.lower() not in ('none', '<none>') else base
    if not key or key.lower() in ('none', '<none>'):
        return dict(slot=None, passive=False, moving_gate=None)
    w = records[key]
    wh = records.get(w.get('Warhead'), {})
    gate = dict(mobile_fire=flag(obj, 'MobileFire', True),
                balloon_hover=flag(obj, 'BalloonHover'), turret=flag(obj, 'Turret'))
    verdict = fire(dict(firer_type=gate, firer={'navcom': True},
                        verdicts={'locomotor_moving': True},
                        weapons=[dict(fire_while_moving=flag(w, 'FireWhileMoving', True),
                                      use_spark_particles=flag(w, 'UseSparkParticles'),
                                      use_fire_particles=flag(w, 'UseFireParticles'))],
                        **{'class': 'unit'}))
    scan = passive(dict(balloon_hover=gate['balloon_hover'], nav_com='other',
                        can_passive_acquire=flag(obj, 'CanPassiveAquire', True),
                        opportunity_fire=flag(obj, 'OpportunityFire'), **{'class': 'unit'}))
    return dict(slot=key, passive=scan, moving_gate=verdict, temporal_slot=flag(wh, 'Temporal'))


def verify(root):
    out = {}
    for name in ('fire_error', 'passive_acquire_gate'):
        rows = json.loads(load(root / (name + '.json')))
        if name == 'fire_error':
            parts = {'U7', 'U8', 'U9', 'U10', 'U11', 'U12', 'I4', 'I5', 'I6', 'I7'}
            rows = [r for r in rows['rows'] if r['input']['name'].split('.')[0] in parts]
        if not rows:
            raise ValueError('missing rows')
        errors = []
        for r in rows:
            i = r['input']
            actual, expected = ((fire(i), r['code']) if name == 'fire_error'
                                else (passive(i), r['output']['passes']))
            if actual != expected:
                errors.append(dict(inputs=i, expected=expected, actual=actual))
        out[name] = dict(match=len(rows)-len(errors), mismatches=errors)
    return out


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('oracle', type=Path)
    parser.add_argument('layers', nargs='+', type=Path)
    args = parser.parse_args()
    if len(args.layers) > 9:
        parser.error('at most 9 layers')
    layers = [layer(load(path)) for path in args.layers]
    checks = verify(args.oracle)
    print(json.dumps(dict(verification=checks, examples=[
        [code, idx, high, probe(layers, code, idx, high)]
        for code, idx in [('APOC', 0), ('APOC', 1), ('FV', 1), ('DISK', 1), ('MTNK', 0)]
        for high in (False, True)]), indent=2))
    raise SystemExit(int(any(v['mismatches'] for v in checks.values())))
