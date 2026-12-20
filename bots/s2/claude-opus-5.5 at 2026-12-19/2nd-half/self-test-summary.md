# Self-test summary (development only, not ranked)

## Midfield result (v1)
55 wins / 67 losses / 70 draws, a 28.65% win rate.

| Mode | Wins / losses / draws |
|---|---|
| battle | 24/15/9 |
| meatgrind | 30/13/5 |
| navalwar | 1/15/32 |
| megawealth | 0/24/24 |

What cost the most:
- **Naval war:** the fleet was never used to finish the enemy. Dreadnought sight (7) is shorter than their minimum range (8), so they idled once they reached the enemy.
- **Megawealth:** after the first ships the bot had no income and stalled.

## Changes in v2
- **Naval war:** the whole dreadnought fleet now commits to the attack and holds 8–24 cells from known enemy buildings. HYD boats act as spotters so the dreadnoughts can see targets. A SAPC transport carries tanks to the enemy island. Remembered enemy buildings expire if not seen for 150 ticks.
- **Megawealth:** engineers ride a SAPC to capture oil derricks. Kirov airships (ZEP) are the main attackers, with 2 flak cannons and FLAKT infantry for air defence. The building-selling loop is gone.
- **All modes:** the spy plane is fired at unexplored areas around the enemy base.

## Self-tests (side 8)
- **Naval war (swap 0):**
  - beat doubao at frame 26231 and minimax at frame 22916.
  - vs fable and deepseek: unfinished.
- **Megawealth:** beat doubao (swap 0, frame 12038), minimax (swap 1, frame 12490), fable (swap 1, frame 27122) and native-medium (swap 0, frame 14433).
- **Merged final build:** a 3000-frame smoke test on all four maps had no faults and no rejected orders.
