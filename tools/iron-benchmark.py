"""Run reproducible, seat-swapped Iron matches. Store every config and replay.

python tools/iron-benchmark.py runs/iron-eval --cases dune b2 ice soviet duel
"""
import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CASES = {  # map, Iron country, opponent country (None = Lua duel), seed
    'dune': ('PCOFDUNE.MAP', 2, 3, 498121141),
    'b2': ('b2', 2, 8, 938721),
    'ice': ('ice', 2, 0, 31079),
    'soviet': ('PCOFDUNE.MAP', 8, 2, 71081),
    'holdout': ('XMP02T2.MAP', 0, 7, 175321),
    'duel': ('b2', 2, None, 938721),
    'pressure': ('b2', 2, None, 938721),
    'plot': ('plot', 2, 3, 58213),  # optional community map in runtime/maps
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path)
    parser.add_argument('--cases', nargs='+', choices=CASES, default=[c for c in CASES if c != 'plot'])
    parser.add_argument('--runner', type=Path, help='already-built RaArena executable')
    parser.add_argument('--lua-worker', choices=('auto','aot','jit'), help='Lua worker for every round')
    parser.add_argument('--trace', choices=('own','none'), help='trace retention (replays and results are always saved)')
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    rows = []
    # Snapshot once: later source edits cannot mix different bots in one suite.
    iron = out / 'iron.lua'
    subprocess.run([sys.executable, 'tools/pack-bot.py', 'bots/iron', '--out', str(iron)], cwd=ROOT, check=True)
    runner = [str(args.runner.resolve())] if args.runner else ['dotnet', 'run', '--project', 'dotnet/Arena', '-c', 'Release', '--no-build', '--']
    digest = hashlib.sha256(iron.read_bytes()).hexdigest()
    for name in args.cases:
        map_name, side, ai, seed = CASES[name]
        cfg = dict(rules='full', side=side, scenarioSeed=seed, repeats=2 if ai is not None else 1,
                   startingCredits=10000, unitCount=0, maxFrames=36000, botMs=600,
                   superweapons=False, intervalFrames=4 if map_name == 'PCOFDUNE.MAP' else 16,
                   bots={'iron': str(iron)})
        if map_name == 'XMP02T2.MAP':
            cfg.update(veraMap=map_name, rally=[95,104], waypoints=[0,1])
        elif map_name == 'PCOFDUNE.MAP':
            cfg.update(veraMap=map_name, rally=[69, 68], waypoints=[0, 1])
        else:
            cfg.update(map=map_name)
        if ai is None:
            opponent, script = ('pressure', 'pressure.lua') if name == 'pressure' else ('classic', 'iron.lua')
            cfg['bots'][opponent] = str(ROOT / 'bots' / script)
        else:
            cfg['nativeAiSide'] = ai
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
            rows.append(dict(case=name, round=r['id'], status=r['status'], winner=winner,
                             verified=verified, frames=max(r['frames']), stateHash=r.get('stateHash'),
                             ironSha256=digest, ironSeat=iron_seat, ironWaypoint=r['waypoints'][iron_seat],
                             faults=r.get('faults')))
        (out / 'summary.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
    print(json.dumps(rows, indent=2))
    if any(r['status'] not in ('finished', 'draw', 'timeout') or r['verified'] is False for r in rows):
        raise SystemExit('At least one match was invalid, forfeited or unverified; see summary.json')


if __name__ == '__main__':
    main()
