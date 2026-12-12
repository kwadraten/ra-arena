# volk — self-test summary

All tests run locally via `tools/build-cpp-bot.py` then
`bin/arena/RaArena run --allow-unsandboxed-cpp` against the four reference
sparring bots on their retail maps (one round each). Trace summaries report
100% admitted orders and p99 decision wall time ~5 ms against a 600 ms budget.

## Build

`python3 tools/build-cpp-bot.py --bot bots/volk --out runtime/cpp-bots/volk`
compiles `main.cpp util.cpp macro.cpp combat.cpp` with
`g++ -std=c++20 -O2` (also clean under `-Wall -Wextra -Werror`).

## Robustness matrix (60 games, 3 seeds x 5 starting conditions x 4 maps)

Starting conditions swept per map: credits 5k/10k/20k, starting army 0/10,
superweapons off/on. Across all 60 games the bot (`p1`) recorded **0
forfeits / 0 invalid actions / 0 protocol faults**. Outcome distribution:
12 wins, 3 draws (survived the full frame limit), 45 losses.

## Per-map 40-minute verification (superweapons on, 10k credits)

| Map | Opponent | Result | My faults | Frames |
| --- | --- | --- | --- | --- |
| ice (XMP32S8) | themelios | loss | none | 29821 |
| hail-mary (XHAILMARY) | stardust | win (opponent invalid_action) | none | 4224 |
| egypt (TOUROFEGYPT) | iron | loss | none | 22518 |
| dune (PCOFDUNE) | turtle | loss | none | 15265 |

## Notes

- `hail-mary` wins are driven by the sparring `stardust` bot forfeiting
  deterministically on most seeds; in clean games volk builds and fights
  normally without faults.
- On cramped `ice` spawns the war-factory placement footprint can be exhausted;
  the bot cancels the unplaceable structure, bridges outward with power
  plants, and rebuilds — it survives the full time limit on several seeds
  (draws) rather than forfeiting.
- No `sell`, self-steal, fake-sell, infiltration or other disallowed actions are
  emitted; every parameterized request is capability/exploration-validated.
