"""Report what Iron actually scouted and owned (not just orders admitted)."""
import argparse
from pathlib import Path

from trace_evidence import Observation, PausedHeadTracker, iter_trace


def report(path):
    seen, owned, enemy, dogs = {}, {}, {}, {}
    peak, first_peak, final = 0, None, set()
    first_miners, last_pause = {}, PausedHeadTracker()
    for r in iter_trace(path):
        o = r.get('observation')
        if not o:
            continue
        obs = Observation(o)
        frame = r['frame']
        miners = obs.miner_count()
        for n in range(1, miners+1):
            first_miners.setdefault(n, frame)
        # Only count a visible, unchanged paused head with a miner actually
        # queued behind it, not a temporarily empty or busy vehicle lane.
        last_pause.update(frame, obs)
        final = set()
        for group in ('neutralBuildings', 'enemies', 'buildings'):
            for b in o[group]:
                if b['type'] not in ('CAOILD', 'CAAIRP'):
                    continue
                key = next((k for k in seen if k[0] == b['type'] and abs(k[1]-b['x']) <= 1
                            and abs(k[2]-b['y']) <= 1), (b['type'], b['x'], b['y']))
                seen.setdefault(key, frame)
                if group == 'buildings':
                    owned.setdefault(key, frame)
                    final.add(key)
                elif group == 'enemies':
                    enemy.setdefault(key, frame)
        if len(final) > peak:
            peak, first_peak = len(final), frame
        dog_ids = {u['id'] for u in obs.units if u['type'] in ('ADOG', 'DOG')}
        for u in obs.units:
            if u['id'] not in dog_ids:
                continue
            d = dogs.setdefault(u['id'], dict(born=frame, x=u['x'], y=u['y']))
            if (u['x']-d['x'])**2+(u['y']-d['y'])**2 >= 36:
                d.setdefault('left6', frame)
        if dog_ids and r.get('outcomes'):
            sent = {a['id'] for a in r['outcomes'] if a['status'] in ('admitted', 'executed')}
            for a in o['actions']:
                if a.get('unit') in dog_ids and a['id'] in sent and a['kind']=='move':
                    dogs[a['unit']].setdefault('move', frame)
    print(path, 'peak owned:', peak, 'first peak frame:', first_peak, 'last observed owned:', len(final))
    for k in sorted(seen):
        print(*k, 'first seen:',seen[k], 'first owned:',owned.get(k), 'seen enemy-owned:',enemy.get(k))
    print('first two dogs (birth, first move order, first 6-cell displacement):',
          [(d['born'],d.get('move'),d.get('left6')) for d in list(dogs.values())[:2]])
    print('miner count -> first observed frame:', first_miners)
    print('longest observed paused head blocking miner (frames/start/end/type/progress):',
          last_pause.longest)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('trace', type=Path, nargs='+')
    for trace in parser.parse_args().trace:
        report(trace)
