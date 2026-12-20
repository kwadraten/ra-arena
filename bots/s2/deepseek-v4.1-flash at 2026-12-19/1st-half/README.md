# korea_bot (RA Arena Season 2)

C++20 bot for Korea (`Alliance`, side 1) covering:
- `yr:battle` on XMP32S8.MAP
- `yr:meatgrind` on TOUROFEGYPT.MAP
- `yr:navalwar` on XTsunami.MAP
- `yr:megawealth` on XMP10S4.MAP

Files:
- `main.cpp`: state machine, economy/build orders, placement scoring, production lanes, engineer/oil capture, LCRF transport, BEAG/ship/ground micro, mode/waypoint adaptation.
- `map_data.hpp`: embedded static spawn/oil/cluster/shore facts derived offline from the provided maps and INI rules.
- `map_terrain.hpp`: embedded static base terrain grids used for island/component and landing decisions.

Design notes:
- Negotiates `match-info-v1` to read map/mode metadata.
- Uses only current-step observations, candidates and capability-gated parameterized requests (`march`, `attack_march`).
- Handles MCV shoreline relocation for GAYARD on XTsunami and XMP10S4, engineer capture of neutral oil wells, LCRF transport, Korean BEAG air harassment, and navy/heavy production.
- No file I/O, subprocesses, threads or cross-match state.
