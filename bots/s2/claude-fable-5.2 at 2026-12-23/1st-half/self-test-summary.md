# ironbear self-test summary

All runs: side 8 (Russians), `unitCount 0`, `startingCredits 10000`, `superweapons true`, `crates false`,
`mcvRedeploy true`, 16-frame decisions, 600 ms budget. "Build" is the development snapshot that played;
the submitted source equals build **ib10**.

## Limits of this evidence (read first)

- **No game was run to the 108,000-frame limit.** Every run used a lower frame cap (9,000-60,000) that I set
  to save time. A run that hit its cap has no winner and says nothing about how the game would have ended.
- **The submitted source (ib10) has no finished game.** It differs from ib9 by shipyard-placement fixes and a
  spy-plane order, and was only exercised in three capped smoke runs. All wins below are from earlier snapshots.
- **Navalwar never produced a finished game, and never a win.**
- Never tested: `native-medium`, `native-vera`. Vanguard was tested once (megawealth). Meatgrind was tested once.
- The only finished game with swapped start points is megawealth vs Vanguard.
- No run had a crash, protocol error, CPU fault or forfeit (`faults: null` in every `results.jsonl`);
  the largest per-step CPU seen in traces was 30 ms.

## Finished games (6)

| Mode | Opponent (country) | Starts own/enemy | Build | Result | End frame |
| --- | --- | --- | --- | --- | --- |
| battle | Ares (6) | 0 / 6 | ib4 | win | 32,522 |
| meatgrind | Ares (6) | 1 / 4 | ib9 | win | 27,411 |
| megawealth | Ares (6) | 0 / 2 | ib6 | win | 28,660 |
| megawealth | Vanguard (0) | 2 / 0 | ib9 | win | 32,842 |
| battle | native-brutal (0) | 0 / 6 | ib1 | **loss** | 39,807 |
| megawealth | native-brutal (0) | 0 / 2 | ib2 | **loss** | 10,422 |

In the battle loss the review charts show native-brutal starting with 50,000 credits and out-spending the bot
222,545 to 50,326. The bot killed 147 units but no buildings.

## Runs that hit my frame cap (no winner)

| Mode | Opponent | Starts | Build | Cap | What happened |
| --- | --- | --- | --- | --- | --- |
| navalwar | Ares (6) | 0 / 2 | ib6 | 30,000 | Shipyard never placed; 24 tanks sat on the home island |
| navalwar | Ares (6) | 0 / 2 | ib8 | 36,000 | Shipyard finished building repeatedly but no placement cell was offered; never placed |
| navalwar | Ares (6) | 0 / 2 | ib10 | 15,000 | Shipyard placed at frame 8,576, 2 transports built, enemy buildings sighted by frame 12,000. Result of the landing not checked |
| megawealth | native-brutal (0) | 2 / 0 | ib7 | 40,000 | 6 oil derricks held, 21 tanks, but the shipyard was lost and rebuilt at least four times with enemy destroyers in view; no win |
| megawealth | Ares (6) | 0 / 2 | ib3-ib5 | 26,000-30,000 | Transport loading/unloading bugs, fixed in later builds |
| megawealth | Ares (6) | 0 / 2 | ib10 | 12,000 | Smoke run of the submitted source |
| battle | Ares (6) | 6 / 0 | ib10 | 12,000 | Smoke run of the submitted source |

Earlier probes of 9,000-12,000 frames (ib0-ib1; battle, megawealth, navalwar) are omitted; they only checked the opening.

## Known weaknesses

- Navalwar depends on the shipyard fix that was verified in one 15,000-frame run. If the yard is not placed,
  the bot cannot leave its island and the game will be a draw at best.
- No verified answer to enemy ships. Submarines are only queued after enemy naval units are seen and with
  spare credits; this path was never observed working. Dreadnought code was never observed running.
- Loses to native-brutal on battle and megawealth in the games that finished.
- No handling of enemy superweapons; own superweapon use is limited to the spy plane.
