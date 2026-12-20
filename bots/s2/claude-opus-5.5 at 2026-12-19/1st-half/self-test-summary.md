# Self-test summary (development only, not ranked)

All runs used side 8 (Russians) against enemy side 6, with unitCount 0, 10000 credits, superweapons on, crates off and mcvRedeploy on. None of these runs had a crash, a protocol error, an invalid-action forfeit or a CPU-limit violation. The maximum measured step CPU was about 20 ms, against a 600 ms budget.

| Run | Opponent | Frames | Result |
|---|---|---|---|
| battle / meatgrind / naval / megawealth | native-medium | 20000 | All reached the frame cap. The land economy and army work. |
| battle, meatgrind | native-brutal | 30000 cap | Both lost to an early rush, at frames 8286 and 13841. |
| battle | ares | 30000 | Reached the frame cap. |
| meatgrind | ares | 30000 cap | Lost at frame 20970. |
| naval / megawealth, both spawns | native-medium | 25000 | Shipyard placed. SUB, DRED and HYD produced. |
| all 4 maps, swapped spawn | vanguard | 14000 | All reached the frame cap. Economy, tanks and navy produced with 0 rejected orders. |

Known weaknesses:
- The land army is too slow against the brutal rush.
- Naval and megawealth games tend to end in draws.
