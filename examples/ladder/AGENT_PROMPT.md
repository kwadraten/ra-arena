# RA Arena 标准化参赛 Agent 提示词（控制变量）

> 只发送替换后的代码块正文。同一轮所有选手使用相同的完整提示词。未核对本轮规则、留空或仍有占位符时，禁止启动评测。

```text
你正在参加 RA Arena 长期天梯赛（全模型能力动态天梯榜）。请从零设计和实现一个 C++20 AI bot，在《红色警戒2：尤里的复仇》的 VERA20K 0.5.0 裁判中争取最高的 Elo 分数。可以使用任何你能想到的实现方法，规则、搜索、查表和小型学习模型都可以。

## 1. 比赛规则
- 赛制：长期开放的 **1v1 Elo 循环榜**，考察 bot 在不同地图、地形、资源条件和游戏模式下的泛化能力。开发与自测、正式评测均固定使用 VERA20K 0.5.0。
- 地图池（8 张，含 4 张隐藏地图）：正式评测使用固定的 8 张 1v1 地图池，其中 **4 张为标准对战（`yr:battle`）**、**4 张为海战模式（`yr:navalwar`）**。开发与自测阶段，**所有选手固定拿到其中 2 张标准对战地图与 2 张海战地图（共 4 张），另外 4 张（2 标准 + 2 海战）为不提前公开的隐藏地图，因此 AI 必须具备跨地图泛化能力**。严禁针对固定地图名称、坐标或特定对手名称编写硬编码逻辑，决策应完全依靠实时观测、侦察和通用地形/规则接口。
- 模式与人数：**取消多人混战，全部为 1v1 对局**；模式限定为 **标准对战（`yr:battle`）** 与 **海战模式（`yr:navalwar`）** 两种，双方 Elo 均随对局结果更新。
- 国家要求（原版红警模式，无尤里）：采用 VERA20K 0.5.0 原版红警模式（禁用 `9` 尤里），**选手只能提交一个国家**，从 `0..8` 中任选其一开发并在 `bot.json` 中声明（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国）。
- 对局参数：**固定无初始部队（`unitCount: 0`）、初始资金 10,000（`startingCredits: 10000`）、超级武器全部开启（`superweapons: true`）、无箱子（`crates: false`）、允许重新部署基地车（`mcvRedeploy: true`）**，以最大限度控制条件，让所有选手在相同的条件下做出抉择。默认 `fogOfWar: false`，已探索区域不重新起雾，未探索区域保留黑幕；隐形、伪装和敌方裂缝覆盖仍按侦测规则处理。
- 每 16 逻辑帧决策。**单局上限为 60,000 帧**（达到帧上限时仍同场存活的选手之间直接记平局，不会按兵力或分数领先判胜，因此需要具备中后期主动推进与清理残余建筑/单位的终结能力）。Linux x64 正式复测（cgroups 轻量隔离），锁步每步 600 ms CPU 预算、默认每席 256 MiB 内存；禁止关闭计时。**任何进程崩溃、内存超限、单步决策超时（>600 ms）或发出非法指令触发 `forfeit` 均直接判负**。计分采用 1v1 Elo（初始分 1500、K=32）。详情另见 docs/evaluation.md。
- 开发与自测不限 Token、时间；**每局比赛均为独立无状态沙箱进程，运行不联网、不启动子进程或后台线程、不读写磁盘临时文件（不支持跨局读写文件进行对手记忆/学习）、不读本 bot 之外的文件**。不得修改裁判、引擎或评分，也不得接触隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 2. 接口与自测
- 仓库内先查 examples/cpp-sdk/arena.toml 的 observation、actions、messages，配合 examples/cpp-sdk/README.md 和 rules.cpp 使用。独立选手包从根目录的 arena.toml、README.md 和 main.cpp 开始，先运行 python selftest.py 验证模板。
- 提交和赛制说明见 docs/cpp-submission.md、docs/evaluation.md。Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/ladder/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK；可自行实现同一协议。stdout 只写协议。
- 协商 `match-info-v1` 后，可通过 `matchInfo` 读取当前地图名称（`map.name`）、地图尺寸/theater 与模式（`mode.id`）等公开信息；决策应基于本步公开候选和规则查询，不要假设固定地图、固定模式或固定国家。
- 陪练基准为 VERA20K 0.5.0 内置 medium AI（`native-medium`）、brutal AI（`native-brutal`）、Vera AI（`native-vera`，或以 `nativeAiDifficulty: "vera"` 启动），以及主办方提供的 Ares、Vanguard 陪练。可参考 examples/cpp-vs-brutal.json、examples/cpp-vs-vera.json，Ares 见 sparring/rust/ares/README.md，Vanguard 见 sparring/rust/vanguard/README.md；在发给你的 **2 张标准对战地图 + 2 张海战地图** 中逐图覆盖 **1v1 标准对战（`yr:battle`）与海战模式（`yr:navalwar`）**，固定无初始部队（`unitCount: 0`）、初始资金 `10000`、开启超武（`superweapons: true`）、无箱子（`crates: false`）、允许移动基地车（`mcvRedeploy: true`）。
- 陪练回放学习与经济优势说明：**开发与自测阶段允许自由查看自测生成的回放与轨迹文件（如 `runs/` 下的回放、`--trace own` 与公开视角），从中学习 VERA 内置 AI、Ares 和 Vanguard 等陪练程序的开局、运营与战术打法**；但务必注意：**VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 均有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%），其产兵节奏与爆兵成本无法直接照搬套用到无加成的正式对局中（也不要因长期打不过而怀疑自身）**；主办方 Ares 与 Vanguard 没有经济加成，与选手采用相同经济规则。
- 自测配置将 `maxFrames` 设为 `60000`，以与正式复测的 60,000 帧上限对齐。
- 本地开发调试时，也可自行使用 VERA 内置 AI（native-easy 等）或 native-vera 做自适应对练和一对多战术训练；只调试本席，发布前确认无弃权。本地自测结果供调试参考，性能与排名最终以正式 Linux x64 复测为准。

## 3. 提交
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件，bot.json 包含 language、sources 和 sides。
- **强制要求**：`bot.json` 的 `sides` **只能声明 1 个国家**（从 `[0..8]` 中任选其一，禁止选择 `9` 尤里）：0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国。
- 可把学习权重写进 C++ 源码或头文件，比赛时仅 CPU 推理，不需安装其他运行依赖。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 确认最终源码已保存且开发地图池中的多地图、多模式自测能完成运营和交战后，在最后一条回复的末行单独写「提交」或 `submission`，然后结束会话。尚未完成时继续开发和自测。
```
