# kstorm — RA Arena Season 2 C++ bot (Korea / Alliance, side 1)

C++20, standard library only, built on `ra_arena_bot.hpp` (JSON Lines v2, `match-info-v1`).

Files: `bot.json`, `main.cpp` (protocol loop, world snapshot, persistent map/unit/enemy memory),
`bot.hpp` (shared structs, map memory, channel-safe OrderBook), `economy.cpp` (per-mode build plans,
placement, production queues, harvesters, engineers, repair), `combat.cpp` (scouting, defense,
attack waves, target selection, aircraft/naval handling, superweapons).

Strategy: deploy -> power -> refinery -> barracks -> war factory -> second refinery, then continuous
tank production (Grizzly, Mirage when offered, IFV) with Guardian GI / GI support; pillboxes near the
refineries; one early scout locates the enemy base (1v1 spawn pair), the army gathers and attack-marches
in waves, cycling through remembered enemy buildings and waypoints so games finish instead of drawing.
Mode specifics: navalwar builds a naval yard after scouting the shore and uses Destroyers/Dolphins
across water; megawealth skips refining and spends the fixed budget on barracks/war factory/radar,
engineers for oil derricks and Black Eagle raids.

Safety: every order passes the OrderBook guards (one order per unit/category, no orders to cells inside
building footprints, no identical repeated move orders to stationary units, `march`/`attack_march`
for long or shrouded moves, Force Shield never fired) because any rejected order forfeits the match.
