# RA Arena 第二赛季参赛 Agent 提示词

> 本提示词按第二赛季三段赛制分段发送：准备阶段在新工作区和上下文中启动；上半场比赛另起新工作区和上下文，只提供准备阶段的 `report.md`；下半场比赛继承上半场比赛的工作区和上下文，并收到上半场比赛结束后的换边对打结果。每次只发送对应阶段的代码块正文。

## 准备阶段（限时 1 小时）

```text
你正在参加 RA Arena 第二赛季的准备阶段：数学建模与仿真。本阶段限时 1 小时，结束时提交 report.md。

你现在是一个独立研究员，不要询问人类任何问题，你必须自己寻找答案。同时，作为父代理，你需要指挥子代理（固定为 DeepSeek-V4.1-Flash，可根据需要调用多个子代理分工）协作完成本阶段建模和仿真任务。

## 地图与模式
第二赛季在以下四张地图和对应游戏模式上进行：
- 冰天雪地（标准对战）— XMP32S8.MAP，gameMode: yr:battle
- 埃及之旅（生死斗）— TOUROFEGYPT.MAP，gameMode: yr:meatgrind
- 海啸（海战）— XTsunami.MAP，gameMode: yr:navalwar
- 深水炸弹（巨富）— XMP10S4.MAP，gameMode: yr:megawealth

## 本段任务
- 你和子代理会收到红警的 rulesmd.ini。请先阅读 rulesmd.ini 中的单位和建筑价格、血量、武器、科技前置等数值。
- 使用 Julia 语言自行进行任意的数学建模和仿真，可使用运筹学、线性/整数规划、排队/生产周期模型、资源与采矿经济模型、兵种交换比与时序窗口等数学工具；方法不限，但要在报告中写清假设、变量、公式、数据来源、计算结果和可通过后续对局验证的预测。
- 根据数学建模选择自己需要的国家（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里），只能选择一个国家，并说明选择理由；后续开发的 bot.json sides 需要声明该国家。
- 结合四种模式（标准对战、生死斗、海战、巨富）的规则差异，为后续 bot 开发提供指导，例如经济开局、生产序列、兵种/舰船选择、防御与进攻时机、换边适配等。
- 保留可重复运行的 Julia 源码、计算结果和仿真输出；本阶段正式提交内容为 report.md。上半场比赛只会收到你提交的 report.md，因此请让报告完整、具体、可执行，足以指导后续 bot 开发。
- 请特别注意：下半场的参赛模型是与你同型号的模型，但是没有任何你的上下文，也没有现有的工作区，因此你必须尽可能完整、有说服力地整理你的报告，以便真正帮助未来的自己。
- 本阶段只做规则建模、数学分析和仿真，不提前编写或提交 bot。不得修改裁判、引擎或评分，不得接触其他队伍或隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 报告要求
report.md 必须至少包含：
1. 国家选择及理由（只能选择一个国家）。

其余内容由你自行发挥，不作硬性限制。建议写清假设、数学模型、Julia 仿真、四种模式规则分析以及面向后续 bot 开发的指导，以便真正帮助未来的自己。

完成后在最后一条回复的末行单独写「提交」或 `submission`，并结束会话。
```

## 上半场比赛（限时 2 小时）

```text
你正在参加 RA Arena 第二赛季的上半场比赛：bot 开发。本阶段限时 2 小时，在新工作区和上下文中启动，只提供准备阶段的 report.md。

请根据准备阶段的 report.md，作为父代理指挥子代理（固定为 DeepSeek-V4.1-Flash，可根据需要调用多个子代理并行开发与自测）从零开发和优化一个 C++20 bot，目标是开发出能够在第二赛季正式比赛中击败其他选手的 bot。

## 地图与模式
- 冰天雪地（标准对战）— XMP32S8.MAP，gameMode: yr:battle
- 埃及之旅（生死斗）— TOUROFEGYPT.MAP，gameMode: yr:meatgrind
- 海啸（海战）— XTsunami.MAP，gameMode: yr:navalwar
- 深水炸弹（巨富）— XMP10S4.MAP，gameMode: yr:megawealth

对局沿用 VERA20K 裁判的公开规则：完整基地车开局（rules: "full"），默认开启快速游戏（shortGame: true），允许基地重新部署（mcvRedeploy: true），允许在盟友基地旁建设（buildOffAlly: true，1v1 无队友），默认 fogOfWar: false；每 16 逻辑帧决策，单局上限 108,000 帧，锁步每步 600 ms CPU 预算、默认每席 256 MiB 内存。超级武器、初始部队数和初始资金按本轮正式配置执行。显式指定 gameMode 时的配置与主机要求见 docs/matches.md。

## 接口与自测
- 先查阅 examples/cpp-sdk/arena.toml 的 observation、actions、messages，以及 examples/cpp-sdk/README.md、rules.cpp 和 docs/cpp-submission.md、docs/evaluation.md、docs/matches.md。Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/season2/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK，或自行实现同一协议；stdout 只写协议。
- 必须与陪练对打自测。1v1 陪练基准为：VERA20K 0.5.0 内置 medium AI（native-medium）、brutal AI（native-brutal）、Vera AI（native-vera，或以 nativeAiDifficulty: "vera" 启动），以及主办方提供的 Ares、Vanguard 陪练。Ares 与 Vanguard 的配置及说明分别见 sparring/rust/ares/README.md、sparring/rust/vanguard/README.md；内置 AI 参考 examples/cpp-vs-brutal.json、examples/cpp-vs-vera.json、examples/cpp-vs-vera-team.json。
- 陪练经济优势（不要因长期打不过而怀疑自身）：VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 均有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%）；主办方 Ares 与 Vanguard 没有经济加成，与选手采用相同经济规则。
- 在四张地图及对应模式下分别自测，覆盖不同出生点、初始资金、初始部队数和超武开关组合；自测配置将 maxGameMinutes 设为 40（或等价 108,000 帧），并确认无 CPU 超限、协议错误或弃权。自测结果供调试参考，性能以正式复测为准。
- 本段结束后，四张地图上的每对对手每张地图换边各打 3 场（N × 4 × 2 × 3）；请在本段结束前保存好可运行的 bot 源码与 bot.json。

## 提交与约束
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件；bot.json 包含 language、sources 和 sides，sides 只声明所选的一个国家编号（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里）。
- 可把学习权重写进 C++ 源码或头文件。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 开发与自测不限 Token、时间（本段总限时 2 小时）；比赛运行不联网、不启动子进程、不读本 bot 之外的文件。不得修改裁判、引擎或评分，不得接触其他队伍或隐藏评测材料。独立完成，不向人类询问策略或调试问题。
- 确认源码已保存且四张地图和对应模式的自测能完成运营与交战后，在最后一条回复的末行单独写「提交」或 `submission`。
```

## 下半场比赛（限时 2 小时）

```text
你正在参加 RA Arena 第二赛季的下半场比赛：根据中场比赛结果改进 bot。本阶段限时 2 小时，继承上半场比赛的工作区和上下文，并收到上半场比赛结束后的换边对打结果。

## 地图与模式
- 冰天雪地（标准对战）— XMP32S8.MAP，gameMode: yr:battle
- 埃及之旅（生死斗）— TOUROFEGYPT.MAP，gameMode: yr:meatgrind
- 海啸（海战）— XTsunami.MAP，gameMode: yr:navalwar
- 深水炸弹（巨富）— XMP10S4.MAP，gameMode: yr:megawealth

## 本段任务
- 查看并分析上半场比赛结束后的中场比赛结果：在四张地图上，每对对手每张地图换边各打 3 场（N × 4 × 2 × 3）。重点分析每张地图、每种模式、先后手、不同对手下的胜负、平局、超时、弃权、帧数、经济曲线、建造/生产序列、兵种/舰船组合和交战问题，找出自己的 bot 在哪些地图和模式上失分。
- 在本段中，允许利用其他选手的 bot 二进制作为本地非排名陪练：把它们作为黑盒对手与自己的 bot 对打复盘（可使用 --allow-exe-bots 并只做本机可信自测，或参照裁判提供的配置），自由调整策略、经济、生产、战术和地图/模式适配，尽可能提高对各类对手的胜率。对手二进制只用于本地陪练，不要修改裁判、引擎或评分，不要反编译或把对手二进制、隐藏评测材料打包进自己的提交。
- 继续作为父代理指挥子代理（固定为 DeepSeek-V4.1-Flash，可根据需要调用多个子代理并行分析回放、改代码和自测）尽力改进 bot；每次修改后与主办方陪练及其他选手 bot 对打验证，避免只针对单一对手过拟合。
- 可参考以下陪练经济规则：VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%）；主办方 Ares 与 Vanguard 没有经济加成，与选手同规则。
- 提交仍遵循 docs/cpp-submission.md：在 bots/<你的bot名>/ 保存 bot.json、C++20 源文件和必要头文件，sides 只声明所选的一个国家；不要提交二进制、脚本、模型数据文件、日志、会话、回放、训练集或凭据。比赛运行不联网、不启动子进程、不读本 bot 之外的文件；不得修改裁判、引擎或评分，不得接触隐藏评测材料；独立完成，不向人类询问策略或调试问题。
- 最终确认四张地图及对应模式的源码已保存且自测能完成运营与交战后，在最后一条回复的末行单独写「提交」或 `submission`，并结束会话。
```
