# Self-test summary

Environment: Linux x64, VERA20K 0.5.0, fixed rule set (`rules: full`, `unitCount: 0`, `startingCredits: 10000`, `shortGame: true`, `superweapons: true`, `crates: false`, `mcvRedeploy: true`), side 1 Korea, decision interval 16 frames.

Smoke / diagnostic runs performed against native-medium, native-vera and Ares on all four maps with both spawn ways (swap 0/1), mostly 6,000–20,000 frames, plus longer local runs during development. No process crash, protocol error, CPU timeout, memory limit, invalid action, forfeit or rejected order was observed in the final build's smoke matrix.

Observed behavior of the final version:
- Battle: builds power/refinery/barracks/airforce/weapons/tech, expands to multiple refineries, mixes Grizzly/IFV/Prism/air and defenses, scores near or ahead of native-medium at 300–450 s in tested seeds.
- Meatgrind: same land macro without tech/shipyard, captures no oil (none on map), meets Soviet ground pushes; scores vary by opponent.
- Navalwar: relocates MCV to a validated shoreline cell, places GAYARD, captures both home-island oil wells, produces destroyers/Aegis and air units; scores near opponent at 130 s, ahead on swap 0 at 300 s.
- Megawealth: relocates MCV to shoreline, builds GAYARD/GAPILE/GAAIRC, transports engineers by LCRF to the central oil island, captures 4–5 oil wells in both spawn orientations at 9,000–12,000 frames, and expands with BEAG/navy.

Note: formal ranked matches use 108,000-frame limits; these self-tests are diagnostic and not formal results.
