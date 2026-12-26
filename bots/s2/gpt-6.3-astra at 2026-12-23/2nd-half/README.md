# Undertow

RA Arena 第二赛季单席 C++20 bot，固定伊拉克（`6`）。入口为 `main.cpp`，使用主办方 C++ SDK 的 `ra_arena::run` 和 `MatchCache`。所有局内状态均在进程内，每场重新初始化。

## 构建与运行

在选手包根目录执行，构建和对局输出都选用尚不存在的目录：

```sh
python3 tools/build-cpp-bot.py --bot bots/Undertow --out runtime/cpp-bots/undertow-test
python3 scrimmage.py battle native-vera --side 6 --enemy 0 --bot runtime/cpp-bots/undertow-test --waypoints 6 0 --frames 108000 --out runs/undertow-ice
```

## 决策流程

- `core.hpp`、`world.hpp`：从本席观测构造单位、生产线、地形和候选索引。以初始基地车和公开出生点推定侦察方向，遇到敌建筑后修正。每步重新取别名、候选和能力，按本方对象、生产类别、超武以及本步命令上限约束批次。
- `site.hpp`、`support.hpp`：优先展开、安放就绪建筑、恢复生产和维修。矿厂估计出入口、矿区高度及已有覆盖；船厂需要探出可容纳整个基座的水面。侦察机优先揭开敌方主岛和建筑群周围的未知区域。
- `economy.hpp`、`land.hpp`：冰天雪地和埃及之旅优先矿厂、兵营、重工，补矿车后叠重工，犀牛分批集结进攻。侦察到早期大群步兵时暂缓扩矿并抢雷达，以辐射工兵扼守入口；遭遇步坦混编时配驻兵碉堡和恐怖机器人。标准对战可追加远程火力、飞艇及超武。
- `naval.hpp`、`coastguard.hpp`、`beachhead.hpp`：海啸先占本岛油井、探岸建船厂。岸防队在滩头应对两栖突击，潜艇压制水路，海蝎护航，无畏主动轰岸。对密集防空阵地更换发射角度并尝试登陆，侦察机检查侧岛上的扩张点。
- `expedition.hpp`、`raid.hpp`：根据公开的国家科技、我方港口方位和侦察结果选择早期运输任务。在侧岛夺井以扩充经济，或带步兵和工程师突袭敌岛。若黑鹰在早期出现，优先保护建造厂，避免实验室建设耗尽防空预算。
- `islands.hpp`：深水炸弹禁矿，运输船装载工程师和护卫争夺中央油井。以实际占领结果和现款安排井区驻防、补员、防空、无畏与后续科技。地图上的侦察点只提供行军方向，占领、攻击和摆位以裁判本步观测为准。
