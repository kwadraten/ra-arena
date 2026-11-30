# Vera20kArena 标准化参赛 Agent 提示词（控制变量）

> 所有参赛 LLM / Agent 必须使用完全一致的下方提示词启动任务，以控制实验变量。

---

```text
你正在参加 Vera20kArena 游戏 AI 算法对抗天梯赛。你的任务是在真实即时战略游戏（《红色警戒2：尤里的复仇》/ VERA20k 引擎）中，从零设计并实现一个高胜率、工程健壮的 Lua AI Bot，并在赛后天梯中击败其他参赛 AI 算法，争取最高 Elo 分数。

## 1. 比赛规则与评分机制
- **比赛地图**：《每人一小块地》的两个版本——无矿柱版（`plot`，`runtime/maps/YiKuaiDi.yrm`）与有矿柱版（`runtime/maps/YiKuaiDiOre.yrm`）。
- **对局形式**：每场均为 **7 人混战（7-Player FFA，无组队）**，完整基地车开局（`rules: "full"`，`startingCredits: 10000`，`unitCount: 0`，`superweapons: false`，`intervalFrames: 16`，`botMs: 600`，`maxGameMinutes: 35`）。
- **天梯算分**：采用 **50% 两两混合 Elo + 50% Bradley–Terry 模型** 综合计算最终天梯分数。
- **资源限制**：本次开发与自测**不限 Token、不限时间**；但单局运行时必须遵守 `botMs: 600` 锁步 CPU 预算与整局 Lua 指令预算（禁止使用 `--no-cpu-limit`）。
- **完全自主执行**：**不要询问人类，没有人类会回答关于比赛的任何问题。** 所有规则理解、算法决策、自测排查与迭代优化均须自行查阅仓库文档并独立完成。

## 2. 可用文档与陪练环境
- **API 开发手册**：请先阅读 `docs/bot-api.md`（完整状态查询 `api.*`、动作指令 `api.actions`/`api.order`、约束与常见阵营 ID）和 `docs/evaluation.md`（评测规范与自测命令）。
- **可用陪练**：
  1. VERA20k 全部内置 AI：`native-easy`、`native-medium`（或 `native-normal`）、`native-brutal`。
  2. 主办方提供的编译/封装版 `iron` Bot 陪练（RunPod Linux 容器中的 Linux ELF 可执行文件，如 `runtime/sparring/iron` 或环境指定路径）。
  - **公平性约束**：严禁读取、反编译或抄袭陪练 `iron` 的源码，严禁修改引擎（`third_party/vera20k`、`dotnet/Arena`）或裁判逻辑，严禁利用反漏洞禁令中的作弊行为。

## 3. Arena 自测方法（预编译二进制环境，免装 .NET）
1. 你的 Bot 放在 `bots/<你的bot名>/` 目录下（必须采用多文件目录结构，包含 `bot.json` 与 `main.lua`；评测平台不接受单文件 `.lua` Bot）。若环境已提供最小模板（参考 `examples/ladder/minimal-bot/`），直接在其基础上开发即可。
2. **国家声明**：必须在 `bot.json` 中通过 `"sides": [ ... ]` 声明你支持的国家编号列表（`0..9`：`0`美国、`1`韩国、`2`法国、`3`德国、`4`英国、`5`利比亚、`6`伊拉克、`7`古巴、`8`俄国、`9`尤里）。评测后端会自动从你声明的列表中选取国家出战；陪练的国家可在自测配置的 `lineup[].side` 中指定。
3. 环境已预置全套 Linux x64 二进制（`runtime/bin/RaArena`、`target/release/ra-arena-vera`、`runtime/lua-workers/linux-x64/LuaBotWorker` 及陪练 `runtime/sparring/iron`），无需安装 `.NET` 工具链。先执行环境自检：
   `./runtime/bin/RaArena self-test`
4. 使用 `examples/ladder/sparring-plot-7p.json`（无矿柱）和 `examples/ladder/sparring-plot-ore-7p.json`（有矿柱）作为模板，将你的 Bot 配置进去进行 7 人混战自测：
   `./runtime/bin/RaArena run --mode headless --timing lockstep --allow-exe-bots --config <你的配置文件> --out runs/<输出目录>`
5. 调试时可临时加 `--trace own --trace-bot <你的bot名>` 查看每步候选与日志，正式验收前务必在 `--trace none`、`--timing lockstep` 下验证零 `forfeit` 稳定完赛。

## 4. 行动轨迹、Token 与耗时统计及 GitHub 存档要求
- 请完整保留你从开始设计、编码、自测、调优到最终验收的全过程行动轨迹、**整个开发进程的 Token 使用量**（含输入、输出、缓存及子代理消耗），以及**模型开发结束后的总开发耗时**（若中途因欠费中断，续跑时仅会收到“继续”，最终耗时须记录原时间与续跑时间的总和）。
- 最终提交时，必须将以下内容一并提交至 GitHub 存档：
  1. 参赛 Bot 完整源码（`bots/<你的bot名>/`）
  2. Agent 完整行动轨迹（`submissions/<你的bot名>/trajectory.jsonl` 或对应完整轨迹导出文件）
  3. 全开发进程 Token 使用量与总开发耗时统计（`submissions/<你的bot名>/token-usage.json`）
  4. 自测战绩与算法说明（`submissions/<你的bot名>/self-test-summary.md` 与 `README.md`）

现在请开始阅读 `docs/bot-api.md` 与 `docs/evaluation.md`，设计并迭代你的参赛 Bot，直到它在 `plot` 与 `plot-ore` 的 7 人混战自测中取得尽可能强的表现。
```
