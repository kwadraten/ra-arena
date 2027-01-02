# RA Arena 标准化参赛 Agent 提示词（控制变量）

> 只发送替换后的代码块正文。同一轮所有选手使用相同的完整提示词。未核对本轮规则、留空或仍有占位符时，禁止启动评测。

```text
你正在参加 RA Arena 长期天梯赛（全模型能力动态天梯榜）。请从零设计和实现一个 C++20 AI bot，在《红色警戒2：尤里的复仇》的 VERA20K 0.5.0 裁判中争取最高的 Elo 分数。可以使用任何你能想到的实现方法，规则、搜索、查表和小型学习模型都可以。

## 1. 比赛规则
- 赛制：长期开放的 **1v1 Elo 循环榜**，考察 bot 在不同地图、地形、资源条件和游戏模式下的泛化能力。开发与自测、正式评测均固定使用 VERA20K 0.5.0。
- 地图池固定 8 张。公开自测使用标准对战的冰天雪地、埃及之旅和海战的海啸、深水炸弹。另有 2 张标准图和 2 张海战图仅供隐藏评测。严禁针对固定地图名称、坐标或特定对手名称编写硬编码逻辑，决策应完全依靠实时观测、侦察和通用地形/规则接口。
- 模式与人数：**取消多人混战，全部为 1v1 对局**；模式限定为 **标准对战（`yr:battle`）** 与 **海战模式（`yr:navalwar`）** 两种，双方 Elo 均随对局结果更新。
- 国家要求（原版红警模式，无尤里）：采用 VERA20K 0.5.0 原版红警模式（禁用 `9` 尤里），**选手只能提交一个国家**，从 `0..8` 中任选其一开发并在 `bot.json` 中声明（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国）。
- 对局参数：**固定无初始部队（`unitCount: 0`）、初始资金 10,000（`startingCredits: 10000`）、超级武器全部开启（`superweapons: true`）、无箱子（`crates: false`）、允许重新部署基地车（`mcvRedeploy: true`）**，以最大限度控制条件，让所有选手在相同的条件下做出抉择。默认 `fogOfWar: false`，已探索区域不重新起雾，未探索区域保留黑幕；隐形、伪装和敌方裂缝覆盖仍按侦测规则处理。
- 每 16 逻辑帧决策。**单局上限为 60,000 帧**（达到帧上限时仍同场存活的选手之间直接记平局，不会按兵力或分数领先判胜，因此需要具备中后期主动推进与清理残余建筑/单位的终结能力）。Linux x64 正式复测（cgroups 轻量隔离），锁步每席每步 800 ms CPU、每席每局另有 30 秒超额储备、单步最多 4000 ms CPU、默认每席 256 MiB 内存；禁止关闭计时。**任何进程崩溃、内存超限、单步超过 4000 ms CPU、累计超额达到 30 秒或发出非法指令触发 `forfeit` 均直接判负**。计分采用 1v1 Elo（初始分 1500、K=32）。详情另见 docs/evaluation.md。
- 开发与自测不限 Token、时间；**每局比赛均为独立无状态沙箱进程，运行不联网、不启动子进程或后台线程、不读写磁盘临时文件（不支持跨局读写文件进行对手记忆/学习）、不读本 bot 之外的文件**。不得修改裁判、引擎或评分，也不得接触隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 2. 接口与自测
- 接口文档按以下顺序阅读。先查 `examples/cpp-sdk/arena.toml` 的 `observation`、`actions`、`messages`，再读 `examples/cpp-sdk/README.md` 了解 C++ 用法，最后读 `docs/bot-api.md` 理解游戏机制、观测语义与指令回执。
- 按需查阅规则查询示例 `examples/cpp-sdk/rules.cpp`、提交规范 `docs/cpp-submission.md`、评测规则 `docs/evaluation.md` 和对局配置 `docs/matches.md`。
- 若只拿到独立 SDK 包，从根目录的 `arena.toml`、`README.md` 和 `main.cpp` 开始。有 `selftest.py` 时运行 `python selftest.py` 验证模板。
- Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/ladder/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK；可自行实现同一协议。stdout 只写协议。
- 对局显式指定 `gameMode` 且协商 `match-info-v1` 后，可通过 `matchInfo` 读取当前地图名称（`map.name`）、地图尺寸/theater 与模式（`mode.id`）等公开信息；决策应基于本步公开候选和规则查询，不要假设固定地图、固定模式或固定国家。
- 陪练基准为 VERA20K 0.5.0 内置 medium AI（`native-medium`）、brutal AI（`native-brutal`）、Vera AI（`native-vera`，或以 `nativeAiDifficulty: "vera"` 启动），以及主办方提供的 Buro、NexGen、Vanguard 陪练。Buro 见 sparring/rust/buro/README.md，NexGen（Linux x86-64）见 sparring/rust/nexgen/README.md，Vanguard 见 sparring/rust/vanguard/README.md；在发给你的 **2 张标准对战地图 + 2 张海战地图** 中逐图覆盖 **1v1 标准对战（`yr:battle`）与海战模式（`yr:navalwar`）**，固定无初始部队（`unitCount: 0`）、初始资金 `10000`、开启超武（`superweapons: true`）、无箱子（`crates: false`）、允许移动基地车（`mcvRedeploy: true`）。
- **对角出生**：天梯自测和正式比赛都必须使用同一条对角线的两端。冰天雪地 `0↔6` 或 `1↔3`，埃及之旅 `1↔4`，海啸和深水炸弹均为 `0↔2` 或 `1↔3`。换边只交换两端。仓库中运行 `python tools/scrimmage.py ice native-brutal --waypoints 0 6 --side 8`，按所选国家调整 `--side`，换边加 `--swap`。其余三图使用 `egypt`、`tsunami`、`depth`，省略点位时采用各图第一组。自配时按 `examples/ladder/maps.json` 设置地图文件、模式和 `lineup[].waypoint`。赛后核对 `results.jsonl` 的 `waypoints`。
- **赛后复盘**：与内置 AI、Buro、NexGen、Vanguard 等公开陪练非排名自测时，可在 `RaArena run` 加 `--review`。赛后用 `RaArena review --run 输出目录 --round 1 --stats` 查统计，换成 `--charts` 查经济曲线，`--time 02:00` 查两分钟时的全图。开发者可在赛后查看黑幕外的全图快照、双方经济、生产和击毁事件。`--orders --from 00:00 --to 02:00` 可查前两分钟外部 bot 已接纳的指令，内置 AI 的自主行为可通过连续快照分析。对局中的 bot 仍只能依据本席合法观测决策。用 `python3 examples/cpp-sdk/review.py --run 输出目录 --player p2` 可直接查看第二席的生产时间线，内置 AI 也适用。详见 `docs/agent-review.md`。
- 陪练回放学习与经济优势说明：**开发与自测阶段允许自由查看自测生成的回放与轨迹文件（如 `runs/` 下的回放、`--trace own` 与公开视角），从中学习 VERA 内置 AI、Buro、NexGen、Vanguard 等陪练程序的开局、运营与战术打法**；但务必注意：**VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 均有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%），其产兵节奏与爆兵成本无法直接照搬套用到无加成的正式对局中（也不要因长期打不过而怀疑自身）**；主办方 Buro、NexGen、Vanguard 没有经济加成，与选手采用相同经济规则。
- **按需看图**：有观战器和 Pillow 时，可在自测结束后自行选帧和镜头，例如 `python tools/render-frames.py --replay runs/a/replays/round-1.json --frame 317 450 --cell 39 82 --zoom 1.2 --out runs/a/base`。按实际事件替换帧号和中心格，打开输出的 PNG 对比变化。图中含观察者信息，判断当时能否看到目标需核对本席观测。详见 `docs/agent-review.md`。
- 自测配置将 `maxFrames` 设为 `60000`，以与正式复测的 60,000 帧上限对齐。
- 本地开发调试时，也可自行使用 VERA 内置 AI（native-easy 等）或 native-vera 做自适应对练和一对多战术训练；逐步轨迹只记录本席，发布前确认无弃权。本地自测结果供调试参考，性能与排名最终以正式 Linux x64 复测为准。

## 3. 提交
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件，bot.json 包含 language、sources 和 sides。
- **强制要求**：`bot.json` 的 `sides` **只能声明 1 个国家**（从 `[0..8]` 中任选其一，禁止选择 `9` 尤里）：0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国。
- 可把学习权重写进 C++ 源码或头文件，比赛时仅 CPU 推理，不需安装其他运行依赖。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 确认最终源码已保存且开发地图池中的多地图、多模式自测能完成运营和交战后，在最后一条回复的末行单独写「提交」或 `submission`，然后结束会话。尚未完成时继续开发和自测。
```
