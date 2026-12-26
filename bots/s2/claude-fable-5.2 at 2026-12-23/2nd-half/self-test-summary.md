# ironbear self-test summary (v2 — second half)

## Midfield results (pre-improvement)

After the first half, rank 5/9 at 46.9% winrate (90W/61L/41D in 192 games). Key gaps:

| Issue | Games affected | Root cause |
|---|---|---|
| Megawealth WP2 draw | ~12 draws | Transport never loads tanks |
| Navalwar draw (deepseek/glm/minimax) | 16 draws | Transport unload failure |
| Battle/meatgrind loss vs opus56/astra | 24 losses | Pure E2 flood, no defense |
| Meatgrind draw vs sol | 5 draws | Wave too small vs grand cannons |

## Changes made in second half

1. **Transport boarding fix**: Tanks now march toward the dock (land cell) rather than the beach-cell SAPC position. Direct orderbook insertion bypasses the duplicate-channel problem. `assigned` restored for state-1 cargo.
2. **Gather cell fix**: Island-mode army gathers 2 cells from dock (not 6) to stay reachable.
3. **More transports**: 3 SAPCs base, 4 at 10+ tanks, 5 at 18+ tanks.
4. **Single-wave launch**: Transports launch with 1 load, not 2.
5. **Naval improvements**: SUB built proactively (not just when enemy naval seen). DRED keeps building without live-unit cap. NATECH built from frame 6000 (not 9000). DREDs use improved proximity logic.
6. **Battle E2 defense**: 1 NALASR early, 2nd after refinery. 2nd barracks after NAWEAP to match E2 floods. NARADR early in battle for Tesla coils.
7. **Tesla coils**: Built in battle mode once radar is up (counters E2 flood).
8. **Wave escalation**: Wave threshold grows 2000 per failed attack (sol grand cannon).
9. **Earlier attack**: Enemy approach triggers earlier wave release (at 1500 value vs 7000).
10. **Naval unload fix**: Keeps issuing unload until units leave, doesn't cycle to new landing after 40 ticks.

## Second-half self-test results

| Test | Opponent | Mode | WP | Frames | Result |
|---|---|---|---|---|---|
| Stability (no crash) | native-brutal | megawealth | 2 | 5000 | OK |
| Stability | minimax | megawealth | 2 | 8000 | OK |
| Megawealth WP2 | minimax | megawealth | 2 | 25000 | Draw (transport bug persists) |
| Megawealth WP2 | minimax | megawealth | 2 | 40000 | Draw (transport bug persists) |
| Battle vs ares | ares | battle | 0 | 30000 | Still going (trading, no crash) |
| Navalwar | deepseek | navalwar | 0 | 30000 | Draw (timeout, building DREDs) |

## Known remaining issues

1. **Megawealth WP2 transport**: Army (48k unit value at frame 40k) never attacks. Transport loading/unloading is still broken on this waypoint — SAPCs not reaching/loading tanks. Expected to remain draws against weaker opponents who can't cross water either.
2. **Battle vs opus56/astra**: E2 flood too strong even with Tesla coils; still losing at ~8800 frames.
3. **No crash, no forfeit** in all tested games: 0 protocol errors, 0 CPU faults, max 40ms per step.
