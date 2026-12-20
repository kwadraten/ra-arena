# Self-Test Summary — koreabot (Half 2)

## Build & Protocol Verification
- Built cleanly via `python3 tools/build-cpp-bot.py --bot bots/koreabot --out <staging>` with `g++-13.3.0` (`-std=c++20 -O2`, Linux x64).
- **Zero forfeit losses** across all Half 2 self-tests (~50 matches across all 4 modes and midfield opponents). Root causes of all 10 Half 1 `invalid_action` forfeits were reproduced with `--trace own` and fixed:
  1. Added exact rx-ry playable isometric diamond bounds (`clamp_playable()` / `in_playable_diamond()`) for all 4 maps and replaced out-of-diamond sweep corners with strictly interior diamond sweep points (eliminated all 5 Meatgrind forfeits).
  2. Replaced unbounded Carrier retreat extrapolation with safe shipyard-directed retreat + water-cell clamping (eliminated all 5 NavalWar forfeits).
  3. Removed raw `garrison` requests and strictly validated all parameterized orders.

## Key Half 2 Improvements from Midfield Replay Analysis
1. **Harvester Stall Fix**: Removed raw `Move` orders to refinery on partial cargo (`15–19` bales), eliminating multi-thousand-frame zero-income stalls on Battle/Meatgrind.
2. **Anti-Rush & Land Macro Overhaul (Battle & Meatgrind)**:
   - Removed `!base_under_attack` building-lane freeze; added early Pillbox wall + anti-engineer `ADOG` defense + defensive-umbrella micro + single-toggle `E1`/`GGI` deployment.
   - Upgraded Battle to fast 3-Refinery + 3–4 `CMIN` economy into `GATECH` (`MGTK`/`SREF`) + `BEAG`, and Meatgrind to double-Refinery + continuous `MTNK` + Korea `BEAG`.
   - Fixed false `enemy_has_air` triggers and `enemy_inf_rush` scout false positives.
3. **Island / Naval / MegaWealth Fixes**:
   - Fixed `LCRF` premature shoreline unloading (`dist_to_oil <= 7` and `dist_to_home >= 24`) and added enemy-owned `CAOILD` re-capture + `JUMPJET` coastal water reveal for instant `GAYARD` placement.
   - Fixed `BEAG` rearm detection (exact pad coordinates + 240-frame minimum round-trip cooldown) and excluded submerged targets (`SUB`/`BSUB`/`SQD`/`DLPH`).

## Representative Half 2 Self-Test Results vs Midfield Opponents (Fixed Season 2 Rules)
- **Battle (`XMP32S8.MAP`, `yr:battle`)**:
  - Beat **Astra** (`s0`, seed 42): WIN in 27,815 frames (killScore 41,990 vs 15,615, 0 faults).
  - Beat **Doubao** (`s0`, seed 42): WIN in 22,230 frames; **GLM** (`s0`, seed 42): WIN in 32,435 frames.
- **Meatgrind (`TOUROFEGYPT.MAP`, `yr:meatgrind`)**:
  - Beat **Astra** on both spawns (`s0` seeds 42/44 in 17,963–25,923 frames; `s1` seed 42 in 17,884 frames).
  - Beat **DeepSeek** (`s0` seed 42 in 15,659 frames; `s1` seed 43 former-forfeit in 35,920 frames), **MiniMax** (`s1` seed 43 former-forfeit in 15,271 frames), **Doubao** (17,552 frames), and **GLM** (35,698 frames).
- **NavalWar (`XTsunami.MAP`, `yr:navalwar`)**:
  - Beat **Fable** (`s1` seed 42, former 108k draw -> WIN in 67,770 frames), **MiniMax** (`s0` seed 43, former forfeit -> WIN in 46,712 frames), **Doubao** (34,205 frames), and **Opus** (27,354 frames).
- **MegaWealth (`XMP10S4.MAP`, `yr:megawealth`)**:
  - Beat **Astra** (`s1` seed 42 in 19,897 frames), **Sol** (`s0` in 39,994 frames & `s1` in 27,398 frames), **DeepSeek** (`s0` in 21,434 frames), and **Fable** (`s0` in 17,957 frames).
