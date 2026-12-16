"""Audit one seat's Ares ledger, with stock timing assumptions. See CAPACITY.md."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

from economy import stock_rate
from rules_model import parse

ROOT = Path(__file__).resolve().parents[5]
YARDS = ('GACNST', 'NACNST', 'YACNST')
BASES = {'AMCV': 0, 'SMCV': 1, 'PCV': 2}
PRODUCTS = ('MTNK', 'HTNK', 'LTNK')
BUILD = ('GAWEAP', 'NAWEAP', 'YAWEAP')
BARRACKS = ('GAPILE', 'NAHAND', 'YABRCK')
STAGE = {100*p//54:p for p in range(55)}


def sites(x):
    return {(a[0], a[1], a[2]) for a in x['assets']}


def heads(x):
    return {a[0]:a for a in x['queues'] if a[3] != 'queued'}


def active(x, lane):
    return sum(a[5] == lane for a in x['assets'])


def clock_sample(rows, lane, rules, cache):
    """Blind stage interval, independent of pending due-frame phase."""
    if any(b['frame']-a['frame'] != 16 for a,b in zip(rows, rows[1:])):
        return
    samples = [r['ledger'] for r in rows]
    queues = [heads(x).get(lane) for x in samples]
    if any(not q or q[3] != 'building' or q[2] not in STAGE for q in queues):
        return
    code = queues[0][1]
    obj = rules.get(code, {})
    if ('cost' not in obj or any(q[1] != code for q in queues)
            or any((x.get('balance') or 0) < 100 for x in samples)):
        return
    stages = [STAGE[q[2]] for q in queues]
    if any(b < a for a,b in zip(stages, stages[1:])):
        return
    states = {(active(x,lane), x.get('output'), x.get('drain')) for x in samples}
    if len(states) != 1:
        return
    n, out, drain = states.pop()
    if not n or out is None or drain is None:
        return
    key = code, out, drain, n
    if key not in cache:
        cache[key] = stock_rate(rules,code,out,drain,n)
    period = cache[key]
    elapsed = rows[-1]['frame']-rows[0]['frame']
    expected = [elapsed//period,(elapsed+period-1)//period]
    delta = stages[-1]-stages[0]
    return n, expected[0] <= delta <= expected[1], (rows[0]['frame'], code, period, expected, delta)


def audit(rows, rules):
    stats, first, clocks, failures, cache = Counter(), {}, defaultdict(Counter), [], {}
    if not rows or any('ledger' not in r for r in rows):
        raise ValueError('requires own-seat --record-economy ledger')
    pending, deployments, candidates, moved = {}, [], [], []
    for i, row in enumerate(rows):
        x, f = row['ledger'], row['frame']
        prev = rows[i-1]['ledger'] if i and f-rows[i-1]['frame']==16 else None
        if not prev:
            pending.clear()
        assets = sites(x)
        for k in BASES:
            if x['units'].get(k,0):
                first.setdefault(k,f)
        for code,_,_ in sorted(assets):
            if code in YARDS+BARRACKS+BUILD:
                first.setdefault(code,f)
        current = heads(x)
        for kind,code,*_ in x.get('build',[]):
            if code in BARRACKS+BUILD+PRODUCTS:
                first.setdefault(kind+'_'+code,f)
        for lane in ('building','infantry','vehicle'):
            n=active(x,lane)
            stats['peak_'+lane]=max(stats['peak_'+lane], n)
            if lane=='vehicle' and n:
                stats['works_visible']+=1
                stats['low_cash']+=(x.get('balance') or 0)<100
                stats['low_power']+=(x.get('output') or 0)<(x.get('drain') or 0)
                stats['paused']+=lane in current and current[lane][3]=='paused'
                stats['idle']+=lane not in current
                stats['multi']+=n>=2
                stats['paused_rich']+=bool(lane in current and current[lane][3]=='paused'
                                            and (x.get('balance') or 0)>=100)
            if i>=3:
                item=clock_sample(rows[i-3:i+1],lane,rules,cache)
                if item:
                    count,ok,detail=item
                    counter=clocks[f'{lane}/{count}']
                    counter['ok' if ok else 'miss']+=1
                    if count>1:
                        _,code,_,_,delta=detail
                        alt=stock_rate(rules,code,x['output'],x['drain'],1)
                        counter['one_miss']+=not 48//alt<=delta<=(48+alt-1)//alt
                    if not ok and len(failures)<6:
                        failures.append(detail)
        if 'vehicle' in current:
            first.setdefault('queue_'+current['vehicle'][1],f)
        if prev:
            old=heads(prev).get('vehicle')
            now=current.get('vehicle')
            if old and (not now or now[1]!=old[1]) and x['units'].get(old[1],0)>prev['units'].get(old[1],0):
                first.setdefault('arrival_'+old[1],f)
            gone={tuple(b) for b in prev.get('boxes',[])}-{tuple(b) for b in x.get('boxes',[])}
            for code,px,py,yard,ax,ay,sent in x.get('vehicles',[]):
                increase=x['units'].get(code,0)-prev['units'].get(code,0)
                if (increase==1 and prev['units'].get(code,0)==0 and not (old and old[1]==code)
                        and not any(k==yard for k,_,_ in sites(prev)-assets)
                        and any(max(abs(px-u),abs(py-v))<=1 for u,v in gone)):
                    candidates.append([f,code,px,py])
        for key,(start,code) in list(pending.items()):
            if f-start>96:
                del pending[key]
            elif key in assets:
                if prev and prev['units'].get(code,0)>x['units'].get(code,0):
                    deployments.append([start,f,*key])
                del pending[key]
        if prev:
            for code,_,_,yard,ax,ay,_ in prev.get('vehicles',[]):
                key=(yard,ax,ay)
                if (key in assets-sites(prev) and prev['units'].get(code)==1 and not x['units'].get(code)
                        and not any(d[1]==f and tuple(d[2:])==key for d in deployments)):
                    sent=max((start for start,c in pending.values() if c==code), default=None)
                    if sent is not None:
                        moved.append([sent,f,*key])
        for code,_,_,yard,ax,ay,sent in x.get('vehicles',[]):
            if sent and (yard,ax,ay) not in assets:
                pending[(yard,ax,ay)]=(f,code)
        cap=row.get('capacity',{})
        for idx,line in enumerate(cap.get('lines',[])):
            if line[3] & 8:
                first.setdefault('offer_'+PRODUCTS[idx],f)
        for field in ('extension','expand'):
            if cap.get(field):
                stats[field+'_candidate']+=1
                stats[field+'_sent']+=any(a[:2]==['produce',cap[field]] for a in x.get('build',[]))
    return dict(stats=dict(stats), first=first, clocks=dict(clocks), misses=failures,
                possible_box=candidates, deployed=deployments, moved_before_deploy=moved)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('runs',nargs='+',type=Path)
    p.add_argument('--rules',default=ROOT/'ini/rulesmd.ini',type=Path)
    args=p.parse_args()
    rules=parse(args.rules.read_bytes())[0]
    for root in args.runs:
        files=sorted(root.glob('*/ares.jsonl')) if root.is_dir() else [root]
        if not files:
            p.error(f'no seat files at {root}')
        for path in files:
            if path.name!='ares.jsonl':
                p.error('expected Ares seat file')
            if not (path.parent/'summary.json').is_file():
                print(json.dumps(dict(file=str(path), skipped='not completed')))
                continue
            with path.open(encoding='utf-8-sig') as f:
                print(json.dumps(dict(file=str(path),**audit([json.loads(row) for row in f],rules))))


if __name__=='__main__':
    main()
