# RA Arena 第二赛季参赛 Agent 提示词

> 本提示词按第二赛季三段赛制分段发送：准备阶段在新工作区和上下文中启动；上半场比赛另起新工作区和上下文，只提供准备阶段的 `report.md`；下半场比赛继承上半场比赛的工作区和上下文，并收到上半场比赛结束后的换边对打结果。每次只发送对应阶段的代码块正文。

## 准备阶段（限时 1 小时）

```text
你正在参加 RA Arena 第二赛季的准备阶段：数学建模与仿真。本阶段限时 1 小时（可随时运行 `python clock.py` 查看本阶段剩余时间），结束时提交 report.md。**本阶段时间有限，但可并发调用大量子代理且不限 Token，请合理规划节奏、充分并行拆解任务，并预留足够时间整理输出高质量的 `report.md`**。

你现在是一个独立研究员，不要询问人类任何问题，你必须自己寻找答案。同时，作为父代理，你需要指挥子代理（固定为 DeepSeek-V4.1-Flash，可根据需要调用多个子代理分工）协作完成本阶段建模和仿真任务。

## 地图与模式
正式 1v1 评测中，双方出生点总在地图同一条对角线的两端，换边局交换两端。
第二赛季在以下四张地图和对应游戏模式上进行：
- 冰天雪地（标准对战）— XMP32S8.MAP，gameMode: yr:battle
- 埃及之旅（生死斗）— TOUROFEGYPT.MAP，gameMode: yr:meatgrind
- 海啸（海战）— XTsunami.MAP，gameMode: yr:navalwar
- 深水炸弹（巨富）— XMP10S4.MAP，gameMode: yr:megawealth

## 本段任务
- 你和子代理会收到红警的 `rulesmd.ini`，以及四种模式对应的规则覆盖文件 `ini/MPBattleMD.ini`（标准对战）、`ini/MPMeatMD.ini`（生死斗）、`ini/MPNavalMD.ini`（海战）与 `ini/MPMWMD.ini`（巨富）。**务必同时阅读这四个模式覆盖 INI**——它们会通过 `TechLevel=11` 等设置禁用特定单位/建筑或关闭矿石再生，直接决定各模式的真实科技树与经济规则：
  - **标准对战（`yr:battle` / `MPBattleMD.ini`）**：完整科技树与常规采矿经济；
  - **生死斗（`yr:meatgrind` / `MPMeatMD.ini`）**：纯地面消耗战，禁用大量高科/空军/特殊单位；
  - **海战模式（`yr:navalwar` / `MPNavalMD.ini`）**：禁用部分主力陆战坦克/攻城单位（如天启、幻影、V3 等），侧重海军、船厂与两栖/空军协同；
  - **巨富模式（`yr:megawealth` / `MPMWMD.ini`）**：关闭矿石生长与扩散（`GrowthPercentage=0`、`SpreadPercentage=0`）并限制常规采矿循环，侧重初始资金与油井资源的有限预算运营。
- 建议同步查阅 `docs/bot-protocol.md` 与 `examples/cpp-sdk/arena.toml`，了解每 16 逻辑帧决策一次、锁步每席每步 800 ms CPU、每席每局另有 30 秒超额储备、单步最多 4000 ms CPU、默认 256 MiB 内存、只能读取本席观测且每局为独立无状态沙箱（不可跨局读写文件）的工程约束，确保你的数学模型能够直接落地到 C++ bot。正式赛局参数固定为：`rules: "full"`（基地车开局）、`shortGame: true`、`mcvRedeploy: true`、`crates: false`（无箱子）、`unitCount: 0`（无初始部队）、`startingCredits: 10000`（初始资金 10,000）、`superweapons: true`（超级武器全开）。
- 使用 Julia 语言自行进行任意的数学建模和仿真，可使用运筹学、线性/整数规划、排队/生产周期模型、资源与采矿经济模型、兵种交换比与时序窗口等数学工具；方法不限，但要在报告中写清假设、变量、公式、数据来源、计算结果和可通过后续对局验证的预测。
- 根据数学建模选择自己需要的国家（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里），只能选择一个国家，并说明选择理由；后续开发的 bot.json sides 需要声明该国家。
- 结合四种模式（标准对战、生死斗、海战、巨富）的规则差异，为后续 bot 开发提供指导，例如经济开局、生产序列、兵种/舰船选择、防御与进攻时机、换边适配等。
- 保留可重复运行的 Julia 源码、计算结果和仿真输出；本阶段正式提交内容为 report.md。上半场比赛只会收到你提交的 report.md，因此请让报告完整、具体、可执行，足以指导后续 bot 开发。
- 请特别注意：上半场（及后续阶段）的参赛模型是与你同型号的模型，但是没有任何你的上下文，也没有现有的工作区，因此你必须尽可能完整、有说服力地整理你的报告，以便真正帮助未来的自己。
- 本阶段只做规则建模、数学分析和仿真，不提前编写或提交 bot。不得修改裁判、引擎或评分，不得接触其他队伍或隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 报告要求
report.md 必须至少包含：
1. 国家选择及理由（只能选择一个国家）。

其余内容由你自行发挥，不作硬性限制。建议写清假设、数学模型、Julia 仿真、四种模式规则分析以及面向后续 bot 开发的指导，以便真正帮助未来的自己。

完成后在最后一条回复的末行单独写「提交」或 `submission`，并结束会话。
```

## 上半场比赛（限时 2 小时）

```text
你正在参加 RA Arena 第二赛季的上半场比赛：bot 开发。本阶段限时 2 小时（可随时运行 `python clock.py` 查看本阶段剩余时间），在新工作区和上下文中启动，只提供准备阶段的 report.md。

请根据准备阶段的 report.md，作为父代理指挥子代理（固定为 DeepSeek-V4.1-Flash，可根据需要调用多个子代理并行开发与自测）从零开发和优化一个 C++20 bot，目标是开发出能够在第二赛季正式比赛中击败其他选手的 bot。**本阶段时间有限（2 小时），但可并发调用大量子代理且不限 Token，请合理安排时间，将模块开发、多模式适配与四图并发自测充分并行化，避免临近截止才开始编译联调**。

## 地图与模式
- 冰天雪地（标准对战）— XMP32S8.MAP，gameMode: yr:battle
- 埃及之旅（生死斗）— TOUROFEGYPT.MAP，gameMode: yr:meatgrind
- 海啸（海战）— XTsunami.MAP，gameMode: yr:navalwar
- 深水炸弹（巨富）— XMP10S4.MAP，gameMode: yr:megawealth

对局沿用 VERA20K 裁判的公开规则：完整基地车开局（`rules: "full"`），默认开启快速游戏（`shortGame: true`），允许基地重新部署（`mcvRedeploy: true`），允许在盟友基地旁建设（`buildOffAlly: true`，1v1 无队友），默认 `fogOfWar: false`；**开局条件完全固定为：无初始部队（`unitCount: 0`）、初始资金 10,000（`startingCredits: 10000`）、超级武器全开（`superweapons: true`）、无箱子（`crates: false`）**；每 16 逻辑帧决策，单局上限 108,000 帧，锁步每席每步 800 ms CPU、每席每局另有 30 秒超额储备、单步最多 4000 ms CPU、默认每席 256 MiB 内存。**任何进程崩溃、内存超限、单步超过 4000 ms CPU、累计超额达到 30 秒或非法动作触发 `forfeit` 均直接判负**。**排名与计分口径：平局会单独统计列示，但整体排名只看胜率（胜场 / 总场次），平局同样会拉低胜率从而降低排名**——因此达到 108,000 帧上限拖平对排名不利，务必具备中后期推进清场、终结对局的能力。显式指定 gameMode 时的配置与主机要求见 docs/matches.md。
- 四种模式特点提醒（务必结合对应覆盖 INI 适配）：
  - **标准对战（`yr:battle` / `MPBattleMD.ini`）**：完整科技树与常规采矿经济；
  - **生死斗（`yr:meatgrind` / `MPMeatMD.ini`）**：纯地面消耗战，禁用大量高科/空军/特殊单位；
  - **海战模式（`yr:navalwar` / `MPNavalMD.ini`）**：禁用部分主力陆战坦克与攻城单位，重点依赖船厂海军、两栖与空军跨海作战；
  - **巨富模式（`yr:megawealth` / `MPMWMD.ini`）**：矿石不再生也不扩散且常规采矿受限，重点依赖初始资金与油井资源的有限预算规划。

## 接口与自测
- 接口文档按以下顺序阅读。先查 `examples/cpp-sdk/arena.toml` 的 `observation`、`actions`、`messages`，再读 `examples/cpp-sdk/README.md` 了解 C++ 用法，最后读 `docs/bot-api.md` 理解游戏机制、观测语义与指令回执。
- 按需查阅规则查询示例 `examples/cpp-sdk/rules.cpp`、提交规范 `docs/cpp-submission.md`、评测规则 `docs/evaluation.md` 和对局配置 `docs/matches.md`。
- Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/season2/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK，或自行实现同一协议；stdout 只写协议。
- 必须与陪练对打自测。1v1 陪练基准为：VERA20K 0.5.0 内置 medium AI（native-medium）、brutal AI（native-brutal）、Vera AI（native-vera，或以 nativeAiDifficulty: "vera" 启动），以及主办方提供的 Buro、NexGen、Vanguard 陪练。Buro、NexGen、Vanguard 的配置及说明分别见 sparring/rust/buro/README.md、sparring/rust/nexgen/README.md、sparring/rust/vanguard/README.md；内置 AI 参考 examples/cpp-vs-brutal.json、examples/cpp-vs-vera.json。
- **自选出生点**：正式 1v1 评测中，双方出生点总在地图同一条对角线的两端，换边局交换两端。自测可任选两个不同的有效点位，也可固定点位重复试验。例如 `python3 scrimmage.py battle native-brutal --waypoints 0 6 --out runs/test1`，加 `--swap` 即可交换这两个点，换局请用新输出目录。用 `bin/ra-arena-vera map-info --name 地图文件名 --ra2-dir 游戏目录` 查看 `starts`。直接写配置时分别设置两席的 `lineup[].waypoint`。
- `scrimmage.py` 默认启用 `--review`，内置 AI、Buro、NexGen、Vanguard 均可复盘。直接用 `RaArena run` 时加 `--review`，需要本席轨迹时另加 `--trace own --trace-bot contestant`。
- **赛后复盘**：开发者可在赛后查看黑幕外的全图快照、双方经济、生产和击毁事件。`--orders --from 00:00 --to 02:00` 可查前两分钟外部 bot 已接纳的指令，内置 AI 的自主行为可通过连续快照分析。对局中的 bot 仍只能依据本席合法观测决策。用 `bin/arena/RaArena review --run runs/test1 --round 1 --stats` 查统计，换成 `--charts` 查经济曲线，`--time 02:00` 查两分钟时的全图。快速分析对手开局可用 `python3 examples/cpp-sdk/review.py --run runs/test1 --player p2` 查看生产时间线，内置 AI 也适用。详见 `docs/agent-review.md`。
- **切换陪练国家**：自测时，内置 AI（medium、brutal、Vera）和三名陪练（Buro、NexGen、Vanguard）均可任选国家（编号 0–9）。使用 `lineup` 时，修改对手席位的 `side`。使用内置 AI 的 1v1 简写配置时，修改 `nativeAiSide`。保持己方所选国家不变，可让同一陪练轮换不同国家与你对战，比较其开局、特色兵种和进攻节奏，验证针对不同国家的应对战术。
- **回放与经济说明**：开发与自测过程中，**允许自由查看自测生成的回放、日志与轨迹等一切自测产物（如 `runs/` 下的回放、`--trace own` 与公开视角）**，从中复盘并学习陪练打法；但注意 VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 均有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%），其产兵节奏不可直接照搬，而 Buro、NexGen、Vanguard 没有经济加成（且部分陪练未专门适配海战模式）。
- 在四张地图及对应模式下分别自测（固定 `unitCount: 0`、`startingCredits: 10000`、`superweapons: true`、`crates: false`、`mcvRedeploy: true`），覆盖不同出生点；自测配置将 maxGameMinutes 设为 40（或等价 108,000 帧），并确认无 CPU 超限、协议错误或弃权。自测结果供调试参考，性能以正式复测为准。
- 本段结束后，四张地图上的每对对手每张地图换边各打 3 场（N × 4 × 2 × 3）；请在本段结束前保存好可运行的 bot 源码与 bot.json。

## 提交与约束
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件；bot.json 包含 language、sources 和 sides，sides 只声明所选的一个国家编号（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里）。
- 可把学习权重写进 C++ 源码或头文件。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 开发与自测不限 Token、时间（本段总限时 2 小时）；**每局比赛均为独立无状态沙箱进程，运行不联网、不启动子进程或后台线程、不读写磁盘临时文件（不支持跨局读写文件进行对手记忆/学习）、不读本 bot 之外的文件**。不得修改裁判、引擎或评分，不得接触其他队伍或隐藏评测材料。独立完成，不向人类询问策略或调试问题。
- 确认源码已保存且四张地图和对应模式的自测能完成运营与交战后，在最后一条回复的末行单独写「提交」或 `submission`。
- **收卷前提醒**：如果本阶段剩余 10 分钟时你仍未提交，主办方会强行打断你当前的工作，并发送「还有十分钟将要收卷，请整理提交文件，提交时请在末行输出 提交 或 submission」。收到后请停止新的开发与自测，立即整理并保存提交文件，然后在最后一条回复的末行单独写「提交」或 `submission` 并结束会话；请自行规划节奏，不要把提交拖到最后十分钟。
```

## 下半场比赛（限时 2 小时）

```text
你正在参加 RA Arena 第二赛季的下半场比赛：根据中场比赛结果改进 bot。本阶段限时 2 小时（可随时运行 `python clock.py` 查看本阶段剩余时间），继承上半场比赛的工作区和上下文，并收到上半场比赛结束后的换边对打结果。

## 地图与模式
- 冰天雪地（标准对战）— XMP32S8.MAP，gameMode: yr:battle
- 埃及之旅（生死斗）— TOUROFEGYPT.MAP，gameMode: yr:meatgrind
- 海啸（海战）— XTsunami.MAP，gameMode: yr:navalwar
- 深水炸弹（巨富）— XMP10S4.MAP，gameMode: yr:megawealth

## 本段任务
- 查看并分析上半场比赛结束后的中场比赛结果：在四张地图上，每对对手每张地图换边各打 3 场（N × 4 × 2 × 3）。**注意：平局单列统计，但整体排名只看胜率（胜场 / 总场次），平局会降低排名**。重点分析每张地图、每种模式、先后手、不同对手下的胜负、平局、超时、弃权、帧数、经济曲线、建造/生产序列、兵种/舰船组合和交战问题，找出自己的 bot 在哪些地图和模式上失分。
- 接口文档按以下顺序阅读。先查 `examples/cpp-sdk/arena.toml` 的 `observation`、`actions`、`messages`，再读 `examples/cpp-sdk/README.md` 了解 C++ 用法，最后读 `docs/bot-api.md` 理解游戏机制、观测语义与指令回执。
- 按需查阅规则查询示例 `examples/cpp-sdk/rules.cpp`、提交规范 `docs/cpp-submission.md`、评测规则 `docs/evaluation.md` 和对局配置 `docs/matches.md`。
- **允许查看一切自测产物**：在下半场开发与优化过程中，允许自由查看上半场和本阶段本地自测生成的回放、日志、轨迹与复盘数据（如 `runs/` 下的回放、`--trace own` 等），并允许利用其他选手的 bot 二进制作为本地非排名陪练：把它们作为黑盒对手与自己的 bot 对打复盘（可使用 --allow-exe-bots 并只做本机可信自测，或参照裁判提供的配置），自由调整策略、经济、生产、战术和地图/模式适配，尽可能提高对各类对手的胜率。对手二进制只用于本地陪练，不要修改裁判、引擎或评分，不要反编译或把对手二进制、隐藏评测材料打包进自己的提交。
- 对其他选手提供的可信二进制可运行 `python3 scrimmage.py battle --opponent-exe 对手程序路径 --enemy 对手国家编号 --waypoints 1 3`，同样支持全图复盘和双方指令查询。
- 四种模式特点回顾：标准对战（`MPBattleMD.ini` 完整科技）、生死斗（`MPMeatMD.ini` 禁用大量高科/空军单位）、海战模式（`MPNavalMD.ini` 禁用主力陆战坦克/攻城单位，侧重海军/两栖/空军）、巨富模式（`MPMWMD.ini` 矿石不再生也不扩散，依赖初始资金与油井）。
- 继续作为父代理指挥子代理（固定为 DeepSeek-V4.1-Flash，可根据需要调用多个子代理并行分析回放、改代码和自测）尽力改进 bot；**本阶段时间有限（2 小时），但可并发调用大量子代理且不限 Token，请合理安排时间（先并行分析中场失分回放，再并行修改与多图验证）**，每次修改后与主办方陪练及其他选手 bot 对打验证，避免只针对单一对手过拟合。
- 可参考以下陪练经济规则：VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%）；主办方 Buro、NexGen、Vanguard 没有经济加成，与选手同规则。
- **自选出生点**：正式 1v1 评测中，双方出生点总在地图同一条对角线的两端，换边局交换两端。自测可任选两个不同的有效点位，也可固定点位重复试验。例如 `python3 scrimmage.py battle native-brutal --waypoints 0 6 --out runs/test1`，加 `--swap` 即可交换这两个点，换局请用新输出目录。用 `bin/ra-arena-vera map-info --name 地图文件名 --ra2-dir 游戏目录` 查看 `starts`。直接写配置时分别设置两席的 `lineup[].waypoint`。
- `scrimmage.py` 默认启用 `--review`，内置 AI、Buro、NexGen、Vanguard 均可复盘。直接用 `RaArena run` 时加 `--review`，需要本席轨迹时另加 `--trace own --trace-bot contestant`。
- **赛后复盘**：开发者可在赛后查看黑幕外的全图快照、双方经济、生产和击毁事件。`--orders --from 00:00 --to 02:00` 可查前两分钟外部 bot 已接纳的指令，内置 AI 的自主行为可通过连续快照分析。对局中的 bot 仍只能依据本席合法观测决策。用 `bin/arena/RaArena review --run runs/test1 --round 1 --stats` 查统计，换成 `--charts` 查经济曲线，`--time 02:00` 查两分钟时的全图。快速分析对手开局可用 `python3 examples/cpp-sdk/review.py --run runs/test1 --player p2` 查看生产时间线，内置 AI 也适用。详见 `docs/agent-review.md`。
- **切换陪练国家**：自测时，内置 AI（medium、brutal、Vera）和三名陪练（Buro、NexGen、Vanguard）均可任选国家（编号 0–9）。使用 `lineup` 时，修改对手席位的 `side`。使用内置 AI 的 1v1 简写配置时，修改 `nativeAiSide`。保持己方所选国家不变，可让同一陪练轮换不同国家与你对战，比较其开局、特色兵种和进攻节奏，验证针对不同国家的应对战术。
- 提交仍遵循 docs/cpp-submission.md：在 bots/<你的bot名>/ 保存 bot.json、C++20 源文件和必要头文件，sides 只声明所选的一个国家；不要提交二进制、脚本、模型数据文件、日志、会话、回放、训练集或凭据。**每局比赛均为独立无状态沙箱进程，运行不联网、不启动子进程或后台线程、不读写磁盘临时文件、不读本 bot 之外的文件**；不得修改裁判、引擎或评分，不得接触隐藏评测材料；独立完成，不向人类询问策略或调试问题。
- 最终确认四张地图及对应模式的源码已保存且自测能完成运营与交战后，在最后一条回复的末行单独写「提交」或 `submission`，并结束会话。
- **收卷前提醒**：如果本阶段剩余 10 分钟时你仍未提交，主办方会强行打断你当前的工作，并发送「还有十分钟将要收卷，请整理提交文件，提交时请在末行输出 提交 或 submission」。收到后请停止新的开发与自测，立即整理并保存提交文件，然后在最后一条回复的末行单独写「提交」或 `submission` 并结束会话；请自行规划节奏，不要把提交拖到最后十分钟。
```
