"""Check observed effects, independently of the fixture match winner."""
import json
import sys
from pathlib import Path

path = next(Path(sys.argv[1]).glob('trace/round-1/*probe*.jsonl'))
car = rider = None
loaded = engaged = False
previous = {}
last_pos = None
milestones = {}
with path.open(encoding='utf-8') as trace:
    for line in trace:
        row = json.loads(line)
        obs = row.get('observation')
        if not obs:
            continue
        units = {u['id']: u for u in obs['units']}
        legal = {a['id']: a for a in obs['actions']}
        frame = row['frame']
        if any(b['type'] == 'NACNST' for b in obs['buildings']):
            milestones.setdefault('Soviet yard owned', frame)
        if any(u['type'] == 'IVAN' for u in units.values()):
            milestones.setdefault('Ivan on field', frame)
        if car in units and rider not in units and any(a['kind'] == 'unload' and a['unit'] == car for a in legal.values()):
            loaded = True
            milestones.setdefault('loaded', frame)
        for result in row['outcomes']:
            a = legal.get(result['id'], {})
            if result['status'] != 'admitted':
                continue
            if (a.get('kind') == 'board' and units[a['unit']]['type'] == 'IVAN'
                    and units[a['target']]['type'] == 'FV' and any(b['type'] == 'NACNST' for b in obs['buildings'])):
                car, rider = a['target'], a['unit']
                milestones.setdefault('board issued', frame)
            if loaded and a.get('unit') == car and a.get('kind') == 'attack':
                engaged = True
                milestones.setdefault('attack issued', frame)
        armor = {e['id']: e for e in obs['enemies'] if e['type'] == 'MTNK'}
        nearby_hits = [i for i,e in armor.items() if i in previous and last_pos
                       and (e['x']-last_pos['x'])**2+(e['y']-last_pos['y'])**2 <= 36
                       and e['health'] < previous[i]['health']]
        if engaged and car not in units and len(nearby_hits) >= 2:
            print(f"{milestones}; frame {frame}: vehicle loss and simultaneous nearby armor damage {nearby_hits}")
            break
        last_pos = units.get(car)
        previous = armor
    else:
        raise SystemExit(f'{milestones}; missing mixed-tech IFV effects: inspect {path}')
