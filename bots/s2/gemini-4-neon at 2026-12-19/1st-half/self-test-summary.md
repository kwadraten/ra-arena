# Self-Test Summary — koreabot

## Build Verification
- Built cleanly with `python3 tools/build-cpp-bot.py --bot bots/koreabot --out <staging>` under `g++-13.3.0` (`-std=c++20 -O2`, Linux x64).
- Verified zero protocol errors, zero CPU limit violations (average ~1–3 ms/step, peak ~10–20 ms/step against 600 ms budget), and zero invalid actions after removing parameterized `enter`/`plant_c4` calls that can trigger engine-validation rejections.

## 4-Map / 4-Mode Self-Test Coverage (`unitCount: 0`, `startingCredits: 10000`, `superweapons: true`, `crates: false`, `mcvRedeploy: true`)
1. **Battle (`XMP32S8.MAP`, `yr:battle`)**:
   - Tested vs `native-medium`, `native-brutal`, `ares`, `vanguard`.
   - Full macro loop confirmed: `GACNST -> GAPOWR -> GAPILE -> GAREFN -> GAWEAP -> GAAIRC -> GATECH`, `CMIN` harvesting, `GAPILL` defense, `MTNK`/`FV`/`MGTK`/`SREF` army production, scouting, and combat engagement without faults.
2. **Meatgrind (`TOUROFEGYPT.MAP`, `yr:meatgrind`)**:
   - Tested vs `native-medium`, `native-brutal`, `ares` (both normal and swapped spawns).
   - Confirmed close-spawn defense (`GAPILE` + `GAPILL` + `E1`/`GGI` + `MTNK`), `CMIN` economy, and zero faults.
3. **NavalWar (`XTsunami.MAP`, `yr:navalwar`)**:
   - Tested vs `native-brutal` (side 9 Yuri) and `ares` (side 6 Iraq).
   - Confirmed immediate capture of both island `CAOILD` derricks, `GAAIRC` + `BEAG` coordinated strikes, `GAYARD` + `DEST`/`DLPH`/`CARRIER`/`AEGIS` naval fleet, `GAROBO` + `ROBO` amphibious hover tanks, and `GATECH` + `GASPYSAT` map reveal with zero faults.
4. **MegaWealth (`XMP10S4.MAP`, `yr:megawealth`)**:
   - Tested vs `native-brutal` (side 9 Yuri), `ares` (side 6), `vanguard` (sides 6 and 9, both normal and swapped spawns).
   - Confirmed `GAYARD` + `LCRF` amphibious ferrying of `ENGINEER`s across water to capture central-island `CAOILD` derricks (up to 6/8 captured), `BEAG` + `JUMPJET` + `DEST` raids, and decisive VERA victories against `vanguard` on both spawn directions (e.g., win in ~17,300–17,650 frames, 0 losses).
