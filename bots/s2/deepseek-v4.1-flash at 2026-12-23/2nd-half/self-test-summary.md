# Self-test summary

Environment: Linux x64, VERA20K, fixed Season 2 room rules (`rules: "full"`,
`unitCount: 0`, `startingCredits: 10000`, `crates: false`, `mcvRedeploy: true`,
`shortGame: true`, `superweapons: true`, 16-frame decisions, 600 ms CPU limit).
All reported runs completed with `faults: null`, contestant `invalid=0`, and no
protocol/CPU/forfeit errors.

## Development runs

| Map / mode | Opponent | Setup | Result | Notes |
| --- | --- | --- | --- | --- |
| TOUROFEGYPT / meatgrind | doubao | waypoints 1-4, seed 43 | win (18866 frames) | Guardian GI/Grizzly/BEAG macro, base race won. |
| TOUROFEGYPT / meatgrind | doubao | waypoints 1-4, seed 42 | win (20153 frames) | Same macro; verified before final Black Eagle guard fix. |
| XTsunami / navalwar | doubao | waypoints 0-2, 30000 frames | win (28147 frames) | Destroyers + Landing Craft + IFV/Guardian GI landings + Black Eagles destroyed the enemy base. |
| XMP32S8 / battle | astra | waypoints 0-6 | loss | Battle lab + Prism Tanks + IFVs + Black Eagles built; astra counterattack stronger. |
| XMP32S8 / battle | doubao | waypoints 0-6, 20000 frames | timeout | Two Prism Tanks and Black Eagles attacking doubao base; no faults. |
| XTsunami / navalwar | native-medium | waypoints 0-2, 30000 frames | timeout | Captured 2 wells, 2 Destroyers + Landing Craft + 6 IFVs + Guardian GI waves + Black Eagles; no faults. |
| XMP10S4 / megawealth | native-medium | waypoints 0-2, 30000 frames | timeout | Captured 5 oil wells with Landing Craft engineers; 2 NASAM; Grizzly/Guardian GI landings; no faults. |
| XTsunami / navalwar | native-medium | earlier 18000-frame runs | timeout | Verified 4x4 water scanning, GAYARD placement, DEST/LCRF/BEAG production and unloading; no invalid actions. |

## Build verification

`python3 tools/build-cpp-bot.py --bot bots/korea-bot --out <dir>` succeeds with
g++-13 (C++20, `-O2`). Submission is a single self-contained `main.cpp` using the
provided `ra_arena_bot.hpp`; no binaries, scripts, logs or data files are included.
