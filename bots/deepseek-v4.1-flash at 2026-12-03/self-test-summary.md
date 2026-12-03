# rhino — self-test summary

Platform: Linux x64 (Debian 13), `g++ 14.2.0`, engine `ra-arena-vera 0.1.0`
(VR1 v6), Arena `RaArena` 0.1.0. Windows x64 is the ranked platform; this
document records local functional self-tests only.

## Build

```sh
python3 tools/build-cpp-bot.py --bot "$PWD/bots/rhino" --out "$PWD/runtime/cpp-bots/rhino-final"
# built linux-x64 bot ... toolchain=g++-14.2.0
```

Clean build from the submitted sources; headers are collected automatically.
The staged binary is a normal `linux-x64` ELF (Windows ranking build is produced
by the host's MSVC staging step).

## Protocol / forfeit checks

Across >80 recorded self-test games the bot never forfeited and never produced a
protocol fault:

- all four maps, all four sparring bots;
- starting credits 5000 / 10000 / 20000;
- initial army 0 and 10;
- superweapons off and on;
- 8–35 game-minute runs, including the official sparring templates;
- 0 `invalid_action`, 0 `protocol_error`, 0 `timeout` faults, 0 CPU-limit
  faults. Trace summaries report p99 wall time under 5 ms and p99 CPU far
  below the 600 ms budget.

## Sparring results — 15-minute matrix

Seed 498121141, 10 000 credits, 0 initial units, superweapons off.
Result key: W/L/D from the contestant's point of view.

| map       | themelios | stardust | iron | turtle |
|-----------|-----------|----------|------|--------|
| ice       | W         | D        | D    | D      |
| hail-mary | W         | L        | L    | W      |
| egypt     | D         | D        | L    | D      |
| dune      | L         | D        | L    | L      |

## Longer / varied checks

| map       | opponent  | settings                     | result |
|-----------|-----------|------------------------------|--------|
| ice       | themelios | 10k, 0 units, no SW, 35 min  | W 455 s |
| ice       | themelios | 10k, 0 units, no SW, 35 min  | D (cap) |
| ice       | iron      | 10k, 0 units, no SW, 35 min  | W 897 s |
| ice       | themelios | 5k, 10 units, SW on          | L      |
| hail-mary | turtle    | 20k, 10 units, no SW         | D      |
| egypt     | iron      | 5k, 0 units, SW on           | L      |
| dune      | stardust  | 20k, 10 units, SW on         | D      |
| dune      | turtle    | 10k, 0 units, no SW, 35 min  | L      |

No game in any of these runs ended by forfeit, crash, stall or invalid action.

## Observed strengths / weaknesses

- Strong on ice and hail-mary against mixed/allied bots: the home guard plus
  flak cannons and a 12-tank Rhino group reaches the enemy construction yard
  before the opponent's economy snowballs.
- On dune the opponent's France Grand Cannon / Prism tank composition
  out-ranges the tank group; the bot has no artillery answer in its current
  build order and usually loses that matchup.
- The 5 000-credit openings are the tightest: the delayed war factory lets an
  aggressive opponent reach the base first.
- Neutral oil derricks are captured whenever an engineer can reach them, which
  noticeably improves the mid-game economy.

All four maps were run with the final staged binary and completed base
development, unit production and combat.
