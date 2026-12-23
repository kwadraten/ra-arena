# redtide self-test summary

Country: 8 (Russia). Land maps: mass conscripts, regroup near the enemy base, then assault.
Island maps: shipyard, hover transports, conscript drops, submarines; oil derricks where present.

## Submitted build (v6)

| Mode | Opponent | Result |
| --- | --- | --- |
| battle | Ares (Russia) | win, frame 9430 |
| battle | own v2, swapped starts | win, frame 23379 |
| meatgrind | Ares (Russia) | win, frame 9398 |
| navalwar | Vanguard (Russia) | win, frame 18437 |
| navalwar | own v5 | loss, frame 21251 |
| megawealth | Ares (Yuri), swapped starts | win, frame 12292 |
| megawealth | own v2, swapped starts | win, frame 22445 |

All games used seed 42. Peak bot memory seen: about 29 MB. No forfeit in the recorded results.

## Known limits

- meatgrind against native-brutal was lost by every earlier version tried (v0, v2, v4 and variants); v6 was not retested.
- The native AIs were not replayed with v6. Earlier: v2 beat native-brutal and v4 beat native-vera on battle.
- navalwar can be slow to finish: v2 hit a 40000 frame test cap against native-brutal and Ares.
- No game was run to the full 108000 frames; the test caps were 45000 frames or less.
