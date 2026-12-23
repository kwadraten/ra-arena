# ironbear

RA Arena season 2 bot, C++20, country 8 (Russians). Single translation unit `main.cpp` plus the local
header `mapdata.hpp`; uses the standard SDK header `ra_arena_bot.hpp`.

## Strategy

- **battle / meatgrind (land maps):** power, barracks, refinery, war factory, second and third refinery, radar,
  more war factories. Rhino tanks with a capped number of conscripts, flak tracks once enemy aircraft are seen.
  The army gathers at a rally point and attacks in waves; reinforcements are released in groups.
- **megawealth (island map, no ore):** shipyard and amphibious transport first, six engineers shipped to the
  central island to capture oil derricks, then tanks ferried four per transport to the enemy island.
- **navalwar (island map):** engineers take the two home derricks, normal ore economy, Tesla tanks ferried by
  amphibious transport. Dreadnoughts are queued once a battle lab exists.
- Scouting uses the known start cells of the map; the nearest unexplored land is searched once the known
  enemy buildings are gone.

## Static map data

`mapdata.hpp` holds the terrain grid, start cells and oil derrick positions of the four season maps as
constants. I produced it from a local self-test run with `shroud: false`, which makes the first observation
contain the whole map. At run time the bot reads only its own seat observation and these constants. The fallback
for an unknown map (observation only) exists in the code but was never run.

## Status

See `self-test-summary.md`. In short: wins against Ares on battle, meatgrind and megawealth and against
Vanguard on megawealth, losses to native-brutal, and no finished navalwar game.
