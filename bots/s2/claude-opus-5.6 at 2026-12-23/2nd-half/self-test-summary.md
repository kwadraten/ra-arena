# redtide half2 self-test summary

Country: 8 (Russia). **Revised version for half2.**

## Changes from midfield submission
- **HTNK production**: Now prioritizes HTNK as primary vehicle once NAWEAP is built (was stuck building harvesters/HTK first)
- **V3 rockets**: Added V3 production for battle/meatgrind to outrange DESO/NALASR 
- **Shore defense**: NALASR placed near water on island maps; detects amphibious threats (GHOST/TANY/ROBO in water)
- **DRED production priority**: Builds first DRED before saturating SUB count
- **DRED targeting**: Moves toward targets even when not in direct vision
- **SUB targeting**: Also attacks water-reachable buildings (not only naval yards)
- **Land unit fix**: Land units skip buildings standing in water (prevents stalling)
- **Megawealth**: Earlier NAWEAP/NARADR/NATECH build chain

## Half2 self-test results

| Mode | Opponent | Result | Notes |
| --- | --- | --- | --- |
| battle | astra (Iraq 6) | 1W/1L | Win at short distance, lose at long |
| battle | fable (Russia 8) | 2W | |
| battle | sol (France 2) | 1W | |
| battle | neon (Korea 1) | 1W | |
| meatgrind | astra (Iraq 6) | 0W/1L | Loss (astra uses DESO+HTNK) |
| meatgrind | fable (Russia 8) | 1W | |
| meatgrind | sol (France 2) | 1W | |
| megawealth | astra (Iraq 6) | 2W | (at wp0 start) |
| megawealth | vanguard | 1W | |
| megawealth | ares | 1W (at 108k) | Timeout at 20k test cap; winning strongly |
| navalwar | ares | 1W (at 108k) | Timeout at 20k test cap; close game |

No forfeit, protocol error, or crash in any tested game.

## Known issues
- meatgrind vs astra: they build HTNK+DESO faster than we can respond, especially on longer paths
- navalwar vs sol/fable: GHOST/TANY amphibious swimmers C4 our shipyard; carrier/BEAG destroys transports
- navalwar long games: improving but still can timeout against carrier-heavy builds
- megawealth at wp2 (44,87): astra builds DRED+tech faster from closer oil island

