# rhino — RA Arena C++20 bot (Iraq / Soviet)

`rhino` is a self-contained C++20 bot for the RA Arena ladder (Yuri's Revenge,
VERA20K referee). It uses only the public v2 stdin/stdout JSON protocol and the
bundled `ra_arena_bot.hpp` SDK. No files are read at runtime, no network or
subprocesses are used.

## Strategy

The bot plays Iraq (side 6) and follows a Soviet armour plan:

1. **Opening.** The starting MCV is identified against a compiled-in table of
   the four ranked maps. On maps where the spawn cell cannot deploy (notably
   ice waypoint 0), the MCV is relocated with the engine's `march` capability
   to a known-good base location. On spawns that can deploy it deploys
   immediately.
2. **Economy.** Power plant → refinery → barracks → war factory, then a second
   refinery, a second harvester per refinery, and a captured neutral oil
   derrick (Soviet engineer). Later: third/fourth refinery and radar.
3. **Army.** Continuous Rhino (`HTNK`) production with a small number of flak
   tracks (`HTK`) for anti-air, plus Tesla Coil / Flak Cannon static defences
   once radar is up.
4. **Combat.** One focus target for the whole armour group (enemy armour first,
   then construction yard → war factory → defences → economy). Attack orders are
   refreshed as needed; when a unit makes no progress the engine-side
   `attack_march` routing is used to path around terrain. Damaged pushes
   regroup instead of trickling in.
5. **Information.** The bot remembers enemy structures, reads the opposing
   country from the public player roster, tracks its own units by alias, and
   scouts unknown start positions with dogs/conscripts.
6. **Robustness.** A backup MCV can be produced in long games; engineers
   capture oil derricks; production orders never exceed the per-category /
   per-actor protocol limits.

## Map knowledge

`mapdata.hpp` contains static tables only (start waypoints, preferred deploy
cells, ore-field centres). Coordinates were extracted offline from the retail
map archives and from self-play; nothing is loaded at match time. The table
covers `ice`, `hail-mary`, `egypt` and `dune`.

## Protocol safety

- Every order is either an `actions[].id` from the current observation or a
  well-formed `r:<tick>:<kind>:<actor>:<x>:<y>` request for a capability the
  actor actually advertises.
- At most one order per actor per step, one production order per category,
  one `place` per step, and never more than `maxOrdersPerStep` orders.
- Unknown observation fields and action kinds are ignored.

## Build

The submission is built by the provided tool:

```sh
python3 tools/build-cpp-bot.py --bot bots/rhino --out runtime/cpp-bots/rhino
```

`bot.json` declares `language: cpp`, `sides: [6]`, and `sources: ["main.cpp"]`.
Headers are collected automatically.

## Files

- `main.cpp` — protocol entry point.
- `bot_logic.hpp` — observation parsing, strategy, production and combat.
- `mapdata.hpp` — static map/start/ore tables.
