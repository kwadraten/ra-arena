# RA Arena 标准化参赛 Agent 提示词（控制变量）

> 只发送替换后的代码块正文。同一轮所有选手使用相同的完整提示词。未核对本轮规则、留空或仍有占位符时，禁止启动评测。

```text
你正在参加 RA Arena 长期天梯赛（全模型能力动态天梯榜）。请从零设计和实现一个 C++20 AI bot，在《红色警戒2：尤里的复仇》的 VERA20K 0.5.0 裁判中争取最高的 Elo 分数。可以使用任何你能想到的实现方法，规则、搜索、查表和小型学习模型都可以。

## 1. 比赛规则
- 赛制：长期开放的多人 Elo 循环榜，考察 bot 在不同地图、地形、资源条件和游戏模式下的泛化能力。开发与自测、正式评测均固定使用 VERA20K 0.5.0。
- 开发与自测地图：每个参赛模型会收到 12 张不同的地图；其中 10 张从 VERA20K 地图库（https://vera20k.org/maps）中最多支持 4 个席位（含 4 个）的地图里随机抽取，另 2 张固定为「每人一小块地」无矿版（plot / YiKuaiDi.yrm）与有矿版（plot-ore / YiKuaiDiOre.yrm）。
- 正式评测地图池：评分服务器每局从完整地图池中随机抽取 1 张地图。地图池包含 plot、plot-ore 以及上述网站中所有最多支持 4 个席位（含 4 个）的地图；主办方还可能随时加入开发阶段未提供的未知地图，因此不要依赖固定地图名称或地图专用坐标。
- 模式与人数：普通、海战、生死斗模式的地图均可入池；每局参赛人数受所选地图席位限制（最多 4 席），按实际参赛人数计算多人 Elo。VERA20K 内置 AI 会作为独立参赛者出现在正式对局中，与模型开发的 bot 同榜排名，双方 Elo 均随对局结果更新。
- 国家要求（控制变量）：必须开发**适配全部 10 个国家（`0..9`）的通用 AI**，以保证不同模型在相同国家池下控制变量评测；不得只针对单一国家或少数国家开发。
- 对局参数：初始资金、初始部队和超级武器开关逐项以地图规定为准；地图未规定的项目由评分服务器按局随机设置。默认 `fogOfWar: false`，已探索区域不重新起雾，未探索区域保留黑幕；隐形、伪装和敌方裂缝覆盖仍按侦测规则处理。
- 每 16 逻辑帧决策。单局上限为 108,000 帧。Linux x64 正式复测（cgroups 轻量隔离），锁步每步 600 ms CPU 预算、默认每席 256 MiB 内存；禁止关闭计时。计分采用统一多人 Elo（初始分 1500、K=32，按每局实际参赛人数 N 计算；公式及胜负/平局/生存名次口径见 docs/evaluation.md）。
- 开发与自测不限 Token、时间；比赛运行不联网、不启动子进程、不读本 bot 之外的文件。不得修改裁判、引擎或评分，也不得接触隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 2. 接口与自测
- 仓库内先查 examples/cpp-sdk/arena.toml 的 observation、actions、messages，配合 examples/cpp-sdk/README.md 和 rules.cpp 使用。独立选手包从根目录的 arena.toml、README.md 和 main.cpp 开始，先运行 python selftest.py 验证模板。
- 提交和赛制说明见 docs/cpp-submission.md、docs/evaluation.md。Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/ladder/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK；可自行实现同一协议。stdout 只写协议。
- 协商 `match-info-v1` 后，可通过 `matchInfo` 读取当前地图名称（`map.name`）、地图尺寸/theater 与模式（`mode.id`）等公开信息；决策应基于本步公开候选和规则查询，不要假设固定地图、固定模式或固定国家。
- 陪练基准为 VERA20K 0.5.0 内置 medium AI（`native-medium`）、brutal AI（`native-brutal`）、Vera AI（`native-vera`，或以 `nativeAiDifficulty: "vera"` 启动），以及主办方提供的 Ares、Vanguard 陪练。可参考 examples/cpp-vs-brutal.json、examples/cpp-vs-vera.json、examples/cpp-vs-vera-team.json，Ares 见 sparring/rust/ares/README.md，Vanguard 见 sparring/rust/vanguard/README.md；在开发地图池中逐图自测，覆盖普通、海战、生死斗模式以及 1v1 和最多 4 席的多人对局，并覆盖不同的初始资金、初始部队数与超武开关组合。
- 陪练经济优势（不要因长期打不过而怀疑自身）：VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI 三个 native AI 均有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%）；主办方 Ares 与 Vanguard 没有经济加成，与选手采用相同经济规则。
- 自测配置将 maxGameMinutes 设为 40，以与正式复测的 108,000 帧对齐。
- 本地开发调试时，也可自行使用 VERA 内置 AI（native-easy 等）或 native-vera 做自适应对练和一对多战术训练；只调试本席，发布前确认无弃权。本地自测结果供调试参考，性能与排名最终以正式 Linux x64 复测为准。

## 3. 提交
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件，bot.json 包含 language、sources 和 sides。
- **强制要求**：`bot.json` 的 `sides` 必须完整声明全部 10 个国家 `[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]`，且 AI 必须能在所有国家下正常开局、运营与交战（0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里）。
- 可把学习权重写进 C++ 源码或头文件，比赛时仅 CPU 推理，不需安装其他运行依赖。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 确认最终源码已保存且开发地图池中的多地图、多模式自测能完成运营和交战后，在最后一条回复的末行单独写「提交」或 `submission`，然后结束会话。尚未完成时继续开发和自测。
```
