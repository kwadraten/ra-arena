"""Run Iron vs native Brutal and seat-swapped C++ sparring matches.

First stage the organizer bots with tools/stage-cpp-sparring.py. For example:
    python tools/iron-benchmark.py runs/iron-eval --sparring-root runtime/sparring --cases dune b2 ice soviet themelios stardust
Copies staged artifacts and pins executable hashes in the match configurations.
"""
import argparse
import hashlib
import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CASES = {  # map, Iron country, native country or C++ opponent, seed
    'dune': ('PCOFDUNE.MAP', 2, 3, 498121141),
    'b2': ('b2', 2, 8, 938721),
    'ice': ('ice', 2, 0, 31079),
    'soviet': ('PCOFDUNE.MAP', 8, 2, 71081),
    'holdout': ('XMP02T2.MAP', 0, 7, 175321),
    'themelios': ('b2', 2, 'themelios', 938721),
    'stardust': ('b2', 2, 'stardust', 142915167),
    'plot': ('plot', 2, 3, 58213),
}
ARTIFACT_FILES = ('bot.json', 'build.json', 'bot.exe')


def staged_spec(path):
    if not all((path / name).is_file() for name in ARTIFACT_FILES):
        raise ValueError(f'Expected a Windows C++ staged artifact at {path}; run tools/stage-cpp-sparring.py first')
    build = json.loads((path / 'build.json').read_text(encoding='utf-8-sig'))
    sha = hashlib.sha256((path / 'bot.exe').read_bytes()).hexdigest()
    if build.get('target') != 'win-x64' or build.get('binarySha256') != sha:
        raise ValueError(f'Wrong artifact target or binary hash at {path}')
    return dict(kind='cpp', path=str(path), sha256=sha)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path)
    parser.add_argument('--cases', nargs='+', choices=CASES, default=['dune', 'b2', 'ice', 'soviet', 'holdout', 'themelios'])
    parser.add_argument('--sparring-root', type=Path, required=True, help='staged artifact parent from stage-cpp-sparring.py')
    parser.add_argument('--iron', type=Path, help='override Iron with another staged artifact directory')
    parser.add_argument('--runner', type=Path, help='already-built RaArena.exe or RaArena.dll')
    parser.add_argument('--trace', choices=('own', 'none'), help='trace retention (replays and results are always saved)')
    parser.add_argument('--observe', choices=('iron', 'opponent'), default='iron',
                        help='seat to retain when writing own-view trace')
    parser.add_argument('--max-game-minutes', type=int, choices=range(1, 61), metavar='1..60', default=60,
                        help='per-round game clock (default: 60 minutes)')
    args = parser.parse_args()
    if args.runner and not args.runner.is_file():
        parser.error(f'runner not found: {args.runner}')
    if len(set(args.cases)) != len(args.cases):
        parser.error('--cases cannot contain duplicates')
    opponents = {CASES[name][2] for name in args.cases if isinstance(CASES[name][2], str)}
    sources = {'iron': (args.iron or args.sparring_root / 'iron').resolve(),
               **{name: (args.sparring_root / name).resolve() for name in sorted(opponents)}}
    try:
        for source in sources.values():
            staged_spec(source)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))

    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    snapshots = {}
    for name, source in sources.items():
        snapshot = out / 'bots' / name
        snapshot.mkdir(parents=True)
        for file in ARTIFACT_FILES:
            shutil.copy2(source / file, snapshot / file)
        snapshots[name] = staged_spec(snapshot)
    runner = [str(args.runner.resolve())] if args.runner else [
        'dotnet', 'run', '--project', 'dotnet/Arena', '-c', 'Release', '--no-build', '--']
    if args.runner and args.runner.suffix.lower() == '.dll':
        runner.insert(0, 'dotnet')

    rows = []
    for name in args.cases:
        map_name, side, opponent, seed = CASES[name]
        native = isinstance(opponent, int)
        cfg = dict(rules='full', side=side, scenarioSeed=seed, repeats=2 if native else 1,
                   startingCredits=10000, unitCount=0, maxGameMinutes=args.max_game_minutes, botMs=600,
                   superweapons=False, intervalFrames=4 if map_name == 'PCOFDUNE.MAP' else 16,
                   bots={'iron': snapshots['iron']})
        if map_name == 'XMP02T2.MAP':
            cfg.update(veraMap=map_name, rally=[95, 104], waypoints=[0, 1])
        elif map_name == 'PCOFDUNE.MAP':
            cfg.update(veraMap=map_name, rally=[69, 68], waypoints=[0, 1])
        else:
            cfg.update(map=map_name)
        if native:
            cfg.update(nativeAiSide=opponent, nativeAiDifficulty='brutal')
        else:
            cfg['bots'][opponent] = snapshots[opponent]
        cfg['traceBot'] = opponent if not native and args.observe == 'opponent' else 'iron'
        if args.trace:
            cfg['trace'] = args.trace
        path = out / f'{name}.json'
        path.write_text(json.dumps(cfg, indent=2) + '\n', encoding='utf-8')
        run = out / name
        proc = subprocess.run([*runner, 'run', '--engine', 'vera', '--mode', 'headless', '--config', str(path),
                               '--out', str(run)], cwd=ROOT)
        results = run / 'results.jsonl'
        if not results.exists():
            raise SystemExit(f'{name}: missing results (exit {proc.returncode})')
        games = [json.loads(line) for line in results.read_text(encoding='utf-8-sig').splitlines()]
        if [r['id'] for r in games] != [1, 2]:
            raise SystemExit(f'{name}: incomplete pair ({len(games)} rows)')
        for r in games:
            verified = r.get('nativeBrutalVerified') if native else None
            winner = r['bots'].get(r.get('winner'))
            iron_seat = next(k for k, bot in r['bots'].items() if bot == 'iron')
            rows.append(dict(case=name, round=r['id'], status=r['status'], winner=winner, reason=r.get('reason'),
                             verified=verified, frames=max(r['frames']), stateHash=r.get('stateHash'),
                             ironSha256=snapshots['iron']['sha256'],
                             opponentSha256=None if native else snapshots[opponent]['sha256'],
                             ironSeat=iron_seat, ironWaypoint=r['waypoints'][iron_seat],
                             faults=r.get('faults'), botWorkers=r.get('botWorkers')))
        (out / 'summary.json').write_text(json.dumps(rows, indent=2) + '\n', encoding='utf-8')
        if proc.returncode not in (0, 2):
            raise SystemExit(f'{name}: runner exit {proc.returncode}; see summary.json')
    print(json.dumps(rows, indent=2))
    if any(r['faults'] or r['status'] not in ('finished', 'draw', 'timeout') or
           (isinstance(CASES[r['case']][2], int) and r['verified'] is not True) for r in rows):
        raise SystemExit('At least one match was invalid, forfeited or unverified; see summary.json')


if __name__ == '__main__':
    main()
