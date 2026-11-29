"""Run reproducible, seat-swapped Iron matches. Store every config and replay.

python tools/iron-benchmark.py runs/iron-eval --cases dune b2 ice soviet pressure
"""
import argparse
import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CASES = {  # map, Iron country, opponent country (None = Lua opponent), seed
    'dune': ('PCOFDUNE.MAP', 2, 3, 498121141),
    'b2': ('b2', 2, 8, 938721),
    'ice': ('ice', 2, 0, 31079),
    'soviet': ('PCOFDUNE.MAP', 8, 2, 71081),
    'holdout': ('XMP02T2.MAP', 0, 7, 175321),
    'pressure': ('b2', 2, None, 938721),
    'skyraid': ('b2', 2, None, 142915167),
    'ore-control': ('b2', 2, None, 142915167),
    'siege-pivot': ('b2', 2, None, 142915167),
    'blackout': ('b2', 2, None, 142915167),
    'backdoor': ('b2', 2, None, 142915167),
    'drone-rush': ('b2', 8, None, 142915167),
    'radiation-drop': ('b2', 6, None, 142915167),
    'magnet-raid': ('b2', 9, None, 142915167),
    'lifeboat': ('ISLEOFOADES.MAP', 2, None, 142915167),
    'plot': ('plot', 2, 3, 58213),  # optional community map in runtime/maps
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path)
    parser.add_argument('--cases', nargs='+', choices=CASES, default=['dune','b2','ice','soviet','holdout','pressure'])
    parser.add_argument('--iron', type=Path, help='use an existing Iron directory or single-file snapshot (default: bots/iron)')
    parser.add_argument('--runner', type=Path, help='already-built RaArena executable or RaArena.dll')
    parser.add_argument('--lua-worker', choices=('auto','aot','jit'), help='Lua worker for every round')
    parser.add_argument('--trace', choices=('own','none'), help='trace retention (replays and results are always saved)')
    parser.add_argument('--observe', choices=('iron','opponent'), default='iron',
                        help='seat to retain when writing own-view trace')
    parser.add_argument('--max-game-minutes', type=int, choices=range(1,61), metavar='1..60', default=60,
                        help='per-round game clock (default: 60 minutes)')
    args = parser.parse_args()
    if args.runner and not args.runner.is_file():
        parser.error(f'runner not found: {args.runner}')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    rows = []
    # Snapshot once: later source edits cannot mix different bots in one suite.
    src_iron = args.iron.resolve() if args.iron else (ROOT / 'bots' / 'iron')
    if not src_iron.is_dir():
        raise SystemExit(f'--iron must be a bot directory: {src_iron}')
    iron = out / 'iron'
    shutil.copytree(src_iron, iron)
    iron_spec = {'kind': 'lua', 'path': str(iron)}
    h = hashlib.sha256()
    for f in sorted(p for p in iron.rglob('*') if p.is_file()):
        rel = f.relative_to(iron).as_posix().encode('utf-8')
        h.update(rel + b'\0' + f.read_bytes() + b'\0')
    digest = h.hexdigest()
    runner = [str(args.runner.resolve())] if args.runner else ['dotnet', 'run', '--project', 'dotnet/Arena', '-c', 'Release', '--no-build', '--']
    if args.runner and args.runner.suffix.lower()=='.dll':
        runner.insert(0,'dotnet')
    for name in args.cases:
        map_name, side, ai, seed = CASES[name]
        cfg = dict(rules='full', side=side, scenarioSeed=seed, repeats=2 if ai is not None else 1,
                   startingCredits=10000, unitCount=0, maxGameMinutes=args.max_game_minutes, botMs=600,
                   superweapons=False, intervalFrames=4 if map_name == 'PCOFDUNE.MAP' else 16,
                   bots={'iron': iron_spec})
        if map_name == 'XMP02T2.MAP':
            cfg.update(veraMap=map_name, rally=[95,104], waypoints=[0,1])
        elif map_name == 'ISLEOFOADES.MAP':
            cfg.update(veraMap=map_name, rally=[91,96], waypoints=[0,3], shortGame=True)
        elif map_name == 'PCOFDUNE.MAP':
            cfg.update(veraMap=map_name, rally=[69, 68], waypoints=[0, 1])
        else:
            cfg.update(map=map_name)
        opponent_digest = None
        if ai is None:
            source = ROOT / 'bots' / ('pressure' if name=='pressure' else f'sparring/{name}')
            snapshot = out / name
            shutil.copytree(source, snapshot)
            h_opp = hashlib.sha256()
            for f in sorted(p for p in snapshot.rglob('*') if p.is_file()):
                rel = f.relative_to(snapshot).as_posix().encode('utf-8')
                h_opp.update(rel + b'\0' + f.read_bytes() + b'\0')
            opponent_digest = h_opp.hexdigest()
            cfg['bots'][name] = str(snapshot)
        else:
            cfg['nativeAiSide'] = ai
        cfg['traceBot'] = name if ai is None and args.observe=='opponent' else 'iron'
        path = out / f'{name}.json'
        path.write_text(json.dumps(cfg, indent=2), encoding='utf-8')
        run = out / name
        worker = ['--lua-worker', args.lua_worker] if args.lua_worker else []
        if args.trace: worker.extend(['--trace',args.trace])
        proc = subprocess.run([*runner, 'run', '--engine', 'vera', '--mode', 'headless', *worker, '--config', str(path),
                               '--out', str(run)], cwd=ROOT)
        results = run / 'results.jsonl'
        if not results.exists():
            raise SystemExit(f'{name}: missing results (exit {proc.returncode})')
        games = [json.loads(line) for line in results.read_text(encoding='utf-8').splitlines()]
        if [r['id'] for r in games] != [1, 2]:
            raise SystemExit(f'{name}: incomplete pair ({len(games)} rows)')
        for r in games:
            verified = r.get('nativeBrutalVerified') if ai is not None else None
            winner = r['bots'].get(r.get('winner'))
            iron_seat = next(k for k, bot in r['bots'].items() if bot == 'iron')
            rows.append(dict(case=name, round=r['id'], status=r['status'], winner=winner, reason=r.get('reason'),
                             verified=verified, frames=max(r['frames']), stateHash=r.get('stateHash'),
                             ironSha256=digest, opponentSha256=opponent_digest, ironSeat=iron_seat, ironWaypoint=r['waypoints'][iron_seat],
                             faults=r.get('faults')))
        (out / 'summary.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
    print(json.dumps(rows, indent=2))
    if any(r['status'] not in ('finished', 'draw', 'timeout') or r['verified'] is False for r in rows):
        raise SystemExit('At least one match was invalid, forfeited or unverified; see summary.json')


if __name__ == '__main__':
    main()
