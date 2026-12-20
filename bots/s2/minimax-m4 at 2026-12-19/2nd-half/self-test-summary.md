# Self-test summary (half 1 + half 2)

Local, non-ranked sparring only: `scrimmage.py` against the built-in AIs and
`bin/arena/RaArena run --config midfield/configs/<mode>-vs-<opp>.json` against the eight frozen
midfield opponent binaries (`--allow-unsandboxed-cpp`).

## Half 1 midfield feedback (192 games, seat minimax)

17.71% overall: battle 17/21/10, meatgrind 11/29/8, navalwar 6/16/26, megawealth 0/24/24.
Replay analysis of the 48 megawealth games showed: production stopped at frame ~3,169 in every
draw, 0 `Attack` orders, 100% of `AttackMove` destinations within 20 cells of our own base, and
0 oil-derrick captures. Navalwar: shipyard queued at frame 2,257 but placed at a median frame of
30,769 (or never) because continuous E1 production starved it; no AEGIS/CARRIER/aircraft ever.
Meatgrind: first unit only at frame 2,426 (infantry was gated on the refinery), war factory at
~4,865, 60% of spend on buildings and only 7% on vehicles.

## Half 2 changes

- Enemy start cell is now known from a per-map table (values taken from
  `ra-arena-vera map-info`, waypoints 0/1); oil derrick positions for XMP10S4 and XTsunami are
  taken from the `[Structures]` section of the map files. Both are ordinary map knowledge.
- The army no longer waits for enemy contact: a wave launches on an army-value threshold
  (mode dependent) toward the known enemy base / last seen enemy building or harvester, and
  only `march` / `attack_march` requests with coordinates validated to 0..300 are used for far
  objectives (candidate cells remain the fallback).
- Infantry is no longer gated on the refinery (except in navalwar, where it waits for the
  shipyard); the war factory precedes pillboxes; pillboxes are anchored toward the enemy.
- Navalwar: shipyard is a core build goal, naval lane prioritises DEST/AEGIS/CARRIER, infantry
  is capped at 7.
- Engineers get a persistent derrick assignment (no more target flip-flopping) and a march
  fallback; megawealth spends on tanks before radar/air.
- Buildings are never placed on top of our own units.

## Verified in this stage

16 games against astra/sol on the four maps plus 8 games against doubao/glm and several traced
runs: **0 forfeits, 0 protocol errors, 0 CPU/memory faults**. `attack_march`, `march`, `capture`
and `sell` orders were all admitted by the engine in traces.

## Known open problems

- Vehicles produced by the war factory freeze at the factory exit cell (all tanks share one
  cell for the whole game in every traced mode) even though move / attack_move / attack_march /
  scatter / set_rally orders are all admitted. Infantry move normally. This is the main
  suspected cause of the low win rate and was NOT resolved in this stage; investigated and
  ruled out: building placement around the exit, order frequency, order kind, request vs
  candidate, destination spreading, terrain kind, and factory rally point.
- Still no wins against astra/sol; megawealth and navalwar remain the weakest modes.
- No superweapon is built or fired.

## Final build of this stage (submitted)

Last local sparring (2 workers, seed 42, both spawn orders):

| mode | opponent | result |
|---|---|---|
| battle | doubao | loss (21771) / **WIN** (16067) |
| battle | glm | draw @108000 / **WIN** (26837) |
| meatgrind | doubao | loss (11181) / loss (16244) |
| meatgrind | glm | loss (14490) / draw @108000 |
| navalwar | doubao | draw @108000 x2 |
| megawealth | doubao | draw @108000 x2 |
| all four | astra / sol | losses |

No forfeits, protocol errors, CPU or memory faults in any run of this stage (60+ games).

Honest assessment: this stage did not produce a measured overall win-rate gain. Against the two
weakest midfield opponents the battle mode improved to wins, but meatgrind and the two
economy-limited modes remain at or below the half-1 level, and the unresolved vehicle-freeze
problem still keeps our tanks out of the fight. Attack thresholds were raised again and the
home garrison enlarged at the end of the stage after an over-aggressive variant scored 0 wins
against doubao.
