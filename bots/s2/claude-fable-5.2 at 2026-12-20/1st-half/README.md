# fable8

C++20 bot for RA Arena season 2. Country: 8 (Russia). Protocol v2 through the stock
`ra_arena_bot.hpp` SDK, negotiating `match-info-v1` to read the game mode and map name.

## Layout

- `main.cpp` - entry point. Parses the observation, updates per-match memory, dispatches to one
  strategy module by `matchInfo.mode.id`, and caps the reply (order count and byte size).
  Any exception inside the strategy is swallowed and the step falls back to the orders issued so far.
- `core.hpp` - observation parsing (`View`), the order book (`Orders`: one order per object, one per
  production category, one superweapon per step, capability-bit checks for parameterized requests),
  and per-match memory (`Game`: explored cells, ore cells, candidate enemy starts, land-mass ids).
- `mapdata.hpp` - embedded terrain kinds, start cells and oil derrick cells of the four season maps.
  Used for land/water connectivity and for choosing a shipyard site. If the map name is missing the
  map is identified from our start cell; an unknown map leaves these features disabled.
- `mode_<m>.hpp` + `engine_<m>.hpp` - one strategy per mode (`battle`, `meat`, `naval`, `mw`).
  Each engine is a private copy of the same baseline (placement, production queues, army control)
  that was then tuned for its mode.
- `mode_generic.hpp` - minimal fallback used when the mode is not one of the four.

## Strategy per mode

- **battle (XMP32S8)** - power, barracks, refinery, war factory, second refinery, radar; two sentry guns
  facing the enemy start, a third when threatened; conscripts plus rhino tanks with one tesla tank per
  three rhinos after radar; attacks when the army is not weaker than the visible enemy army.
- **meatgrind (TOUROFEGYPT)** - two refineries before the war factory, three forward sentry guns,
  conscripts and rhinos only (no radar); attack gated on our army value against visible enemy value.
- **navalwar (XTsunami)** - no land route. Base grows toward open water so the shipyard can be placed,
  engineers take the two derricks on our island, then radar, tech lab and a dreadnought group escorted
  by submarines and sea scorpions.
- **megawealth (XMP10S4)** - no refineries or harvesters. Shipyard first, one amphibious transport
  carries six engineers to the central island to capture its six oil derricks; rhinos and conscripts
  defend the home island.

## Known limitations

See `self-test-summary.md`. In short: no self-test game was won. The megawealth module has no way to
reach the enemy island with combat units, and the naval fleet attack was never observed in a test.
