# koreabot — RA Arena Season 2 C++20 Bot (Half 2 Improved)

- **Country (`sides`)**: `[1]` (Korea / `Alliance`)
- **Language / Standard**: C++20 (`ra_arena_bot.hpp`, protocol v2, `match-info-v1`, `view-v5`)
- **Sources**:
  - `bot.hpp`: shared state, isometric rx-ry playable-diamond bounds & `clamp_playable()`, strict `OrderBook` deduplication (actor/lane/superweapon/byte budget), unit/building classifiers, anti-spam deploy/cooldown tracking
  - `main.cpp`: protocol entrypoint enabling `MatchCache` (`match-info-v1`) and `binary_visuals` (`VIEW5`)
  - `intel.cpp`: per-tick snapshot parsing, exact map geometry & playable diamond bounds across all 4 Season 2 maps (`XMP32S8.MAP`, `TOUROFEGYPT.MAP`, `XTsunami.MAP`, `XMP10S4.MAP`), accurate `enemy_has_air` / `enemy_inf_rush` threat classification, high-priority anti-engineer / anti-rush target scoring, safe water-aware `issue_move_or_march()`
  - `macro.cpp`: mode-specific build orders (`yr:battle`, `yr:meatgrind`, `yr:navalwar`, `yr:megawealth`) with 3-refinery Battle economy + Battle Lab/Mirage/Prism/Black Eagle/Weather Storm, Meatgrind double-refinery + Pillbox wall + Grizzly/Black Eagle domination, NavalWar oil-grab + Black Eagle + Carrier/Destroyer/Dolphin/ROBO fleet, and MegaWealth shoreline-scout + LCRF 6-oil capture + Black Eagle/Rocketeer/Carrier finisher
  - `combat.cpp`: non-interrupting `CMIN` harvester recovery, verified cross-water `LCRF` + `ENGINEER` oil derrick capture (neutral and enemy `CAOILD`), exact-pad rearm-safe coordinated Korea Black Eagle (`BEAG`) strike waves (excluding submerged targets), anti-engineer `ADOG` defense, Rocketeer shoreline reveal & anti-air/raiding, safe Carrier kiting toward friendly shipyard, single-toggle `E1`/`GGI` defensive deployment, defensive umbrella micro, and playable-diamond anti-draw cleanup sweeps
