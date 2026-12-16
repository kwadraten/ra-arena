"""Offline public Ares diagnostics only. Usage and field definitions in REVIEW.md."""
from __future__ import annotations

import argparse
from collections import Counter, deque
from itertools import zip_longest
import json
from pathlib import Path

TICK = 16
GROUPS = {
    'yard': {'GACNST', 'NACNST', 'YACNST'},
    'factory': {'GAWEAP', 'NAWEAP', 'YAWEAP'},
    'oil': {'CAOILD'},
    'mining': {'HARV', 'CMIN', 'YAREFN', 'SMIN'},
    'lab': {'GATECH', 'NATECH', 'YATECH'},
    'offensive': {'NAMISL', 'GAWEAT', 'YAPPET'},
    'fixed_aa': {'NASAM', 'NAFLAK', 'YAGGUN'},
    'basic_tanks': {'MTNK', 'HTNK', 'LTNK'},
}
SIEGE = {'SREF', 'ZEP', 'V3', 'SHAD', 'ORCA', 'MTNK'}
OUTCOMES = {'win', 'loss', 'timeout', 'invalid'}
MAX_ROWS = 65536


def lines(path: Path):
    if not path.is_file() or path.stat().st_size > 256 * 1024 * 1024:
        raise ValueError(f'missing or oversized file {path.name}')
    with path.open('rb') as stream:
        for n in range(MAX_ROWS + 1):
            line = stream.readline(1024 * 1024 + 1)
            if not line:
                return
            if n >= MAX_ROWS or len(line) > 1024 * 1024:
                raise ValueError('row limit')
            yield line.decode('utf-8').rstrip('\r\n')


def moves(requests):
    for s in requests:
        parts = s.split(':')
        if len(parts) == 6 and parts[0] == 'r' and parts[2] in {'march', 'attack_march'}:
            x, y = map(int, parts[-2:])
            if not (0 <= x < 512 and 0 <= y < 512):
                raise ValueError('route outside protocol bounds')
            yield (x, y)


def parse(metrics, diagnostics):
    for step, (m, d) in enumerate(zip_longest(metrics, diagnostics)):
        if m is None or d is None or step >= MAX_ROWS:
            raise ValueError('unequal or excessive sample counts')
        f, c, bases, units, offers, _, enemies, _, queues, _ = m.split('\t')
        row = json.loads(d)
        if int(f) != step * TICK or row['frame'] != int(f):
            raise ValueError(f'expected consecutive {TICK}-frame rows at sample {step}')
        if int(c) < -1 or int(enemies) < 0:
            raise ValueError('invalid credits or visible count')
        owned = Counter(bases.split() + units.split())
        stock = {k: sum(owned[i] for i in codes) for k, codes in GROUPS.items()}
        yield int(f), int(c), stock, offers.split(), int(enemies), queues.split(), row


def audit(metrics, diagnostics):
    events, first_target, openings = [], {}, {}
    repair_frames, low = [], Counter()
    moves_tail = deque(maxlen=150)
    last_attack = last_seen = prev = last = None
    timer_peak = first_timer = None
    peak = ledger_rows = starved = peak_factories = funded = opportunities = 0
    lab_cash = None
    episodes = []
    crisis = []
    last_hp_frame = None
    for f, cash, stock, offers, enemies, queues, row in parse(metrics, diagnostics):
        last = f
        if enemies:
            last_seen = f
            moves_tail.clear()
        else:
            moves_tail.append(list(moves(row['requests'])))
        if 'attack-' in offers:
            last_attack = f
        timer = row['publicTimers']
        if type(timer) is not int or timer < 0:
            raise ValueError('invalid timer count')
        timer_peak = max(timer_peak or 0, timer)
        if timer and first_timer is None:
            first_timer = f
        if f < 10000 and 0 <= cash < 100:
            starved += TICK
        peak = max(peak, stock['basic_tanks'])
        peak_factories = max(peak_factories, stock['factory'])
        if stock['lab'] and stock['yard']:
            opportunities += 1
            if cash >= 0:
                lab_cash = max(cash, lab_cash or 0)
                funded += int(cash >= 2000)
        for item in row['combat']:
            parts = item.split(':')
            if len(parts) == 3 and parts[1] == 'attack' and parts[2] in SIEGE:
                first_target.setdefault(parts[2], f)
                if parts[2] in {'SREF', 'ZEP', 'V3'}:
                    if not episodes or f - episodes[-1]['last'] > 256:
                        episodes.append(dict(first=f, last=f, orders=0))
                    episodes[-1]['last'] = f
                    episodes[-1]['orders'] += 1
        for item in offers:
            verb, _, code = item.partition('-')
            if verb == 'produce' and code and (f < 5500 or code in GROUPS['offensive']):
                openings.setdefault(code, f)
            if verb == 'repair' and code in GROUPS['factory']:
                repair_frames.append(f)
        for key, value in stock.items():
            if key == 'basic_tanks' or not prev or value == prev[key]:
                continue
            event = dict(frame=f, group=key, old=prev[key], new=value)
            if value < prev[key]:
                event.update(cash=cash, stocks=stock, queues=queues)
            events.append(event)
        if 'ledger' in row:
            ledger_rows += 1
            ledger = row['ledger']
            if ledger['balance'] != cash:
                raise ValueError('cash mismatch between metrics and ledger')
            if any(a[0] in GROUPS['factory'] and a[3] is not None and 0 <= a[3] <= 80
                   for a in ledger['assets']):
                if last_hp_frame is None or f - last_hp_frame != TICK:
                    crisis.append(dict(first=f, last=f, cash=cash, queues=queues))
                last_hp_frame = f
                crisis[-1]['last'] = f
                low['samples'] += 1
                for cutoff in (0, 30, 100, 300):
                    if cash > cutoff:
                        low[f'gt{cutoff}'] += 1
        prev = stock
    if last is None:
        raise ValueError('no public samples')
    goals = Counter(p for tick in moves_tail for p in tick)
    routes = sum(goals.values())
    top = sum(n for _, n in goals.most_common(4))
    lost_contact = last_seen is not None and len(moves_tail) >= 32
    return dict(
        last=last, end=prev, openings=openings, first_target=first_target,
        stock_changes=events, peak_tanks=peak, last_attack=last_attack,
        last_seen=last_seen, no_contact_tail_samples=len(moves_tail),
        tail_routes=routes, tail_top4=top, tail_destinations=len(goals),
        check_search=lost_contact and routes >= 64 and 4 * top >= 3 * routes,
        low_cash_frames_before_10k=starved,
        factory_wrench_orders=repair_frames, ledger_samples=ledger_rows,
        factory_low_hp_samples=dict(low) if ledger_rows else None,
        first_timer=first_timer, timer_peak=timer_peak,
        lab_yard_samples=opportunities, lab_cash_ge_2000=funded, lab_cash_peak=lab_cash,
        peak_factories=peak_factories, siege_order_windows=episodes,
        factory_low_hp_windows=crisis if ledger_rows else None,
    )


def game(path: Path):
    summary = path / 'summary.json'
    if not summary.is_file() or summary.stat().st_size > 1024 * 1024:
        raise ValueError('missing or oversized game summary')
    info = json.loads(summary.read_text(encoding='utf-8-sig'))
    result = {key: info[key] for key in ('outcome', 'side', 'map', 'swap', 'seed', 'frames')}
    if result['outcome'] not in OUTCOMES:
        raise ValueError('unrecognized outcome')
    if result['outcome'] != 'invalid':
        result.update(audit(lines(path / 'ares.tsv'), lines(path / 'ares.jsonl')))
        if not 0 <= result['frames'] - result['last'] <= TICK:
            raise ValueError('incomplete observation tail')
    return result


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('root', type=Path, help='one completed league run directory')
    args = cli.parse_args()
    counts = Counter()
    try:
        games = sorted(args.root.glob('[0-9][0-9][0-9][0-9]'))
        if not games:
            raise ValueError('no numbered cases')
        for p in games:
            report = game(p)
            counts[report['outcome']] += 1
            print(json.dumps(dict(case=p.name, **report), sort_keys=True))
        print(json.dumps(dict(outcomes=counts), sort_keys=True))
    except (OSError, ValueError, KeyError, IndexError, AttributeError, TypeError) as e:
        cli.error(f'{type(e).__name__}: {e}')


if __name__ == '__main__':
    main()
