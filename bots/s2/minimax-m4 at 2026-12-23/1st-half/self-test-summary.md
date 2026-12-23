# korea-storm 自测摘要

环境：RA Arena Season 2 · VERA20K 0.5.0 · Linux x64，g++ 13.3 `-std=c++20 -O2`。
固定开局条件：`unitCount=0`、`startingCredits=10000`、`superweapons=true`、
`crates=false`、`mcvRedeploy=true`、`shortGame=true`，己方国家 1（韩国），
对手国家 6（伊拉克），`intervalFrames=16`，每步 `maxOrdersPerStep=128`（观测实际下发值）。

## 构建与协议健康度

- `python3 tools/build-cpp-bot.py --bot bots/korea-storm --out <dir>` 通过。
- 全部自测对局 `faults=null`：无进程崩溃、无内存超限、无单步 CPU 超限、
  无协议错误、无弃权（forfeit）。
- 冒烟局（battle，3000 帧）与四模式矩阵均正常完成运营与交战。

## 四模式 × native-medium（各 1 局 + 换边 1 局）

| 模式 | 地图 | 结果 | 备注 |
|---|---|---|---|
| battle | XMP32S8.MAP | 负 / 负（60000 帧上限内被终结） | 双方均有交战，我方击杀分 27k–31k，对手 60k+（内置 AI 有 1.25 倍采矿收入） |
| meatgrind | TOUROFEGYPT.MAP | 40000 帧上限内未终结（我方击杀分占优：62k vs 35k / 37k vs 28k） | 修正矿车指令与行军后由"被速推"变为"压制但未清场" |
| navalwar | XTsunami.MAP | 30000 帧上限内未终结 | 出生点附近无水域时船厂无法放置，退化为陆空打法；对手同样不造海军 |
| megawealth | XMP10S4.MAP | 30000 帧上限内未终结 | 10000 信用一次性预算，兵力规模偏小；油井坐标表已内置但工程师到位慢 |

说明：以上多数为缩短帧上限（25000–60000）的调试局，用于快速迭代；
正式评测为 108000 帧。调试过程中定位并修复的关键问题：

1. 基地车未展开（把 MCV 误判为已有建造厂）→ 修复后开始运营。
2. 对黑幕/不可通行格下 `march` 被引擎 `not_admitted`（单位原地不动）→
   改为自建地形记忆 + BFS 距离场 + 只对当前可见且本兵种可通行的格下令。
3. 对空闲矿车滥发 `harvest` 打断卸矿 → 收入从 ~900 提升到正常水平。
4. 便宜步兵挤占战车预算 → 加余额储备与数量上限。
5. 就绪但无 `place` 候选的建筑（内陆船厂）会卡住建筑队列 → 超时自动 `cancel`。
6. 海战模式无水域时改走陆空路线；巨富模式不建矿场、优先工程师占油井。

## 未覆盖

- 未与 Ares / Vanguard 陪练对局（时间用于修复上述阻断性问题）。
- 未在全部出生点组合上跑满 108000 帧。
