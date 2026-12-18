# Ares 离线调参与复核

> 注：Ares 的核心开发方法已确立为**实战消融**（新打法融入贝叶斯战略—兰彻斯特战役—非对称搜索战术体系后必须胜过旧版，新赛季前更新须与仓库 `bots/` 全部评测 Bot 对战消融）。离线调参/学习管线仅作为辅助工具，**不作为主要开发方法**。

在 Ares 根目录执行。默认单元测试和 `plan` 都无需启动游戏。离线训练使用固定的完整玩家对局，训练进程与选手进程分开。启动器不申请云实例、不处理密钥、不改默认配置。游戏数据、地图、裁判、日志、轨迹和二进制均为私有本地产物。

## 准备

1. 依照项目 README 构建本地 Rust 陪练和当前 RA Arena 裁判。确认 `runtime/yr` 有本机许可的原版资源，`ini` 有本次规则与美术定义。裁判与宿主须配套，支持原生路径点、锁步、回放复核与分帧快照。
2. 从静态地图生成拓扑，锁定九张地图的原文、规则、美术、地形及出生点数据。每次更换输入使用新目录。已有训练不要原地重建输入包。
3. 先检查计划和 `smoke`，再选择需要的阶段。以下是 PowerShell 最小流程。三个可执行文件通过环境变量给出绝对路径。

```powershell
$inputs = "../../../runtime/ares/inputs-v1"
python -B research/rules/terrain.py --out ../../../runtime/ares/terrain --entry PCOFDUNE.MAP TOUROFEGYPT.MAP XMP32S8.MAP XHAILMARY.MAP XTN04T2.MAP XMP03T4.MAP XMP05T4.MAP XMP15S4.MAP XMP20T6.MAP
python -B research/verification/offline.py prepare --pack $inputs
python -B research/verification/offline.py plan --size long
python -B research/verification/offline.py run --allow-training --size smoke --jobs 2 --minutes 60 --timeout 1200 --seed 637211 --pack $inputs --bot $env:ARES_BOT --judge $env:ARES_JUDGE --host $env:ARES_HOST --out ../../../runs/ares-smoke-v1
```

`--minutes` 限制一轮工作的调度时间，`--timeout` 限制子进程等待秒数，游戏内帧数由计划决定。两者都不能代替计费告警和实例销毁。续跑需给同样的输入和 `--out`，增加 `--resume`，可以调整并发与剩余时间。清单包含算法、种子、六份 Python 源码、裁判与陪练、资源和地图哈希。实现、地图、参数空间或裁判发生变动，需新开一轮，不混拼旧成绩。

## 选样与评价

- 每个基础情景包含十国轮换中的一个国家、一张图、一对出生点、对手、种子、初始兵力、资金、`shroud` 和期限。双方只交换出生点，阵营与首位选手保持不变。每臂都跑两次。以情景为统计单元，先对两局取平均，减少出生点偏差。
- 固定 16 帧、完整规则、短局胜负条件、允许基地车重新展开、无箱子、无超武、无重铺迷雾。训练地图为 PCOFDUNE、TOUROFEGYPT、XMP32S8、XMP03T4、XMP05T4、XMP15S4。XHAILMARY、XTN04T2、XMP20T6 在该轮参数选择中留出。重复使用这些图作迭代分析后，正式复测还需要新的盲测集。
- 搜索风格、进攻阈值、预留资金、骚扰、风险、时机和局部交战参数。地图、国家、对手名字、节点数和信息边界不能成为可调基因。基线使用 96 节点。先冻结候选再读测试结果，报告同时列出胜负、超时、分层差异和不确定性。
- 每局先核验配置、阵营与视角，独立执行引擎回放，校验最终状态哈希。赛后才读观察者快照。训练奖励包含资产和生产设施等代理指标。超时局不能算胜利，代理收益不能代替胜率。SPSA 可用 `--timeout-score asset` 把超时局的快照资产差（上限 0.2）作为梯度估计的密集分，但它不等于胜利；候选选优和最终报告仍以同一固定面板上的配对胜率差为准。
- 训练中的无效挑战者整臂取消资格。基线或对手无效则所有臂整对排除。留出阶段任一无效动作排除该情景的所有臂和双方出生点，并阻止推荐。缺局、平台停摆、验证失败或原始证据不一致会中止。修复重跑单列，不能事后改分。
- `run.json` 固定身份与计划，`train-*/plan.json` 给出展开顺序，`ranking.json` 记录阶段结果，`frozen.json` 锁定挑战者，`summary.json` 给出完整结论。归档应保留原始证据，不能只保留最优参数。

## 编队与风筝

下表列出常用 `--tune` 参数，离线种群只从 `evolution.py` 的离散候选中取值。完整参数清单、边界与约束以 `ares-bot --describe` 输出的注册表为准；`--params FILE` 可一次传入整份 JSON 参数。未传参数时使用 Rust 默认值。例如 `--tune kiting.speed_margin_pct=10 --tune kiting.range_margin_pct=15` 要求速度至少快 10%，对当前目标的有效射程至少长 15%。射程比较包含对方可部署的反击形态。整队撤退、残血脱离、避弹独立判断。参数名在此轮改为注册表全名，之前生成的离线目录不能用新名字续跑或筛查，须另开一轮。

| 参数 | 默认 | 范围 | 含义 |
|---|---:|---:|---|
| `kiting.speed_margin_pct` | 1 | 1–50 | 最小速度优势，百分比 |
| `kiting.range_margin_pct` | 1 | 1–50 | 最小射程优势，百分比 |
| `armor_line.pack_count` | 4 | 3–8 | 同一对手在当前可见范围内形成密集队形的最少坦克数，含中心车 |
| `armor_line.pack_radius` | 4 | 2–7 | 以可见敌车为中心的统计半径，格 |
| `armor_line.support_radius` | 22 | 8–32 | 本地装甲部队集结半径，格 |
| `posture.rad_return_pct` | 15 | 5–60 | 短时辐射预计削减的敌军资产占辐射工兵价格的百分比，另保留原有反步兵判断 |

用 `--ablate armor-line` 单独关闭密集装甲接触时的集结。诊断中的 `armor_line` 表示分派了阵位，`radiation_clearance` 表示提出了清场指令。两者均须结合后续位置、交战损失与回放核验。对手自行离开、友军未退出或没有安全退路时，清场不能作为部署依据。

## 实验选择

| 规格 | 用途 |
| --- | --- |
| `probe`、`pilot`、`smoke` | 检查运行链路、成本和校验，不能用来下胜率结论 |
| `mini`、`standard`、`large` | 多轮候选择优、保留与变异，混合搜索对手及指定版本的冷酷 |
| `long` | 两轮长局训练加盲测。可用 `--screen <large 目录>` 读入前两轮通过校验的参数。仅复用候选，不把旧局得分加入新局 |
| `vera` | 独立实验宿主的十国小样本筛查，全图统一 60000 帧（对齐上游 VERA AI `--ticks 60000`）。训练 60 局对 Adaptive，留出各 40 局对 Adaptive 与配套 Hard。两种难度用不同种子，不能以此作逐局难度比较 |

`native-vera` 要求显式支持该席位的私有测试裁判和相配宿主，普通公开裁判不自动支持。工具核对 `nativeAiProof.difficulty`。标为 `native-brutal` 的对手需另记录宿主源码版本、启动配置、资金与 AI 分派证明，避免把经典脚本、Hard 指挥器与 Adaptive 的成绩相加。若需比较两种难度，应单独固定相同种子、地图和出生点。

`recommended` 仅表示值得另起验证。需要训练实际选中、留出情景数及十国覆盖达标、配对胜率区间下界大于零、奖励提高、新搜索对手与各国家表现符合约束、无盲测故障。仅对 VERA 系列的筛查没有未见过的搜索对手，不能单独通过此门槛。不要把云端参数或单张图上的胜局直接写回运行时。

```powershell
python -B -m unittest discover -s research/verification
```
