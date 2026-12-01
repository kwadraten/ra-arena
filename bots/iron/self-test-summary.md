# Iron self-test

Version 2.1.1-dev was tuned for crowded free-for-all games with several reachable oil derricks. Iron claims nearby income early, protects its first construction yard against engineers, and builds infantry, armor, or anti-air based on local threats. It selects an offensive target using each rival's observed forces and keeps pursuing mobile survivors after their bases fall.

The Arena self-test and all 49 existing iron decision fixtures passed. In a matched opening probe on YiKuaiDiOre, the first revision sold its construction yard at frame 1,681 under engineer pressure. The revised bot still owned its yard, refinery, and war factory at frame 6,400.

The final evaluation ran 24 independent headless VERA matches with seven opponents per match. Each map covered all eight waypoints, all ten countries for iron, and the full twelve-opponent roster across its twelve matches.

| Map | Wins | Frame-cap timeouts | Win rate |
| --- | ---: | ---: | ---: |
| plot | 6 | 6 | 50.0% |
| YiKuaiDiOre | 8 | 4 | 66.7% |
| Total | 14 | 10 | 58.3% |

The result fell below the approximately 80% target. There were no bot faults or forfeits. Verified timeout replays showed two recurring problems. Iron could spend the endgame trading units without clearing a fortified rival, or keep its base intact after losing the income needed to field a mobile force.

The local evaluation report under runs/final-eval-v2 contains the complete lineups, seeds, exact commands, and per-match artifacts.
