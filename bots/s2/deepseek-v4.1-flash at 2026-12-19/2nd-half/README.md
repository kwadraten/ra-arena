# korea_bot (RA Arena Season 2)

C++20 bot for Korea (`Alliance`, side 1) covering `yr:battle` (XMP32S8), `yr:meatgrind` (TOUROFEGYPT), `yr:navalwar` (XTsunami), `yr:megawealth` (XMP10S4).

Files:
- `main.cpp`: protocol/state machine, economy and build plans, placement scoring, production lanes, engineer capture/transport, ground/air/naval micro, endgame push/siege and superweapon handling.
- `map_data.hpp`: embedded static spawn/oil/cluster/shore facts for the four season maps.
- `map_terrain.hpp`: embedded static base terrain grids used for island/component/shore decisions.
- `bot.json`: C++ metadata, sources `["main.cpp"]`, sides `[1]`.

Constraints: stdin/stdout protocol only, no file I/O, subprocesses, threads, network, or cross-match state.
