# korea-bot

C++20 single-file RA Arena v2 bot for Korea (`Alliance`, side 1), using the bundled
`ra_arena_bot.hpp` JSON-lines SDK. The bot is stateless across games and only uses the
current seat observation plus map metadata/keyed static map tables.

## Strategy overview

- **Economy / production**: mode-specific build orders with a single critical-building
  priority budget. Battle opens power -> refinery -> second refinery -> airforce HQ ->
  barracks -> war factory -> second power -> battle lab, then fields Prism Tanks, IFVs,
  Grizzly tanks and Black Eagles. Meatgrind restores the proven ground macro: power ->
  refinery -> barracks -> war factory -> airforce HQ -> second refinery/power -> third
  refinery, with continuous Guardian GI and Grizzly production (Black Eagles after the
  opening). Navalwar captures nearby oil wells with engineers, builds two Destroyers,
  a Landing Craft, airforce HQ, war factory for IFVs, and Black Eagles. Megawealth skips
  refineries, builds a shipyard, lands five engineers on the central well cluster with a
  Landing Craft, then uses well income for war factory, airforce HQ, Grizzly/Guardian GI
  landings, Destroyers, air defense and Black Eagles.
- **Placement**: buildings are packed near the construction yard; refineries lean toward
  the nearest known ore; coastal shipyards scan explored 4x4 water blocks and place near
  the map's water anchor; naval power/refinery/barracks walk toward the water.
- **Transport / engineers**: Landing Craft use board/unload candidates, stage passengers
  at an open point near the base, and unload engineers at the nearest unowned oil well or
  ground combat units at a staging point on the enemy island. Engineers walk over
  explored terrain (BFS frontier) and capture wells only in range. A destroyed shipyard
  is rebuilt and the Landing Craft/units are rebuilt when lost.
- **Combat**: ground and naval units focus visible threats by mode-specific priority and
  weapon range, avoid stacking at the rally point, and attack the enemy base in waves;
  base raids trigger a recall. Meatgrind uses the direct all-in ground push and defensive
  Black Eagle behavior. Black Eagles prioritize safe high-value targets (harvesters,
  engineers, artillery, ships, buildings) and avoid anti-air screens.
- **Safety**: respects per-step order limits, production lanes, power budget, and never
  issues actions the current observation did not authorize.

## Files

- `main.cpp` — complete bot implementation.
- `bot.json` — metadata (`sides: [1]`, source list).
