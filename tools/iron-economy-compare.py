"""Compare own-seat economic effects up to a common observed frame (YR or VERA).

Pass one or more trace JSONL paths, optionally --until FRAME. A receipt only
counts as an order; delivery counts are distinct observed owner-side aliases.
"""
import argparse
from collections import Counter
from pathlib import Path
from statistics import median

from trace_evidence import MINER_TYPES, iter_trace


def measure(path, until):
    held, purchases, first, units, transitions = set(), {}, {}, {}, []
    cash, frame, last, oil_frames, peak_miners = [], None, None, 0, 0
    for record in iter_trace(path):
        o = record.get('observation')
        if not o:
            continue
        f = o['frame']
        if until is not None and f > until:
            if last is not None:
                oil_frames += len(held) * (until-last)
            break
        if last is not None:
            oil_frames += len(held) * (f-last)
        frame = last = f
        cash.append(o['economy']['credits'])
        own = o['buildings']
        sites = {(b['x'], b['y']) for b in own if b['type'] == 'CAOILD'}
        if sites != held:
            transitions.append(f'f{f}:{len(sites)}')
        held = sites
        bcount = Counter(b['type'] for b in own)
        if sum(bcount[t] for t in ('GAWEAP','NAWEAP','YAWEAP')) >= 2:
            first.setdefault('WF2', f)
        for b in own:
            first.setdefault(b['type'], f)
        for u in o['units']:
            units.setdefault(u['type'], set()).add(u['id'])
            first.setdefault(u['type'], f)
        peak_miners = max(peak_miners, sum(u['type'] in MINER_TYPES for u in o['units']) + bcount['YAREFN'])
        for a in record.get('outcomes') or []:
            if a.get('kind') == 'produce' and a.get('status') == 'executed':
                purchases.setdefault(a['type'], f)
    show = lambda d, k: str(d[k]) if k in d else '—'
    return [str(frame), ', '.join(transitions) or '—', str(oil_frames), str(peak_miners),
            str(median(cash)) if cash else '—', show(first,'WF2'),
            *[f'{show(purchases,t)} / {show(first,t)}' for t in ('GATECH','MGTK','SREF')],
            ' / '.join(str(len(units.get(t,()))) for t in ('MTNK','MGTK','SREF'))]


def end_frame(path):
    # Trace lines can be several hundred KB. The final line can be a result,
    # and an interrupted run can end without one. Only read the tail here.
    import json
    with path.open('rb') as f:
        f.seek(0, 2)
        end = f.tell()
        span = 1 << 18
        while end:
            start = max(0, end-span)
            f.seek(start)
            rows = f.read(end-start).splitlines()
            for line in reversed(rows[1:] if start else rows):
                if line.strip():
                    o = json.loads(line).get('observation')
                    if o:
                        return o['frame']
            if not start:
                break
            span *= 2
    raise ValueError(f'No observed frame in {path}')


if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('paths', nargs='+', type=Path)
    ap.add_argument('--until', type=int)
    args = ap.parse_args()
    cap = min(end_frame(p) for p in args.paths)
    if args.until is not None:
        cap = min(cap, args.until)
    print(f'Common window ends f{cap}. Oil-frames carry the last sampled owner set forward; cash median is per sample.')
    print('metric | ' + ' | '.join(str(p) for p in args.paths))
    print('---|'+'|'.join('---' for p in args.paths))
    labels = ('last sample','owned oils by frame','oil-frames','peak miners','median credits','two factories observed',
              'lab order / observed','Mirage order / observed','Prism order / observed','distinct Grizzly / Mirage / Prism')
    for row in zip(labels, *(measure(p,cap) for p in args.paths)):
        print(' | '.join(row))
