# rusbot (Russians, side 8)

C++20 bot for RA Arena Season 2. It uses the standard `ra_arena_bot.hpp` SDK (v2 JSON Lines) and opts into `match-info-v1` so it can read the mode and map.

## Files
- `main.cpp`: the decision loop. It picks a mode, builds structures and units, controls engineers and the land army, runs the navy and fires superweapons.
- `common.h`: shared state, observation parsing, the order book (one order per object or production lane, capped at `maxOrdersPerStep`) and the terrain grid with land/water components.
- `econ.h`: building placement (refinery near ore, shipyard on the coast, defenses facing the enemy), coast and shipyard scouting, and build orders for land and naval maps.
- `army.h`: enemy-building memory, target scoring and per-unit attack/march commands.
- `mapdata.h`: embedded base terrain for the four official maps. It holds start waypoints and neutral buildings only; there are no binaries or data files.

## Strategy
- **Battle / Meatgrind** (land maps): build power, refinery, barracks, war factory, a second refinery, radar and a second war factory. Harvesters come first, then a stream of HTNK with some TTNK. E2 and FLAKT add infantry support, and HTK and FLAKT are added when enemy aircraft appear. The army gathers in front of the base, attacks once it reaches the tank threshold (8, or 7 in Meatgrind; 5 after frame 40000), defends the base when attacked, and retreats after heavy losses.
- **Naval war** (island map): scouts reveal a full 4×4 water block on the coast so the shipyard can be placed. If needed, buildings creep toward the coast first. The navy is SUB, then DRED once the battle lab is up, with HYD added against aircraft. Dreadnoughts bombard buildings from 8–24 cells away while subs escort them.
- **Megawealth** (island map, no refineries): power, barracks, shipyard, war factory, radar and battle lab, then DRED and SUB. Non-essential buildings are sold when money runs low.
- Never queues types that are not on offer. Ready buildings that cannot be placed are cancelled and retried later.
