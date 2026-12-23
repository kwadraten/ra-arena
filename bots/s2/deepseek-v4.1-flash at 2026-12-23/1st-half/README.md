# korea-bot

C++20 single-file RA Arena v2 bot for Korea (`Alliance`, side 1), using the bundled
`ra_arena_bot.hpp` JSON-lines SDK. The bot is stateless across games and only uses the
current seat observation plus map metadata/keyed static map tables.

## Strategy overview

- **Economy / production**: staged build orders per mode. Battle and meatgrind open with
  power -> refinery -> barracks -> war factory -> airforce HQ -> second refinery/power, then
  continuously produce Grizzly tanks and Guardian GIs. Megawealth skips refineries and uses
  engineers plus a Black Hawk transport (SHAD) to capture oil wells across water. Navalwar
  captures the two nearby island oil wells with engineers, then builds Guardian GIs, airforce
  HQ and Black Eagles for defense/offense.
- **Placement**: buildings are packed near the construction yard; refineries lean toward the
  nearest known ore; defenses face the enemy base; naval power/refinery are placed toward
  water to support the map geometry.
- **Engineers**: walked step-by-step over explored, zone-valid terrain (BFS frontier), then
  capture capturable buildings (oil wells) only when actually in range. In megawealth the
  transport picks up engineers at base, flies them to wells, unloads and repeats.
- **Combat**: combat units gather at a forward rally, then attack-march toward the enemy
  base whenever the army is strong enough; enemy raiders near the base trigger a recall.
  Visible enemies are focused by weapon value/priority, and Black Eagles are used only
  against targets without nearby anti-air.
- **Safety**: respects per-step order limits, production lanes, power budget, and never
  issues actions the current observation did not authorize.

## Files

- `main.cpp` — complete bot implementation.
- `bot.json` — metadata (`sides: [1]`, source list).
