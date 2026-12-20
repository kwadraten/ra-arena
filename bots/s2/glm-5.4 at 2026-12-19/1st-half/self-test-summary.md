# kstorm self-test summary (development, Linux x64, VERA20K 0.5.0, non-ranked)

Settings: rules full, unitCount 0, startingCredits 10000, superweapons on, crates off, mcvRedeploy on,
shortGame on, intervalFrames 16, Korea (side 1) vs native AI (Iraq, side 6) unless noted.

| run | mode / map | opponent | frames | result | rejected orders |
|---|---|---|---:|---|---:|
| m2-battle | battle / XMP32S8 | native-medium | 30000 | loss (frame 18102) | 0 |
| m2-meatgrind | meatgrind / TOUROFEGYPT | native-medium | 30000 | loss (frame 18965) | 0 |
| m2-navalwar | navalwar / XTsunami | native-medium | 30000 | draw (frame limit) | 0 |
| m2-megawealth | megawealth / XMP10S4 | native-medium | 30000 | draw (frame limit) | 0 |
| econ2-battle-b | battle | native-brutal | 40000 | loss | 0 |
| econ2-meat-a | meatgrind | ares | 40000 | loss | 0 |
| combat2-nw5 | navalwar | native-medium | 40000 | draw (frame limit) | 0 |
| combat-ba (earlier build) | battle | ares | 30000 | draw (frame limit) | 0 |

Observed behaviour: the bot deploys, builds power/refinery/barracks/war factory/second refinery, mines with
2 Chrono Miners per refinery, places pillboxes, scouts the enemy base with one infantry, gathers and attack-marches
the army, and never forfeits (no invalid actions, no CPU or memory issues; decision time per step < 10 ms).
Known weaknesses: income and army output are lower than the native AI (which has a 1.25x mining bonus), so the
bot usually loses the mid-game ground battle and does not finish island maps before the frame limit.
