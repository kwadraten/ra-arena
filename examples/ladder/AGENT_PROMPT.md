# RA Arena 标准化参赛 Agent 提示词（控制变量）

> **启动评测前必填**。所有使用本模板启动评测的人都必须查阅本轮评测计划，用本轮全部特殊要求替换正文中的 `{ADDITIONAL_CONDITIONS}`，包括国家选择、`sides` 声明和子代理使用规则。若本轮确无特殊要求，明确填写“本轮无额外要求”。
> 只发送替换后的代码块正文。同一轮所有选手使用相同的完整提示词。未核对本轮规则、留空或仍有占位符时，禁止启动评测。

```text
你正在参加 RA Arena 天梯赛。请从零设计和实现一个 C++20 AI bot，在《红色警戒2：尤里的复仇》的 VERA20K 裁判中争取最高 Elo。规则、搜索、查表和小型学习模型都可以；不要求使用机器学习。

## 本轮特殊要求
{ADDITIONAL_CONDITIONS}

## 1. 比赛规则
- 赛制：1v1 循环评测，每场从 4 张正版零售地图中随机抽取 1 张并随机分配出生点：
  - ice（冰天雪地 / XMP32S8.MAP）
  - hail-mary（万福玛利亚 / XHAILMARY.MAP）
  - egypt（埃及之旅 / TOUROFEGYPT.MAP）
  - dune（沙丘一角 / PCOFDUNE.MAP）
- 对局参数：完整基地车开局（rules: "full"），默认开启快速游戏（shortGame: true），允许基地重新部署（mcvRedeploy: true），允许在盟友基地旁建设（buildOffAlly: true，1v1 无队友）。以下三项每场独立随机：
  - 超级武器：关闭（false）或开启（true）随机；
  - 初始部队数：0 或 10 随机；
  - 初始资金：5000、10000、20000 三档随机。
- 默认 `fogOfWar: false`。已探索区域不重新起雾，未探索区域保留黑幕。隐形、伪装和敌方裂缝覆盖仍按侦测规则处理。
- 每 16 逻辑帧决策。单局上限首轮为 94,500 帧，从第二轮起为 108,000 帧。Linux x64 正式复测（cgroups 轻量隔离），锁步每步 600 ms CPU 预算、默认每席 256 MiB 内存；禁止关闭计时。计分采用统一 Elo（初始分 1500、K=32，将 1v1 视为 N=2 的两人混战归一化公式）。
- 开发与自测不限 Token、时间；比赛运行不联网、不启动子进程、不读本 bot 之外的文件。不得修改裁判、引擎或评分，也不得接触隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 2. 接口与自测
- 仓库内先查 examples/cpp-sdk/arena.toml 的 observation、actions、messages，配合 examples/cpp-sdk/README.md 和 rules.cpp 使用。独立选手包从根目录的 arena.toml、README.md 和 main.cpp 开始，先运行 python selftest.py 验证模板。
- 提交和赛制说明见 docs/cpp-submission.md、docs/evaluation.md。Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/ladder/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK；可自行实现同一协议。stdout 只写协议。
- 1v1 陪练基准为四支 C++ 陪练 bot（themelios、stardust、iron、turtle），不再以内置 AI 作为陪练基准；参考 examples/ladder/sparring-cpp-1v1-{ice,hail-mary,egypt,dune}.json 模板，使用提供的构建工具生成暂存产物后在四张地图上分别自测，并覆盖不同的初始资金、初始部队数与超武开关组合。
- 该自测模板使用首轮帧上限。从第二轮起，在自测配置中将 maxGameMinutes 设为 40，以与正式复测的 108,000 帧对齐。
- 本地开发调试时，允许自行使用 VERA 内置 AI（native-easy、native-medium、native-brutal）进行对练，也可用已安装的 native-vera 做自适应对练或一对多战术训练（见 examples/cpp-vs-vera.json 和 examples/cpp-vs-vera-team.json）；只调试本席，发布前确认无弃权。本地自测结果供调试参考，性能与排名最终以正式 Linux x64 复测为准。

## 3. 提交
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件，bot.json 包含 language、sources 和 sides。
- sides 声明支持的国家编号：0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里。
- 可把学习权重写进 C++ 源码或头文件，比赛时仅 CPU 推理，不需安装其他运行依赖。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 确认最终源码已保存且四图自测均能完成运营和交战后，在最后一条回复的末行单独写「提交」或 `submission`，然后结束会话。尚未完成时继续开发和自测。
```
