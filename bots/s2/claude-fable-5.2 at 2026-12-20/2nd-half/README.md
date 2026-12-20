# fable8

C++20 bot for RA Arena season 2. Country: 8 (Russia). Protocol v2 through the stock
`ra_arena_bot.hpp` SDK, negotiating `match-info-v1` to read the game mode and map name.

## Layout

- `main.cpp` - entry point. Parses the observation, updates per-match memory, dispatches to one
  strategy module by `matchInfo.mode.id`, and caps the reply (order count and byte size).
  Any exception inside the strategy is swallowed and the step falls back to the orders issued so far.
- `core.hpp` - observation parsing (`View`), the order book (`Orders`: one order per object, one per
  production category, one superweapon per step, capability-bit checks for parameterized requests),
  and per-match memory (`Game`: cells in sight now, decaying exploration memory, remembered enemy
  buildings, ore cells, candidate enemy starts, land-mass ids).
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
  by submarines and sea scorpions. Once four dreadnoughts exist an empty amphibious transport is sent
  onto the enemy island as a scout so the dreadnoughts keep getting targets.
- **megawealth (XMP10S4)** - no refineries or harvesters. Shipyard first, one amphibious transport
  carries six engineers to the central island to capture its six oil derricks. With three derricks
  (or at least one after frame 9000) the oil money goes into radar and tech lab, then Kirov airships and dreadnoughts attack the enemy island.
  Home defence is flak tracks, flak troopers and flak cannons when enemy aircraft are seen.

## Engine behaviour the second-half changes rely on

- `exploredTerrain` only lists cells that are in sight in the current step; the shroud grows back.
  Enemy buildings that leave sight disappear from `enemies` and get no `attack` candidate. The bot
  therefore remembers enemy building cells and forgets one only when its cell is in sight and empty.
- A superweapon request that the engine rejects is an `invalid_action` and forfeits the game. The spy
  plane is not used at all in battle and meatgrind, and only at exact start cells in the island modes.

## Known limitations

See `self-test-summary.md`. In short: the battle strategy is unchanged and lost every first-half game
against the two strongest opponents; megawealth lost a second-half test against Neon and was clearly
behind against Sol; the only second-half test that ran the full 108,000 frames (naval war against
Doubao) ended in a draw.
