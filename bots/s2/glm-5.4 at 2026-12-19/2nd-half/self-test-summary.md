# kstorm self-test summary (second half, Linux x64, VERA20K 0.5.0, non-ranked)

Mid-field official record (192 games): battle 1/39/8, meatgrind 11/29/8, navalwar 0/25/23 (+5 forfeits),
megawealth 0/24/24 (W/L/D). Analysis with full-game review snapshots showed: income too low (one refinery
and one miner for the first 5 minutes), opponents rushing with conscripts / mass miners, 0 oil derricks
captured in megawealth, island games never finished, and a late-game naval forfeit (attack_move issued for
LCRF which lacks the capability).

Changes in the second half: economy-first opening (2-3 refineries, miners first, harvester flee/rebuild,
sell fallback), 3 pillboxes, continuous tank production, group attacks, battle Black Eagles when the enemy
has little AA; naval capability ladder (forfeit fix), shore scouting, fleet that crosses water and bombards,
end-game exploration; megawealth engineers capture all six derricks by frame ~4800 vs passive opponents,
tanks/Black Eagles/LCRF ferry.

Local verification of the submitted build (seed 42, we at waypoint 0, Korea, trace reviewed):

| run | mode | opponent | frames | result | rejected orders |
|---|---|---|---:|---|---:|
| fr-battle | battle | native-medium | 40000 | loss (frame 21854) | 0 |
| fr-meat | meatgrind | native-medium | 40000 | loss (frame 22655) | 0 |
| fr-naval | navalwar | native-medium | 40000 | draw (frame limit) | 0 |
| fr-mega | megawealth | native-medium | 40000 | draw (frame limit) | 0 (a few non-fatal `invalidated` marches) |
| fr-naval-opus | navalwar | opus (official forfeit config) | 30000 | draw, no forfeit | 0 |
| fr-mega-astra | megawealth | astra | 30000 | loss (frame 10018) | 0 |
| fight-* | battle/meatgrind | opus, deepseek (seed 42, both spawns) | 40000 | losses ~16-18k / draws | 0 |
| fin-* | navalwar/megawealth | opus | 60000 | draws | 0 |

Remaining weaknesses: Soviet opponents' War Miners carry twice the cargo of our Chrono Miners, so they
out-spend us; island maps are still mostly draws against passive opponents (landing/final cleanup needs
more work); astra beats us in megawealth with an early engineer landing.
