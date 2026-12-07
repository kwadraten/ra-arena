# polaris self-test summary

Tested build: `bots/polaris` as submitted, built by `tools/build-cpp-bot.py` for linux-x64 with
g++ 14.2.0.  The binary that played the matches is `binarySha256`
f3918efff6fc5e5907fa04a27c09044b847ef540f8d9647843a4947daff0fcc9, and rebuilding the submitted
directory after this file was written produced the same binary byte for byte.  The build tool's
`sourceSha256` covers every file of the directory, so it moves with this file: at the time of the
matches it was 6e938c846c8e90db92060f3617fa4b0041675736be38127051946a15b7ffb7aa.

How it was run: 1v1 matches against the four sparring bots in `runtime/cpp-sparring`, through
`bin/arena/RaArena run` with `--allow-unsandboxed-cpp`, lockstep timing, a 35-minute cap and the
ladder's maps and setting ranges.  Linux runs are not ranked and the official re-test is on
Windows x64, so the numbers below are indicative.

## Results

| run | map | opponent | seat | credits | units | superweapons | result | steps | max CPU/step | late | faults | timing fault | deploy / produce / place | attack orders |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| f4-ice-1-themelios | ice | themelios | 1 | 10000 | 0 | off | win | 3339 | 20.0 ms | 0 | None | None | 1 / 124 / 21 | 4407 |
| f4-ice-2-stardust | ice | stardust | 2 | 20000 | 10 | off | draw (maxFrames reached) | 5907 | 20.0 ms | 0 | None | None | 2 / 64 / 23 | 507 |
| f4-hail-1-iron | hail-mary | iron | 1 | 10000 | 0 | off | win | 846 | 20.0 ms | 0 | None | None | 1 / 24 / 7 | 423 |
| f4-hail-2-themelios | hail-mary | themelios | 2 | 5000 | 10 | on | loss | 1424 | 20.0 ms | 0 | None | None | 1 / 16 / 9 | 1271 |
| f4-egypt-2-iron | egypt | iron | 2 | 10000 | 0 | off | loss | 1571 | 20.0 ms | 0 | None | None | 1 / 54 / 17 | 358 |
| f4-egypt-1-turtle | egypt | turtle | 1 | 20000 | 0 | on | draw (maxFrames reached) | 5907 | 20.0 ms | 0 | None | None | 1 / 217 / 24 | 3410 |
| f4-dune-1-stardust | dune | stardust | 1 | 10000 | 0 | on | loss | 1686 | 20.0 ms | 0 | None | None | 1 / 64 / 15 | 458 |
| f4-dune-2-themelios | dune | themelios | 2 | 20000 | 10 | on | loss | 1833 | 20.0 ms | 0 | None | None | 1 / 57 / 20 | 516 |
| f4-egypt-1-themelios | egypt | themelios | 1 | 5000 | 10 | off | win | 1314 | 20.0 ms | 0 | None | None | 2 / 40 / 14 | 1455 |
| f4-ice-1-turtle | ice | turtle | 1 | 5000 | 10 | on | draw (maxFrames reached) | 5907 | 20.0 ms | 0 | None | None | 1 / 153 / 18 | 5325 |
| f4-dune-2-iron | dune | iron | 2 | 10000 | 0 | off | loss | 1844 | 20.0 ms | 0 | None | None | 1 / 58 / 16 | 603 |
| f4-hail-2-turtle | hail-mary | turtle | 2 | 10000 | 0 | off | win | 2123 | 20.0 ms | 0 | None | None | 1 / 63 / 11 | 1309 |
| f4-dune-1-iron | dune | iron | 1 | 10000 | 0 | off | win | 1459 | 20.0 ms | 0 | None | None | 1 / 59 / 13 | 1173 |

totals: 13 matches, 5 wins, 3 draws, 5 losses
matches with a fault, a timing fault, a late reply or an incomplete step: none
matches without a deploy order: none
matches without an attack order: none


## What the table shows

- 13 matches: 5 wins, 3 draws, 5 losses.  Every map has a win: ice 1W/2D, hail-mary 2W/1L,
  egypt 1W/1D/1L, dune 1W/3L.
- Coverage: both seats, all three treasuries (5000 / 10000 / 20000), both unit counts (0 / 10),
  both superweapon settings and all four sparring bots.
- Operation: every match deployed the MCV, produced buildings and units, placed buildings and
  issued attack orders.
- No forfeits: `faults` and `timingFault` are None in every match, no reply was late, no step was
  incomplete, and every order the bot sent was admitted (the traces record no other outcome).
- CPU: the largest per-step cost the referee recorded is 20 ms - its clock has 10 ms steps -
  against the 600 ms budget; the largest wall time of a step was 36.7 ms.

## Note on the first pass

The first pass of this matrix stopped after ten matches because the disk had filled up: traces
deleted by the test script were kept by the environment's trash.  Two matches were reported
`invalid` ("Unexpected VERA order receipt") and the last two could not start ("No space left on
device").  Those four matches were re-run unchanged - same binary, same settings - on a clean
disk, and the table above is that re-run.  The engine log of the invalid matches was empty and no
fault was attributed to either bot.

## Where it loses

- Superweapons on: 0 wins, 2 draws, 3 losses.  The bot builds and fires no superweapon.
- 5000 credits: 1 win, 1 draw, 1 loss.  20000 credits: 2 draws, 1 loss.
- Seat 2: 1 win, 1 draw, 4 losses.  Seat 1: 4 wins, 2 draws, 1 loss.
- The previous revision scored 3 wins, 2 draws and 7 losses on the first twelve pairings; this
  one scores 4 wins, 3 draws and 5 losses on the same twelve, and wins the extra dune match.
