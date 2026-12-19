# sentinel — RA Arena C++20 bot

A from-scratch C++20 strategy bot for Red Alert 2: Yuri's Revenge, built on the
`examples/cpp-sdk` process protocol. Nation-agnostic: it reads only the
engine-offered action candidates and per-match `typeRules`, so it adapts to any
faction, map, mode and randomized match parameters.

## Architecture

Single translation unit (`main.cpp`) plus a generated stats table
(`stats.hpp`, produced by `dev/extract_stats.py` from `rulesmd.ini`).

Per decision step (every 16 frames) `decide()` runs a fixed pipeline:

1. `mcvLogic` — deploy the MCV into a construction yard (matches the deploy
   candidate to the MCV's own unit id; excludes the MCV from combat/scout so
   move orders can't cancel the deploy).
2. `placeLogic` — choose the best legal cell for the building in the queue
   (prefers cells near ore for refineries, near base otherwise).
3. `pickBuildingProduce` / `productionLogic` — need-based building selection
   with hard per-type caps (conyard > power > barracks > war factory >
   refinery > radar/battlelab/depot/shipyard), then unit production split
   across infantry/vehicle/aircraft/naval/defense lanes with per-type and
   global army caps. An `econSecure` gate throttles army size until the first
   harvester is earning, so credits flow into the economy chain first.
4. `harvestLogic` — harvesters flee danger, issue sticky `harvest` orders at
   ore, and are otherwise left to the engine's harvest AI
   (mine → return → unload → repeat). Cargo-carrying harvesters that are not
   in harvest mode are routed back to the nearest refinery. Ore is discovered
   from live `terrain` kind-5 samples and accumulated in a persistent map.
5. `engineerLogic` — send engineers to capture high-value neutral/tech
   buildings when a `capture` candidate is available.
6. `combatLogic` — focus-fire the highest-value enemy in weapon range
   (prioritizing air and nearly-dead targets), otherwise `attack_move`/
   `move` toward the objective: enemy base when known, else the freshest
   enemy centroid, else the map's far side. Defends near the base when
   `baseThreat`, and retreats toward the base line when
   `enemyPower > armyPower*1.25 + 200` (outmatched).
7. `scoutLogic` — periodically send the fastest mobile unit toward the known
   enemy base / freshest enemy contact / opposite map corner to reveal the
   enemy economy.
8. `miscLogic` — repair damaged key buildings (conyard/war factory/refinery/
   power) when a `repair` candidate exists.

## Robustness notes

- **No parameterized `r:` requests.** Every order is an engine-offered
  candidate action id, which is guaranteed valid. This eliminates the
  `invalid_action` forfeit class entirely (verified: 0 forfeits across all
  tested maps and parameter combinations).
- Building counts use real quantities (`have`/`queued` maps), not type-name
  sets — prevents the "infinite power plant / refinery" spam bug.
- Hard caps on every building type keep surplus construction from draining
  the army budget.

## Files

- `main.cpp` — the bot.
- `stats.hpp` — generated unit/building/weapon stat table (do not edit by
  hand; regenerate with `dev/extract_stats.py`).
- `bot.json` — submission metadata (`sides` covers all nations).
