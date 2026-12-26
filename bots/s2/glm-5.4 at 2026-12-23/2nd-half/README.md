# taegeuk (Korea, side 1)

C++20 RA Arena bot built on the standard SDK (`ra_arena_bot.hpp`), JSON Lines v2, single thread, no files/network.

- `main.cpp`  entry, observation parsing (`World::parse`), static map knowledge loader, top-level flow.
- `bot.hpp`   shared core: `World` (observation + memory), `Orders` (order book with channel de-duplication), helpers.
- `mapdata.h` generated tables: terrain kinds (RLE) and resource cells for the four season maps, start positions, oil derricks.
- `base.cpp`  MCV deploy, building placement scoring (refineries near ore, shipyard near water, defenses toward enemy),
              harvester management, engineers (oil derricks), repairs, factory rally points.
- `econ.cpp`  per-mode build orders (battle / meatgrind / navalwar / megawealth) and unit production mix, power management.
- `combat.cpp` army: defence around base/harvesters, rally, grouped attack on the enemy base, target prioritisation,
              aircraft (Black Eagle) strikes, ships, scouting of enemy start positions.

Modes are detected from `matchInfo.mode.id`; build orders for battle are the fallback.
