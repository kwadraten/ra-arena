# Aurora self-test summary

All tests on Linux x64 with the VERA headless lockstep referee
(`--engine vera --mode headless --timing lockstep`, `intervalFrames: 16`,
`botMs: 600`), staging built with the official `tools/build-cpp-bot.py`
(g++-13, `-std=c++20 -O2`); the official tool output is byte-identical to the
development build. No test is ranked; all used `--allow-unsandboxed-cpp` in a
local container without cgroups write access.

## Protocol health

Across the full iterative program (45+ complete games in the mx16–mx40 batches,
thousands of admitted orders per game):

- **Zero protocol forfeits in the final builds.** Earlier forfeits were all
  root-caused and eliminated structurally:
  - off-diamond / unexplored `march` targets → every emitted cell is validated
    against the diamond-shaped legal region and explored-passable terrain;
  - `march_path` batch tail-consistency violations → abandoned multi-cell
    queued paths in favor of single-cell carrot marches;
  - `ForceShieldSpecial` fired at enemy ground (mx37 hail-sw, frame 15968) →
    superweapons are now a hard whitelist of the four offensive types;
    re-verified in mx38: the same configuration completed as a normal game.
- Decision cost measured at single-digit milliseconds per step against the
  600 ms CPU budget; no CPU-limit or wall-clock violations in any game.
- Memory footprint is a few MiB against the 256 MiB cap.

## Evaluation-map results vs native-medium (rules: "full", 1v1)

Native-medium receives the documented 1.25x mining-income bonus; evaluation
opponents (bots) do not, so these are conservative results.

Final-build validation (mx40, controlled seeds) plus prior rounds:

| Map / configuration | Result | Notes |
| --- | --- | --- |
| TOUROFEGYPT, standard | **WIN** (35.9k frames) | massed armor + grand cannons, decisive wave |
| TOUROFEGYPT, 20000 credits | **WIN** (38.7k) | high-money opening scales production correctly |
| TOUROFEGYPT, as Russia (side 8) | draw at frame cap | survived full-length, massed 27+ rhinos per wave |
| XMP32S8 (ice), standard | **WIN** (53.4k) in mx36 | 3 refineries by step 1200, 42-tank massed wave |
| XMP32S8, 5000 credits | loss | tight-money openings remain the hardest configuration |
| XHAILMARY (hail-mary) | loss | small-map combined-arms rush with heavy air |
| PCOFDUNE (dune) | loss (long games) | miner harassment bleeds the economy mid-game |

Additional coverage: `unitCount` 0/10, `superweapons` off/on, `startingCredits`
5000/10000/20000 were all exercised across the program. Yuri (side 9) validated
functioning: slave economy active by step 500, massed 26+ lashers in the ice
test; survived to 91k frames. 4-player free-for-all participation completed
without forfeit. Non-standard modes (meatgrind/navalwar) received incidental
coverage only — they are outside the main evaluation format.

## Combat doctrine validated in traces

- Mass-first: waves charge at scaled power thresholds; the ice win massed 42
  grizzlies before committing.
- Engagement ownership: focus-fired units are never re-tasked by the movement
  layer, letting aim complete — after this fix enemy static defenses visibly
  crumble under fire instead of tanks dying without shooting.
- Siege standoff: artillery holds at range and bombards (119 rocket-flight
  steps observed in one 400-step assault window).
- Mass preservation: counterattacks below near-full mass are suppressed and
  failing waves disengage earlier — added after a trace autopsy showed 121
  rhinos walking into the same kill zone in ones and twos. The egypt-med win
  time improved ~23% with these changes active.

## Known weaknesses (honest assessment)

- Miner harassment on open ore lines (dune, ice) can bleed the economy before
  the mass forms; a combat-flee mitigation was tried and reverted because it
  froze miners into base clutter — the rescue logic covers stuck miners, but
  miners under fire still dig on serenely.
- Small-map rush defense (hail-mary) is the weakest configuration.
- Tight-money (5000) openings leave no slack for the infantry wall and the
  first refinery simultaneously.
