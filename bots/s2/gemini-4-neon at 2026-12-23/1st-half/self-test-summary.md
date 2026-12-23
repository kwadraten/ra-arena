# Valkyrie (`bots/valkyrie`) Self-Test Summary

- **Bot**: `valkyrie` v1.0.0, C++20 (`g++-13.3.0`), country: Korea (`sides: [1]`, `Alliance`).
- **Build check**: Verified clean via `python3 tools/build-cpp-bot.py --bot bots/valkyrie --out /tmp/opencode/stage/valkyrie_final` (zero errors, whitelisted UTF-8 C++20 files only).
- **CPU / Safety check**: Trace profiling on 36,000-frame `yr:battle` vs Ares showed `avg_cpuMs = 11.01 ms`, `max_cpuMs = 30.00 ms` (budget 600 ms/step), `max_wallMs = 18.15 ms`, zero crashes, zero protocol errors, zero invalid actions/forfeits across all tested runs.

## Mode & Map Self-Test Highlights
- **Meatgrind (`TOUROFEGYPT.MAP`, `yr:meatgrind`)**:
  - Beat Ares (`side: 6`) decisively in 23,547 frames (523s): 10 enemy buildings destroyed, 0 lost, 63 kills vs 23 losses, utilizing Korea's unbanned `BEAG` Black Eagles + double War Factory Grizzly/IFV + pyramid garrisoning.
- **Naval War (`XTsunami.MAP`, `yr:navalwar`)**:
  - Beat Ares (`side: 6`) decisively in 46,518 frames (1,034s): 10 enemy buildings destroyed, 0 lost, 91 kills vs 49 losses, combining instant home Oil Derrick capture, coastal build-chaining for `GAYARD`, Black Eagles, Destroyer/Aegis/Carrier/Dolphin naval control, and hover `ROBO` tank island raids.
- **Megawealth (`XMP10S4.MAP`, `yr:megawealth`)**:
  - Beat Ares (`side: 6`) decisively in 48,236 frames (1,072s): 5 enemy buildings destroyed, 0 lost, 25 kills vs 19 losses, using coastal scouting + `LCRF` Hover Transport engineer drops on central Oil Derricks (+29,280 net inflows vs opponent's 3,454), Black Eagles, Destroyers, and Rocketeers.
- **Battle (`XMP32S8.MAP`, `yr:battle`)**:
  - Verified full tech progression (`GAREFN` x3, `GAWEAP` x2, `GATECH`, `GAOREP`, `GAAIRC` x2, `SREF`/`MGTK`/`FV`/`BEAG`, superweapon support) and clear-cell approach pathing against Ares, Vanguard, and native AI.
- **Swapped-spawn final build smoke test**:
  - Passed all 4 modes (`battle`, `meatgrind`, `navalwar`, `megawealth`) with `--swap` on the final build (`invalid=0`, zero forfeits).
