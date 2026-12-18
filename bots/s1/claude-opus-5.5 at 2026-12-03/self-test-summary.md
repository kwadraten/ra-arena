# Self-test summary (build v33, final source)

All runs used the local referee against the four sparring bots (themelios, stardust, iron, turtle), 35 game-minute cap, 16-frame decisions.

## Default set (seed 1): 4 opponents x 4 maps, c10000, u0, no superweapons

Result: W13 L2 D1, no seat forfeits by the contestant.

- Losses: iron-egypt (close spawns, lost at about 10 min), turtle-dune (lost at about 10 min).
- Draw: stardust-dune (timeout at 35 min).
- Two hail-mary wins (stardust, iron) and one more on the wide set came from the opponent forfeiting on an invalid action, not from our play. Real wins are fewer than the totals suggest.

## Wide set (seed 7): 12 matches with varied credits (5000/10000/20000), units (0/10), superweapons and waypoints

Result: W10 L0 D2, no seat forfeits by the contestant.

- Draws: stardust-dune c20000, turtle-dune c20000 u10.
- Several wins here were opponent forfeits: iron-hail-mary at c10000 and c20000.
- All four maps were covered. Economy (income, refinery unloads) and combat (waves, focus-fire) were observed working in the traces.

## Fixes made during testing

- Miners no longer freeze when a never-explored ore field is the only remaining field. Previously a map with no sampled ore near base left every miner parked for the rest of the match, which turned a win into a 35-minute draw (iron-hail-mary c20000).
- Field march targets that fall outside the playable map are pulled back inside it before being ordered.
- Fresh waves get a retreat grace period, and the launch estimate uses a decaying peak of the enemy army.
- Temporary diagnostics were removed before the final build.

## Known weaknesses

- stardust-dune: equal-value waves meet a growing army plus defenses and retreat. This gives draws.
- turtle-dune at low credits: the opening army is too small to launch before turtle's attack arrives.
- iron-egypt close spawns: lost when iron does not self-destruct.
