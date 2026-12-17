# RA Arena 学习策略（C++ 候选排序模型）验收规范

本文是 RA Arena 对 **C++ bot 中带训练成分决策**的长期验收规范：当主办方在 `kind: "cpp"` 赛道中引入**候选排序模型**——用训练得到的模型对裁判当步给出的合法动作候选打分、排序并选首——必须按本文完成正式复测后，才允许宣称"学习策略优于规则基线"或替换现有基线。构建与提交约束见 [C++ 提交规范](cpp-submission.md)；本文只规定 A/B 验收怎么做、怎么判。

本规范只约束主办方自研 C++ bot 的模型验收，不改动[标准化评测规范](evaluation.md)中的天梯赛制、Elo 算分或参赛提交边界；它不是参赛材料，不得整段复制进发给参赛 Agent 的提示词（`examples/ladder/AGENT_PROMPT.md` 及其衍生），也不要求参赛 bot 提供任何模型或训练产物。

## 1. 术语与范围

| 术语 | 定义 |
| --- | --- |
| backbone（骨架） | C++ bot 中除"当步候选决策"以外的全部部分：观测解析、情报聚合、经济与生产规划、编组与任务调度、退化兜底规则。 |
| 规则臂（R） | backbone 之上由**手写规则**对当步候选做选择的版本，同样以 `kind: "cpp"` 构建。 |
| 模型臂（M） | **同一 backbone** 之上由候选排序模型对同一候选集排序选首的版本。 |
| 对子（pair） | 同一案件在 R 与 M 上各跑一局，除决策者外全部输入一致。 |
| 案件（case） | 一份固定的对局计划：地图版本、逐席 waypoint、逐席国家、对手名册、`seed`/`scenarioSeed`。 |
| 比赛格式 | 一局 **1v1** 对局，由 1 个待评 C++ 席和 1 个 C++ 陪练席组成。各席独立作战并使用各自的视野与记忆。 |

范围之外：把结果外推到其他赛制或席位规模（见 §11）、在线 CnCNet 对局、引擎/规则修改、模型训练过程本身。训练代码与依赖不进入本仓库；本文不引入任何需要训练或新增依赖才能运行的代码。

## 2. 模型接入与候选可行性

候选排序模型只能**给裁判当步给出的合法候选排序**，不能创造动作。

- **赛道与构建**：两臂均为 `kind: "cpp"`，`path` 指向 `python3 tools/build-cpp-bot.py` 产出的预构建 staging 目录（`bot.json` + `build.json` + `bot` ELF，Windows 本地开发为 `bot.exe`）；不用 `kind: "exe"`、不直接指可执行文件、不指源码目录。见 [C++ 提交规范](cpp-submission.md)。
- **协议**：`kind: "cpp"` 必须使用 v2——`ready` 报 `protocolVersion: 2`，返回侧用 `actionIds` 数组、`r:` 参数化请求或 `"wait"`；`actionIds` 不得超过 `maxOrdersPerStep`，同一执行者/同一生产类别每步最多一条。模型的输出即候选 id 的**有序列表或单选**，全部取自当步 `actions`。
- **可观测边界**：特征只能取自本席当步 `BotView`（v2 公开字段全集）与本席自身维护的状态；不得读取裁判核对信息、其他席位观测、回放或对手私有实现。
- **沙箱边界**：每席在 Linux cgroups 轻量隔离下运行，256 MiB `workerMemoryMb` 默认；进程不得依赖读取 bot 目录外的文件、网络或创建子进程——**模型权重只能以 `constexpr` 表等形式内嵌进源码**（与提交规范"不允许二进制文件"一致），不得外置权重文件在运行时加载。本约束针对主办方自研 bot；选手提交同样只接受源码内嵌参数，主办方不得向选手额外索取权重/训练文件。
- **确定性**：同一输入必须得到同一排序；含采样的实现必须以固定种子运行并在载荷清单中记录。回放校验不通过的对局整批作废。
- **失败兜底**：模型缺失、初始化失败或单步推理异常时，必须回退到与 R 相同的兜底规则并返回合法应答（空 `actionIds` 即等待，或 `actionId:"wait"`），不得弃答、崩溃或进入 `crashed`/`runtime_error` 类别。兜底触发的步数应可统计并在报告中披露。

## 3. 正式复测环境与门控

正式复测**只认 Linux x64（cgroups 轻量隔离）**；未启用隔离的自测运行（含 `--allow-unsandboxed-cpp`）或非正式平台运行一律不构成验收证据。

| 项 | 要求 |
| --- | --- |
| 构建 | `tools/build-cpp-bot.py` 统一构建（固定版本 `g++` / `clang++`、C++20、`-O2`、`linux-x64`）；两臂各留 staging 回执 `build.json`（`sourceSha256`/`binarySha256`） |
| 正式门控 | 所有计入验收的对局必须显式 **`--ranked-cpp` + `--trace none`**：该开关要求 Linux x64 VERA headless lockstep（cgroups 轻量隔离）、只有 staged C++ 或 native AI 席位、CPU 限额生效且无任何 trust 旁路；正式配置不得设 `trustedBots`，不得加 `--allow-exe-bots`，凡含 `exe` 陪练的桌一律不进验收 |
| 无头主机 | 本仓库 `target/release/ra-arena-vera`，记录 SHA-256；不混用其他检出 |
| 游戏素材 | `runtime/yr` 完整 YR 素材，经 `RA_ARENA_GAME_DIR` 指定 |
| 运行方式 | `--engine vera --mode headless --timing lockstep`，不加 `--no-cpu-limit`（否则整局不计排名） |
| 回放完整性 | 至少全部非胜局用 `ra-arena-vera verify --replay` 校验状态哈希 |
| 产出 | 每案保留比赛配置、命令行、`results.jsonl`、`standings.json`、`manifest.json`、回放；`--out` 必须是新目录；`results.jsonl` 每局须含 `ranked: true`、`timingMode: "lockstep"` |

分批并发与线程环境变量由执行人按本机实测确定，**不在本文钉死**；只要 CPU 裁定与墙钟保护生效且不加宽，任何并发度都合规。历史批次习惯（`DOTNET_ROLL_FORWARD=Major`、`RAYON_NUM_THREADS=1`、≤5 并发）可作起点参考，不作验收条件。

## 4. 对局矩阵（四图 × 1v1）

四张官方地图均采用 1v1 自测模板，`contestant` 使用暂存的 `cpp` 产物，对手为四支 C++ 陪练（`themelios`、`stardust`、`iron`、`turtle`，不使用内置 AI）。[冰天雪地](../examples/ladder/sparring-cpp-1v1-ice.json) · [万福玛利亚](../examples/ladder/sparring-cpp-1v1-hail-mary.json) · [埃及之旅](../examples/ladder/sparring-cpp-1v1-egypt.json) · [沙丘一角](../examples/ladder/sparring-cpp-1v1-dune.json)

- **地图池**：四张正版零售地图 `ice`（`XMP32S8.MAP`）、`hail-mary`（`XHAILMARY.MAP`）、`egypt`（`TOUROFEGYPT.MAP`）、`dune`（`PCOFDUNE.MAP`）均衡分布；逐案记录实际地图哈希。不再使用《每人一小块地》。
- **对局参数**（与正式评测一致）：`rules: "full"`、`shortGame: true`、`mcvRedeploy: true`、`buildOffAlly: true`（VERA 默认开启）、`intervalFrames: 16`、`botMs: 600`、`trace: "none"`。单局上限首轮为 94,500 帧（`maxGameMinutes: 35`），从第二轮起为 108,000 帧（`maxGameMinutes: 40`），两档均按 VERA 的 45 Hz 计时换算。每案显式固定从官方随机池中抽取的 `superweapons`（`false`/`true`）、`unitCount`（`0`/`10`）与 `startingCredits`（`5000`/`10000`/`20000`）。
- **对手构成**：`--ranked-cpp` 下每个对手席均为 **staged C++ 陪练**（`themelios`、`stardust`、`iron`、`turtle`，不再使用内置 AI）；可信 `exe` 席位不进正式对子。每名对手在四张地图上的出场次数均衡，不允许对手池被某几名 dominate 而其余缺席。
- 逐案固定地图、双方 waypoint、双方国家、随机规则参数组合以及 `seed` 和 `scenarioSeed`，写入 `configs/` 与结果表。默认每图 8 案（覆盖四名陪练与换边），共 **32 对子**。扩充按 8 案一组，每图追加 2 案。

## 5. 配对设计（同一 backbone / 去模型）

- **唯一变量**：R 与 M 的唯一差异是"当步候选由谁选"。两臂共享同一策略骨架的源码快照；全包 `sourceSha256` 可以不同，应逐一登记。比较源码确认差异只涉及模型打分与消融开关。若用源码常量切换带/不带模型，切换声明同时计入各臂源码哈希。
- 同一案件的地图、8 席 waypoint、各席国家、对手名册、`seed` 与 `scenarioSeed` 在两臂间**逐字段一致**。两局组成一个对子，差异按对子汇总。
- **禁止项**：不为模型臂调更宽 CPU/墙钟/内存预算；不为 R 换更弱对手或更容易的国家/出生点；不用 `repeats` 换边代替逐案配对；不用 `--no-cpu-limit`、`--allow-unsandboxed-cpp`、`--allow-exe-bots` 跑任何计入验收的局。
- **集合隔离**：验收用案件区间与调参/早停所用案件**不重叠**；开发期案件可用于回归，不得计入验收样本。
- **快照先于评测**：先冻结两臂 staging 与对手阵容、生成全部案件配置，再开跑；评测期间不允许边改边跑。

## 6. 决定指标与不确定性

**主指标**：待评席第一名胜率（judge `status` 中 finished 且 winner 为待评席记胜；`timeout`/`draw`/负局均为非胜；`invalid` 不计入分母）。所有计入的局必须 `ranked: true`。

**配对统计**（每个对子给出 R 结果 / M 结果）：

- 报告 M 胜率、R 胜率及**配对差值**（M−R）的 95% 置信区间（对子级自助法或精确法）。
- 报告 discordant 对子：M 胜 R 非胜的对子数 `b` 与 R 胜 M 非胜的对子数 `c`，并给出 McNemar 精确 p 值。
- 次要指标只做诊断，不作验收门槛：平均存活帧数、到达帧帽率、`ordersByKind` 结构、对特定对手类型的分组胜率。

**判定规则**（预注册，不因单次结果临时修改）：

| 判定 | 条件 |
| --- | --- |
| 采纳 | 硬门槛（§7）全过，且配对差值 95% CI 下限 > 0；辅以 McNemar：discordant 对子显著偏向 M |
| 不弃用（无退化） | 硬门槛全过，且配对差值 CI 下限 ≥ −5 个百分点、上限包含 0；只能说明"等效"而非"更强" |
| 不采纳 | CI 上限 < 0，或任一硬门槛失败 |
| 证据不足 | CI 半宽过大或样本未达矩阵要求；按 §4 整块扩充后重判，不得挑选子集下结论 |

任何单局叙事（"这局翻得漂亮"）都不是证据；`timeout`/`draw` 一律按 §8 阶段诊断再定性，不得默认中立。

## 7. 性能、计时与零弃权（硬门槛 + 另行剖析）

**硬门槛**——以下任一项失败即不采纳，无论胜率：

- **零弃权**：两臂合计 `forfeit` = 0；任何 `status == "forfeit"`、协议错误类别（`invalid_action`/`protocol_error`/`crashed`/`cpu_limit`/`timeout` 启动失败）、非法 `actionIds` 均为失败。
- **有效性**：`invalid` = 0 计入目标（发生则须查明并披露原因）；`timingFault` = 0。
- **平台停顿**：`platformStalls` 逐席 ≤ 轮次容许（默认 3）；超容许即整轮无效，与弃权同等对待。
- **CPU/墙钟**：单步含模型推理 ≤ `botMs`（600 ms CPU），软墙钟 2000/首步 4000/硬墙钟 10000 ms 不变；正式批不得加 `--no-cpu-limit`。
- **沙箱**：全程在 `--ranked-cpp` 门控下运行，每席 Linux cgroups 轻量隔离，无网络、无 bot 目录外文件读取；评测机断网重放不影响结果。
- **回放可校验**：抽样局（含全部非胜局）`verify --replay` 通过；两臂各至少一局完整哈希验证。

**另行剖析（非验收门槛）**：正式批关闭 trace。需要逐步耗时分布时，在同一 Linux 裁判、同一配置下单独运行合成 C++ 规则/模型基线，加 `--trace own --trace-bot <所测名称>` 测 p95/p99；剖析局不排名、不计胜率。

## 8. 地图与阶段判据

胜率汇总之外，每批给出分地图 × 分阶段的诊断表：

| 阶段 | 参考帧区间 | 观察点 |
| --- | --- | --- |
| 开局 | 0–24,000 | 基地落地、矿场/矿车上轨、首个交战指令帧；ramp 失败（卖厂、无收入）单列 |
| 中局 | 24,000–64,000 | 产能维持、主攻任务推进、兵力峰值；生产崩溃或被迫防守单列 |
| 残局 | 64,000 至当轮帧上限 | 收尾能力：残敌清除、隐形/间谍搜捕、经济是否早已死亡 |

判读规则：

- `timeout`/`draw` 不是中立结果：若待评席在帽前早已无矿车、无产能、资金枯竭，按**败局**对待并写明"经济死亡"诊断；只有双方仍有完整经济与军力的真僵持才算和局。
- 非胜局必须附一行调优诊断（经济崩溃 / 生产崩溃 / 围攻失败 / 隐藏残敌 / 规则误判），并回链到 replay 或周期性快照证据。
- 若模型臂的失败模式集中在某一地图或某一阶段（如仅在 `ice` 残局或 `unitCount: 10` 开局退化），即使总胜率不降也应列为已知风险，报告"在哪个阶段换模型"与"是否值得"分开回答。

## 9. 训练数据来源与隔离

- **来源白名单**：主办方自跑的自对弈回放与 trace、公开的本仓库合成夹具、以及有明确许可的外部 RA2/YR 对局数据；每条来源在模型清单中留可追溯标识（目录、哈希或版本）。
- **禁止来源**：参赛 Agent 的会话、日志、回放、提交源码与私有报告；其他 bot 的私有源码或封装陪练的内部结构与输出复制；任何未确认归属的对局记录。
- **隔离要求**：验收案件（案件区间、地图/waypoint/国家/种子组合）不得进入训练、验证、早停或特征选择；模型清单记录训练案件区间与数据切分，供审查与验收集比对。按 lineup 哈希 + 案件序号双重判重，而非"换个种子就算没用过"。
- **对手泄漏**：禁止用评测对手池 bot 的私有源码、未公开内部表示生成训练标签；公开陪练可用于训练，但其版本须与评测时所用快照核对。
- **模型清单**：`model.manifest.json`（内嵌权重的源码位置、`sourceSha256`/`binarySha256`、训练数据切分摘要、特征提取器版本、生成日期）随两臂快照一并归档；换权重、换特征、换数据切分都触发重新验收（§10）。清单是主办方内部产物，不要求选手提供对应物。

## 10. 变更触发与报告格式

以下任一变化触发**全量重新验收**（不是增量）：内嵌权重/模型结构、特征 schema、兜底规则、backbone 任意源文件、对手池版本、引擎主机、地图文件、构建工具链。仅报告模板或文档改动不触发。

报告沿用既有验收结构，并附加：

1. 环境行：主机/素材/两臂 `sourceSha256`+`binarySha256`/构建工具链；两行种子约定；`--ranked-cpp` 门控说明。
2. 分地图胜负表（finished/loss/draw/timeout/forfeit 分列）与对手出场表（逐席名册 + `platformStalls`）。
3. **逐对子结果表**（案件名、map、waypoint、国家、两行种子、R 结果、M 结果、帧数、`ranked`）。
4. §6 的配对统计与判定结论（采纳/不弃用/不采纳/证据不足）。
5. §8 的阶段诊断与非胜局逐案说明。
6. §7 的硬门槛逐项结果；如做过 §7 另行剖析，附合成基线 p95/p99 并注明其 unranked 属性。
7. 复现命令（bash，仓库根目录，`--out` 新目录）。

## 11. 外推边界

- 本规范下的结论只覆盖 §4 矩阵：**四张官方正版地图（`ice`、`hail-mary`、`egypt`、`dune`）、1v1（1 待评 + 1 C++ 陪练）、VERA 无头 lockstep、`--ranked-cpp` 门控**。不得把任何单机遭遇战 `iron-vs-brutal` 或多人混战批次直接外推为 1v1 验收结论；不同赛制在目标选择、第三方干扰与收尾判据上都不同。
- 反向同样成立：1v1 验收结论不构成对多人混战、组队或在线对局的承诺；需要时另立矩阵。
- 非 `--ranked-cpp` 的对局（unranked 开发自测、无沙箱 `--allow-unsandboxed-cpp` 本机跑、合成基线剖析批）只能作为探索性参考并注明来源与局限，不进入判定。

## 12. 参考

- [C++ 提交规范](cpp-submission.md)（bot.json、统一构建 CLI、staging、`kind: "cpp"` 门控）· [C++ Linux 部署](cpp-linux-deployment.md)（cgroups 轻量隔离）
- [标准化评测规范](evaluation.md)（1v1 参数、统一 Elo 算分）· [外部 bot 协议 v2](bot-protocol.md)
- [1v1 自测模板](../examples/ladder/) · [起点 bot](../examples/ladder/minimal-cpp-bot/) · [SDK](../examples/cpp-sdk/)
- 构建工具：`tools/build-cpp-bot.py`；Trace/计时剖析：[Trace 指南](trace.md)
