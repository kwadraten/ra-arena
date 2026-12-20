# kstorm — RA Arena Season 2 C++ bot (Korea / Alliance, side 1)

C++20, standard library only, built on `ra_arena_bot.hpp` (JSON Lines v2, `match-info-v1`).

Files: `bot.json`, `main.cpp` (protocol loop, world snapshot, persistent map/unit/enemy memory),
`bot.hpp` (shared structs, map memory, channel-safe OrderBook), `economy.cpp` (per-mode build plans,
placement, production queues, harvesters, engineers, repair), `combat.cpp` (scouting, defense, group
attacks, aircraft/naval/amphibious handling, end-game exploration, superweapons), `maps.hpp` (static
map knowledge: spawns, derricks, water).

Strategy (second half):
- battle / meatgrind: power -> refinery -> barracks -> refinery -> war factory, miners first (2 per
  refinery, rebuild/flee when threatened, sell fallback when broke), 3 pillboxes toward the enemy, then
  continuous Grizzly/Mirage/IFV production with Guardian GI/GI support, group attacks with >= 8 vehicles
  gathered at a rally, Black Eagles in battle when the enemy has little anti-air.
- navalwar: scout the shore, naval yard early, Destroyer/Dolphin/Aegis fleet crosses the water and
  bombards the enemy base, Black Eagle raids, 2 pillboxes + infantry at home, systematic exploration to
  find remaining enemy buildings. (`march`/`attack_march` capability ladder fixed a late-game forfeit.)
- megawealth: barracks first, six engineers capture the oil derricks (positions from maps.hpp), then
  war factory/air HQ, tanks and Black Eagles, LCRF amphibious ferry toward the enemy island.

Safety: every order passes the OrderBook guards (one order per unit/category, no targets inside building
footprints, no identical repeated move orders to stationary units, `march`/`attack_march` for long or
shrouded moves, Force Shield never fired) because any rejected order forfeits the match.
