# Self-test summary

Command shape (lockstep, intervalFrames 16, botMs 600, unitCount 0, startingCredits 10000,
superweapons true, crates false, mcvRedeploy true, maxFrames 108000, `--side 1` Korea):

    python3 scrimmage.py <mode> <opponent> --bot runtime/cpp-bots/<build> --side 1 --enemy <n> [--swap]

## Final source (current `bots/korea-eagle`)

| mode | opponent | spawn A | spawn B |
|---|---|---|---|
| battle | native-medium | loss (55960) | loss (55552) |
| meatgrind | native-medium | loss (22783) | loss (17288) |
| navalwar | native-medium | draw @108000 | draw @108000 |
| megawealth | native-medium | loss (52590) | draw @108000 |
| meatgrind | native-brutal | loss (6591) | loss (10823) |
| megawealth | native-medium | loss (52590) | draw @108000 |
| navalwar | native-medium | draw @108000 | draw @108000 |

The last change (exploration wave when no enemy contact for 5 game minutes) produced identical
outcomes on megawealth/navalwar vs native-medium, with no faults.
| battle | native-brutal | loss (8086) | loss (8441) |

Earlier full matrices on the previous build (k8, all four maps, ares / vanguard / native-vera /
native-medium / native-brutal, both spawn orders, 48 games) recorded **0 forfeits, 0 protocol
errors, 0 CPU or memory faults**, 1 win (battle vs native-vera) and a large number of frame-cap
draws on navalwar and megawealth.

## Faults found and fixed during development

1. `deploy` candidates were issued for every infantry unit every step, which turned the whole
   army into immobile sandbag positions. Now only an MCV is ever deployed.
2. Harvest orders were re-issued every few steps, resetting the harvester's mining cycle and
   stalling the economy. Harvest orders are now rate limited per unit.
3. Parameterized `attack_move` requests with out-of-map coordinates (negative values, produced
   by a wrong `matchInfo.map.width/height` assumption) caused `invalid_action` forfeits. The bot
   now emits **only candidate action ids** from the current observation and never builds request
   strings.
4. Producing into a lane in the same step its previous item drained was rejected by engine
   validation; a lane must now be observed idle for 3 consecutive steps before a new `produce`.
5. The build plan jumped ahead to late goals (pillboxes, second refinery) whenever an earlier
   goal was not yet offered, which starved the army. The plan is now strictly sequential with a
   core prefix, and non-core goals require a large credit surplus.
6. Unit production stopped at the plan's target counts while credits sat at the 10,000 cap; the
   targets were raised and overproduction is allowed when credits are high.
7. The whole army chased unexplored frontier cells while the base was being destroyed. A wave is
   now only launched when an enemy base or recent enemy contact is known, and a persistent home
   garrison (40% of the army, at least 3 units) stays at the base.
8. Enemy engineers capturing the war factory / construction yard / airfield are now the highest
   priority targets within 22 cells of any own building.

## Known weaknesses

- The bot does not yet win on any of the four maps against the built-in medium/brutal AI in the
  configurations tested; it survives into the mid/late game and reaches the frame cap on the
  naval and megawealth maps.
- No superweapon is built or fired, and no repair bay / service depot micro is used.
- Naval production is limited to destroyers/aegis/carriers from the default lane plan.
