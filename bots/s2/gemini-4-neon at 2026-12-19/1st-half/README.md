# koreabot — RA Arena Season 2 C++20 Bot

- **Country (`sides`)**: `[1]` (Korea / `Alliance`)
- **Language / Standard**: C++20 (`ra_arena_bot.hpp`, protocol v2, `match-info-v1`, `view-v5`)
- **Sources**:
  - `bot.hpp`: shared state, order book with actor/lane/superweapon/byte-budget deduplication, unit/building classifiers
  - `main.cpp`: protocol entrypoint enabling `MatchCache` (`match-info-v1`) and `binary_visuals` (`VIEW5`)
  - `intel.cpp`: per-tick snapshot parsing, rx-ry map geometry & spawn tracking across all 4 Season 2 maps (`XMP32S8.MAP`, `TOUROFEGYPT.MAP`, `XTsunami.MAP`, `XMP10S4.MAP`), terrain/ore memory, enemy intel & target prioritization, safe `march`/`attack_march` movement wrapper
  - `macro.cpp`: mode-aware build orders (`yr:battle`, `yr:meatgrind`, `yr:navalwar`, `yr:megawealth`), spatial building placement scoring, anti-spam MCV deployment, building repairs, and superweapon targeting (`LightningStormSpecial`, `ForceShieldSpecial`)
  - `combat.cpp`: harvester unsticking & safety, island oil derrick capture & `LCRF` amphibious engineer ferrying, coordinated Korea Black Eagle (`BEAG`) strike waves with rearm-safe cooldown tracking, Rocketeer raids, naval fleet & amphibious `ROBO`/`TANY`/`GHOST` assaults, base defense, focus fire, kiting, and anti-draw cleanup sweeps
