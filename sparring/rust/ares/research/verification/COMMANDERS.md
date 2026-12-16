# 识别对手与复核策略收益

同一个难度字符串可以启动不同指挥器。先固定引擎源版本和席位分派，再比较策略。Ares 只通过 RA Arena 的玩家协议运行。引擎内的研究对手、私有宿主补丁和比赛原始记录不得进入陪练构建。

## 版本和身份

| 分组 | 进入标准 | 能回答的问题 |
| --- | --- | --- |
| 历史 Vanguard | [上游 PR 5055](https://github.com/YuriPlanet/vera20k/pull/5055) 的 [f83cf1e 实现](https://github.com/YuriPlanet/vera20k/blob/f83cf1efb24527589009bdb6a29aba0a3ddbcf4d/docs/bots.md)，对应版本的原生 skirmish 和 `--bot vanguard --ai hard` | 在该历史引擎上能否再现作者报告的趋势 |
| 原生兼容实验 | 将历史接口接入指定新版的独立副本，记录接口改动、源码和可执行文件哈希。确认首席为玩家经济、无内置指挥器，对手为对应正式指挥器 | 同一兼容版本面对 Hard 和 Adaptive 的差异。不得归为原版或 Arena 参赛结果 |
| RA Arena 已发布基线 | 检查实际启动时的 `previous_vera_slots`、难度、帧零经济及玩家席位证明。经典脚本单列 | 当前公开环境的实测结果 |
| 新版 Hard | [56594825](https://github.com/YuriPlanet/vera20k/tree/5659482509ef8fa90fda3abf5377962c9463bd5c) 对应的指挥器模式，`difficulty=hard` 且实际分派为 `AiProfile::Vera`，无旧版槽位 | 同版固定指挥器的表现 |
| 官方 VERA AI | [PR 6206](https://github.com/YuriPlanet/vera20k/pull/6206) 合入后的 [Adaptive 说明](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/docs/en/vera-ai.md)。`difficulty=vera`、`AiProfile::Adaptive` 且无旧版槽位 | 以官方自适应对手作对照和训练对象 |

公开裁判未提供 `native-vera` 时应使用显式支持这一席位的配套实验宿主。禁止把标签改成 Hard 继续跑。启动时核对 AI 分派，结束后核验 `nativeAiProof`、两家开局资金、非被动玩家数、无计时故障和逐局回放。记录宿主源码基线、覆盖层、资源哈希和构建工具链，不能仅按二进制的版本字符串推断行为。

## 比较方法

1. 历史复测使用 Tower、Hills、Arena、Carville、Death、Kaliforn、GoldSt、Lostlake。每图俄对法、美对俄、尤里对美，种子 1 和 2。分别开关箱子，每组 48 局，按客户端时钟 45 帧每秒、162000 帧截止。上述国家配对与种子是复测选择。作者未给出的设置均保留为不确定项。
2. 同版指挥器对照使用同一地图数据、出生点、国家、种子、资金、初始兵力、箱子和帧上限。交换出生点单列。记录时长、胜负、到时、异常次数、动作数与回放哈希。独立分列玩家进程和引擎内调用，区分每帧回调和实际重规划周期。
3. Arena 对照固定 16 帧。对每个 Bot 分别核对其输入和执行能力。历史 Bot 的协议适配会丢失部分任务、地形和指令语义。不能用适配失败推断历史原生算法的上限。检查 `shroud` 与战争迷雾各自的配置。若训练集和复测集有重合，另找留出样本。
4. 需要复核算法强弱时，每组报告胜、负、平、到时、故障和分母。以同图同种子同阵营双方出生点为一个统计单元。跨版本比较只做描述。同对手不等于直接对战。短时训练目标可包含资产估值，不能把到时和代理分换算成获胜。
5. 生产和经济分析从独立回放取得双方同帧快照。固定时点记录余额、累计支出、矿车、矿场、油井、工厂、兵力价值与损失。余额加支出包含初始资金、补贴、出售退款和渗透转移。摧毁工厂后继续核查队列交付间隔，断电后还要排查失去电厂、力场和其他干扰。单次事件后的变化保留因果歧义。

## 从参考实现提出反例

| 参考实现 | Ares 中独立验证的问题 | 建议消融或对照 |
| --- | --- | --- |
| [官方经济和抢占](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/mod.rs#L496-L524) 与 [增产](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/mod.rs#L825-L918) | 正常开局与首矿远离基地时，首笔收入能否支撑新工厂和矿车，工程师到达前是否已被敌方占领 | `oil-race`、`engineer-survey`、`income-search`、`mining-range`、`long-haul` |
| [官方编队](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/army/formation.rs) 与 [战略切换](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/army/strategy.rs) | 进攻收益是否扣除回援时间、被阻断的增援和上次进攻损失，残余兵力能否继续护送扩张 | `campaign-search`、`district-cover`、`expansion-cash`、`mcv-handoff` |
| [官方渗透](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/army/tactics.rs#L859-L1015) 与 [Vanguard 专项行为](https://github.com/YuriPlanet/vera20k/blob/f83cf1efb24527589009bdb6a29aba0a3ddbcf4d/src/sim/bot/chores.rs#L3213-L3457) | 巡逻点能否兼顾多扇入口，攻击远处发电建筑是否能解除另一处防线的威胁，伪装失败会否反复送人 | `counterespionage`、`guard-network`、`spy-raids`、`spy-grid`、`spy-entry` |
| [官方扩张](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/army/expand.rs) 与 [舰队](https://github.com/YuriPlanet/vera20k/blob/5659482509ef8fa90fda3abf5377962c9463bd5c/src/sim/vera_commander/army/strikes.rs) | 水域内能否抵达有效射程，有滩头但首矿无路时会不会空耗基地车 | 分离海岛、断桥、河岸与连续陆地，分别记录抵达和交付 |

每项假设须明确失败反例。使用 `--ablate 名称` 仅关闭指定模块，先比第一次产生不同意图的帧，再比实际指令和后续观测。模块评分不同而整局终态哈希相同，说明该样本没有可见的终态差异。表里的代码链接只用于说明实验设计，不构成运行时依赖。

## 本地复核入口

在 Ares 根目录执行。前两条只检查合成面板和身份边界。实战步骤按[离线调参](OFFLINE.md)准备资源与已核对的实验宿主。训练指令会启动对局，另选空输出目录。

```powershell
python -B -m unittest discover -s research/verification -p test_vera.py
python -B research/verification/offline.py plan --size vera
python -B research/verification/offline.py run --allow-training --size vera --pack $inputs --out $output --game $game --host $hostExe --judge $judgeExe --bot $botExe --jobs 2 --seed 842330 --minutes 810 --timeout 3400
```

`vera` 的训练与留出各有自己的种子，Hard 与 Adaptive 在留出中也使用不同种子。判定难度差异时另外建立同种子配对。参数选择后保留默认基线。离线调参不能改变正式对局信息边界。
