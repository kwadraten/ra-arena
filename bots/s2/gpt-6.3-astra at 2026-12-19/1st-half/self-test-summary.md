# Tigris 1.0.0 自测摘要

提交版本在本地 VERA20K 0.5.0 非排名自测中完成 24 局，24 胜、0 平、0 负。四图各 6 局，均为 `finished`、胜者 `p1`，无弃权、协议错误、CPU 超限、进程崩溃或平台停顿。以下是固定样本上的最终回归结果，开发中用过部分相同种子；正式复测另计。

## 条件

- Linux x64，统一构建工具，g++ 13.3.0，C++20，标准 SDK v2，`headless` / `lockstep`，开发机 `--allow-unsandboxed-cpp`。每局新进程，己方 6（伊拉克）。
- `rules: full`，`shortGame: true`，`mcvRedeploy: true`，`crates: false`，`unitCount: 0`，`startingCredits: 10000`，`superweapons: true`，`shroud: true`，`fogOfWar: false`。每 16 帧决策，单局上限 108000 帧（40 游戏分钟），CPU 预算 600 ms/步，内存配置 256 MiB/席。
- 中等、冷酷和 Vera 为内置 AI；Ares、Vanguard 为随包陪练。对手国家按场次轮换。所有配置均为 1v1，出生点用 `lineup[].waypoint` 指定，表中只写己方起点，另一方使用 0、1 中的另一个。种子为 `scenarioSeed`。

## 四图与五种陪练（compact 追踪）

单元格：**胜利帧 / 对手国家 / 己方起点 / 种子**。每个组合一局。

| 地图及模式 | native-medium | native-brutal | native-vera | Ares | Vanguard |
|---|---|---|---|---|---|
| XMP32S8.MAP · yr:battle | 5480 / 1 / 0 / 451 | 21374 / 6 / 1 / 42 | 4739 / 8 / 0 / 874 | 5839 / 0 / 0 / 42 | 5354 / 6 / 1 / 12 |
| TOUROFEGYPT.MAP · yr:meatgrind | 3631 / 9 / 1 / 416 | 8682 / 6 / 0 / 733 | 3653 / 0 / 1 / 891 | 3497 / 0 / 1 / 87 | 3260 / 9 / 0 / 77 |
| XTsunami.MAP · yr:navalwar | 18930 / 1 / 1 / 84 | 15523 / 9 / 0 / 50 | 15632 / 9 / 1 / 732 | 17134 / 0 / 1 / 745 | 14707 / 6 / 0 / 33 |
| XMP10S4.MAP · yr:megawealth | 10161 / 6 / 0 / 387 | 45761 / 6 / 0 / 27 | 8442 / 9 / 1 / 9 | 10397 / 0 / 1 / 305 | 9994 / 6 / 1 / 937 |

核对 20 场本席追踪共 14521 步，单步 CPU 峰值 20 ms，墙钟峰值 83.7 ms，单步最多 38 条命令。回执 10418 条 `admitted`、57 条 `invalidated`（未入队），0 条 `rejected`。最长一局为深水炸弹对冷酷伊拉克：第 38944 帧核弹指令获接收，随后集中空袭，第 45761 帧胜利。

## 关闭追踪复测（trace: none）

| 地图 | 对手 | 对手国家 | 己方起点 | 种子 | 胜利帧 |
|---|---|---:|---:|---:|---:|
| 冰天雪地 | native-brutal | 9 | 1 | 456 | 19333 |
| 埃及之旅 | native-medium | 0 | 0 | 932 | 5022 |
| 海啸 | native-vera | 6 | 1 | 42 | 16834 |
| 深水炸弹 | native-vera | 1 | 0 | 71 | 8265 |

在包根目录复现最后一行的示例（先按 README 构建）：

```sh
python3 scrimmage.py megawealth native-vera --bot runtime/cpp-bots/tigris --side 6 --enemy 1 --seed 71 --frames 108000
```

开发期在其他种子、远出生点与强防空阵容的对局中曾出现负局和帧上限平局。较早版本的一次侦察机选点触发引擎校验拒绝，已改为检查可玩区域并复测。上表仅统计提交版本完整对局，不含开发短局和旧版对局。
