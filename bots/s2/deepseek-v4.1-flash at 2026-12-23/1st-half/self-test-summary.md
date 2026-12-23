# Self-test summary

Environment: Linux x64, VERA20K 0.5.0, fixed Season 2 room rules
(`rules: "full"`, `unitCount: 0`, `startingCredits: 10000`, `crates: false`,
`mcvRedeploy: true`, `shortGame: true`, `superweapons: true`, 16-frame decisions,
600 ms CPU limit). Every run completed with `faults: null`, contestant `invalid=0`,
no protocol/CPU/forfeit errors and no platform stalls.

## Self-test results (development runs)

| Map / mode | Opponent | Frames | Result | Notes |
| --- | --- | ---: | --- | --- |
| XMP32S8 / battle | native-medium | 26000 | timeout | 3 refineries, Grizzly/Guardian GI/BEAG production, base defense and attack-march to enemy base; repeated raids later overwhelmed the base in a 108000-frame extension. |
| TOUROFEGYPT / meatgrind | native-medium | 26000 | timeout | 13-unit Grizzly/Guardian GI/BEAG force reached and fought at the enemy base. Full 108000-frame run lost after ~690 s to native-medium. |
| XTsunami / navalwar | native-medium | 16000 | timeout | Two nearby island oil wells captured by engineers; Guardian GI/BEAG produced; no faults. (Shipyard relocation disabled after island placement issues.) |
| XMP10S4 / megawealth | native-medium | 12000 | timeout | SHAD transport boards engineers and captures cross-water oil wells (2 wells + sustained income), Grizzly/Guardian GI/BEAG follow-up. Full-length run lost after ~750 s to enemy naval/air. |
| XMP32S8 / battle | ares | 16000 | timeout | Base intact, army marching on visible enemy base; no faults. |
| XMP10S4 / megawealth | vanguard | 12000 | timeout | 2 oil wells captured, defense line intact at cap; no faults. |

## Build verification

`python3 tools/build-cpp-bot.py --bot bots/korea-bot --out <dir>` succeeds with
g++-13 (C++20, `-O2`). Source is a single self-contained `main.cpp` using the
provided `ra_arena_bot.hpp`; no binaries, scripts, logs or data files are included.
