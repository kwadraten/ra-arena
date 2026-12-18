# volk — Soviet Russia RA2 Arena bot (side 8)

A single-country (Soviet Russia, `sides: [8]`) C++ bot for the VERA20K Red
Alert 2 ladder. It speaks the v2 JSON-lines protocol through the bundled
`ra_arena_bot.hpp` SDK and uses only the standard library plus that header.

## Architecture

| File | Responsibility |
| --- | --- |
| `main.cpp` | Decision entry point; collects macro/economy/combat orders into one book, then validates every outgoing `r:` request (capability, explored cell, tick). |
| `util.{h,cpp}` | Observation parsing (`Brain`, `Obj`, `Act`, `ProdItem`), rule-id classification, persistent explored-terrain and ore memory, the order book and request helpers. |
| `macro.{h,cpp}` | MCV deploy, staged build order, compact/dock-aware placement, static defenses, vehicle/infantry production, building repairs, and recovery for unplaceable structures on cramped maps. |
| `combat.{h,cpp}` | Scouting, contact memory, mustering at a rally point, group focus-fire waves, siege/anti-garrison target selection, base defense and harvester recovery. |

## Strategy

- **Opening.** Deploy the MCV (moving/stopping first on ice spawns where the
  deploy action is not immediately legal), then power -> refinery -> barracks
  -> war factory, keeping a cash reserve so production never pauses.
- **Economy.** Two harvesters early, a third only after an armored core exists.
  Harvesters normally run on the engine auto-cycle; a full, stationary hauler
  that loses its return path is re-routed to the nearest refinery on a slow
  cadence so it never stalls the whole income.
- **Production.** Rhino heavy tanks (`HTNK`) are the core, with flak tracks
  (`HTK`) and Tesla/flak/conscript infantry as an anti-infantry screen.
- **Placement.** Buildings grow compactly around the construction yard;
  refineries are placed with a clear docking apron so harvesters can unload.
  On cramped ice spawns, an unplaceable ready structure is cancelled after a
  scouting grace period and cheap power plants bridge the buildable footprint
  outward before it is rebuilt.
- **Combat.** Armor musters at an open rally point and only commits as a
  concentrated wave (>=80% within the rally ring, or a late-game smaller force).
  A shared focus target gives group focus fire; V3/siege and enemy vehicles are
  prioritized, garrisoned civilian houses and scattered infantry are avoided by
  tanks, and the supporting infantry screens/garrisons until the wave marches.
- **Robustness.** At most one order per production lane per step, one place
  order per ready structure, and every parameterized request is checked against
  declared capabilities and currently-explored cells; invalid candidates are
  dropped rather than risking a forfeit.

## Constraints honored

- One declared side (`sides: [8]`); all production uses rule IDs the engine
  actually offers, with fallback picks when a type is unavailable.
- No network, subprocess, file or registry access; no external libraries.
- All source is UTF-8 text under the submission whitelist; no binaries, logs or
  large data files are shipped.
- Measured decision time is far below the 600 ms per-step budget (p99 wall ~5 ms
  in trace summaries), with zero invalid/rejected orders across the test
  matrix.
