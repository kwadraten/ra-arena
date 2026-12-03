# irontide

RA Arena C++20 bot. Country: **Iraq (side 6)**, Soviet tech.

## Strategy

Macro (lean, credit-gated, never bankrupt):
- Deploy the MCV (march to open ground first on maps where the spawn is not
  deployable, e.g. ice), then build the core tech tree in order:
  `NAPOWR -> NAREFN -> NAHAND -> NAWEAP`. The refinery grants a free harvester.
- Expand only once an army exists and credits are spare, army-first: a second
  war factory (faster tank output) before a second refinery, then radar. Power
  is topped up whenever output falls behind drain.
- Harvesters are left to complete mining trips: re-issuing `harvest` every step
  makes them oscillate between adjacent ore cells and never fill cargo, so a
  harvester is only re-tasked when idle and unloaded (throttled per unit).
- Vehicle lane: keep two harvesters, then Rhino tanks (`HTNK`) with a Flak
  track (`HTK`) anti-air ratio. Infantry lane: one scout dog, then Flak
  troopers (`FLAKT`) / Desolators (`DESO`) when offered and affordable, falling
  back to cheap `E2` conscripts. The conscript mass is the bulk of the army and
  is cost-effective; the vehicle lane runs first so tanks are never starved.

Combat:
- Focus fire via offered `attack` candidates, scored to kill the enemy's
  fighting units before its buildings (a live enemy army attrits a push).
- Scouts sweep the map to locate the enemy base; the army stages near home and
  pushes once the base is found or home is threatened.
- Badly damaged units fall back to base to preserve the army.

## Protocol safety

- One order per unit / per production lane per step, capped at
  `maxOrdersPerStep`; a single `place` candidate is chosen per ready building.
- `march` / `attack_march` endpoints are snapped to a cell present in the current
  terrain samples (an off-sample endpoint is an `invalid_action` forfeit). The
  MCV deploy march uses the lenient `march` request to the rally point.
- No raw `move` to arbitrary cells (occupied/impassable targets forfeit); staging
  uses the lenient `attack_march`.
- Every raw `r:` request is gated on the actor advertising that `kind` in its
  `capabilities` this step. Newly produced / initializing units may omit
  capabilities; requesting a march for them is an `invalid_action` that forfeits
  the whole step, so such units are skipped until they report the capability.

## Build / self-test

Built with `tools/build-cpp-bot.py`. Self-tested on all four retail maps
(ice, hail-mary, egypt, dune) against the four C++ sparring bots, covering
starting credits 5000/10000/20000, unitCount 0/10, and superweapons on/off.
See `self-test-summary.md`.