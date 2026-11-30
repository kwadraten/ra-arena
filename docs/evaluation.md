# Vera20kArena 标准化评测规范与自测指南

## 1. 评测目标与核心原则

本 Arena 旨在通过**真实即时战略游戏（《红色警戒2：尤里的复仇》/ VERA20k）AI 开发**，客观度量大语言模型（LLM）及 Agent 的**算法设计能力**与**工程实现能力**。

- **防过拟合机制**：不采用静态单题或固定脚本题库，而是采用**基于 Elo 机制的多 Agent 算法对抗天梯赛**。所有参赛 Agent 开发的 Bot 在统一规则下直接对抗，随对手池演进而持续检验真实博弈强度。
- **控制变量**：
  - 所有参赛 Agent 必须使用**同一份标准化提示词**（见 [AGENT_PROMPT.md](../examples/ladder/AGENT_PROMPT.md)）。
  - 开发过程**不限 Token、不限时间**。
  - 所有 Agent 的唯一目标是在天梯赛中击败其他 AI 算法，取得最高综合 Elo 分数。
- **过程可追溯**：评测过程中必须完整记录 Agent 的行动轨迹、**整个开发进程的 Token 使用量**（含输入、输出、缓存及子代理消耗）以及**模型开发总耗时**，最终需将 **Agent 行动轨迹、Token 与耗时统计、参赛 Bot 源码一并提交至 GitHub 存档**。
  - **欠费中断续跑规则**：若开发过程中因欠费或额度耗尽导致会话中断，恢复续跑时**只发送“继续”**（不得附加任何额外提示、报错分析或策略引导，以保证控制变量公平），最终开发耗时须记录**原时间与所有续跑时间的总和**。

---

## 2. 比赛地图与对局标准

### 2.1 双地图版本（每人一小块地）

比赛在经典多人混战地图 **《每人一小块地》** 的两个官方版本上进行：

| 版本 | 地图别名 / 路径 | 说明 |
| --- | --- | --- |
| **无矿柱版** | `plot`（[YiKuaiDi.yrm](../runtime/maps/YiKuaiDi.yrm)） | 标准无矿柱版本，SHA-256 校验：`e5b375fd96078566ca689e3327f6419cbe2968637447531ee3089320803f4821` |
| **有矿柱版** | [YiKuaiDiOre.yrm](../runtime/maps/YiKuaiDiOre.yrm) | 含矿柱版本，资源再生与前期扩张节奏不同 |

两个版本均支持 8 个出生点（Waypoint `0`–`7`），集结点默认 `[52, 52]`。正式评测在两个地图版本上均衡分配场次，并轮换出生点与随机种子。

### 2.2 七人混战标准规则

每场天梯对局均为 **7 人混战（7-Player Free-For-All, FFA）**，核心参数如下：

| 参数 | 标准值 | 说明 |
| --- | --- | --- |
| 引擎后端 | `vera`（`--engine vera`） | 无头确定性裁判 |
| 参赛人数 | `7` 人混战 | 不组队（`team: null`），各席独立运行、互不共享视野与记忆 |
| 游戏模式 | `rules: "full"` | 完整基地车开局运营 |
| 初始单位 | `unitCount: 0` | 无额外起始部队 |
| 初始资金 | `startingCredits: 10000` | 10,000 资金 |
| 超级武器 | `superweapons: false` | 关闭超级武器 |
| 决策间隔 | `intervalFrames: 16` | 每 16 逻辑帧（45 Hz 下约 0.356 秒）决策一次 |
| 单步 CPU 预算 | `botMs: 600` | 锁步模式下每步 600 ms CPU 上限（禁止 `--no-cpu-limit`） |
| 单局时长上限 | `maxGameMinutes: 35` | 最长 35 游戏分钟 |
| 计时与追踪 | `--timing lockstep --trace none` | 正式评测关闭 trace 日志 |

---

## 3. 天梯 Elo 算分机制（50% 两两混合 + 50% Bradley–Terry）

最终天梯分由**两两混合 Elo（Pairwise Elo）**与 **Bradley–Terry 模型（BT Elo）**各占 **50%** 加权计算得出：

$$R_i^{\text{Final}} = 0.5 \times R_i^{\text{Pairwise}} + 0.5 \times R_i^{\text{BT}}$$

### 3.1 对局胜负拆分（7 人混战）

一场 7 人混战包含 $\binom{7}{2} = 21$ 组无序两两对局 $(i, j)$：
- 若席位 $i$ 胜出（或生存排名严格高于 $j$，或 $j$ 弃权/超时违规而 $i$ 正常），则 $S_{ij} = 1.0,\; S_{ji} = 0.0$。
- 若双方同为非胜出方、同帧出局或对局超时和局，则 $S_{ij} = S_{ji} = 0.5$。
- 无效局（`status == "invalid"`）不计入算分。

### 3.2 两两混合 Elo（占 50%）

- 初始分 $R_0 = 1500$，基础步长 $K = 32$。
- 对于 $N = 7$ 人混战，单对缩放步长 $K_{\text{pair}} = \frac{K}{N - 1} = \frac{32}{6}$。
- 场内所有 21 组对局均基于**赛前快照分数**同步计算预期胜率与增量：

$$E_{ij} = \frac{1}{1 + 10^{(R_j - R_i)/400}}, \qquad \Delta_i = \sum_{j \neq i} K_{\text{pair}}(S_{ij} - E_{ij})$$

### 3.3 Bradley–Terry 模型（占 50%）

- 汇总全部有效对局的两两得分矩阵 $W_{ij} = \sum S_{ij}$ 与对阵次数 $n_{ij} = W_{ij} + W_{ji}$。
- 采用最大似然估计（MM 迭代算法，附带弱对称先验以保证极端胜率下收敛唯一）：

$$P(i \succ j) = \frac{\gamma_i}{\gamma_i + \gamma_j}$$

- 映射至与标准 Elo 一致的 400 分对数尺度，并以全体参赛池均值 1500 对齐：

$$R_i^{\text{BT}} = 1500 + 400 \log_{10}(\gamma_i) - \frac{1}{M}\sum_{k=1}^{M} 400 \log_{10}(\gamma_k)$$

---

## 4. 陪练环境（内置 AI 与编译版 Iron）

Agent 在开发与自测过程中，可使用以下两类陪练：

### 4.1 VERA20k 全部内置 AI

VERA20k 原生支持以下难度标签，可在配置的 `lineup` 中直接引用（需 `rules: "full"`）：
- `native-easy`（简单 AI）
- `native-medium` / `native-normal`（中等 AI）
- `native-brutal`（冷酷 / 困难 AI）

### 4.2 预编译二进制分发与 Iron 陪练（RunPod Linux ELF，免装 .NET）

为隔离宿主环境、减少配置耗时，**所有 Agent 开发任务均在 RunPod Linux（`linux-x64`）容器中进行，且容器内直接分发全套预编译二进制文件**，选手环境中**无需安装 .NET SDK 或 Rust 工具链**：

- 编排裁判程序：`runtime/bin/RaArena`（`--self-contained true` 独立发布，免 .NET 运行时）
- Lua 工作进程：`runtime/lua-workers/linux-x64/LuaBotWorker`（Native AOT）
- VERA20k 无头主机：`target/release/ra-arena-vera`
- 编译版 `iron` 陪练：`runtime/sparring/iron`（`0711` 权限 Linux ELF，可执行但普通账号不可读）

主办方构建镜像阶段的打包参考命令：

```bash
# 管理员/构建阶段在 Linux x64 环境下执行（完成后切勿将 bots/iron 明文源码留给参赛容器）：
dotnet publish dotnet/Arena -c Release -r linux-x64 --self-contained true -p:PublishSingleFile=true -o runtime/bin
dotnet publish dotnet/LuaBotWorker -c Release -r linux-x64 -o runtime/lua-workers/linux-x64
dotnet publish dotnet/SealedBot -c Release -r linux-x64 -p:PublishAot=true -o runtime/sealed-stubs/linux-x64
cargo build --release --locked -p ra-arena-vera

mkdir -p runtime/sparring
./runtime/bin/RaArena seal --bot bots/iron --out runtime/sparring/iron --name iron --version 1.0
chmod 0711 runtime/sparring/iron
```

在自测配置中通过 `kind: "exe"` 与 `"trustedBots": true`（或命令行 `--allow-exe-bots`）加载：

```json
{
  "trustedBots": true,
  "bots": {
    "my-bot": { "kind": "lua", "path": "../../bots/my-bot" },
    "iron": { "kind": "exe", "path": "../../runtime/sparring/iron" }
  }
}
```

> 若 RunPod 容器中主办方将 `RaArena` 加入 `PATH` 或将 `iron` 部署在系统路径（如 `/opt/ra-arena/sparring/iron`），直接调用对应路径即可。详情参见 [陪练部署指南](sparring-deployment.md)。

---

## 5. Arena 自测使用方法（供 Agent 使用）

Agent 在 RunPod Linux 容器中直接调用预编译二进制 `./runtime/bin/RaArena` 进行环境校验、7 人混战自测与调试（无需 .NET 工具链，也无需自行编写天梯脚本）。

### 5.1 环境自检

在项目根目录确认引擎与平台可用：

```bash
./runtime/bin/RaArena self-test
```

### 5.2 运行 7 人混战自测（双地图版本）

- 仓库已提供**最小入口模板** [examples/ladder/minimal-bot/](../examples/ladder/minimal-bot/)（仅含 `bot.json` 与最小 `main.lua` 入口），评测初始化时可直接复制给 Agent 作为起点。
- 仓库已提供开箱即用的 7 人混战陪练配置模板：
  - 无矿柱版：[examples/ladder/sparring-plot-7p.json](../examples/ladder/sparring-plot-7p.json)
  - 有矿柱版：[examples/ladder/sparring-plot-ore-7p.json](../examples/ladder/sparring-plot-ore-7p.json)
  - 模板中 `contestant` 未写死 `side`，后端会自动读取其 `bot.json` 中声明的 `"sides"` 列表（如 `[2]` 或 `[0, 2, 6]`）；若需为陪练（如 `iron` 或 `native-*`）指定国家，在 `lineup` 对应席位设置 `"side": 0..9` 即可。

Agent 可复制模板（将其中 `contestant` 的 `path` 改为自己开发的 Bot 目录，如 `../../bots/my-bot`），运行无头（headless）自测：

```bash
# 1. 无矿柱版（plot）7 人混战自测
./runtime/bin/RaArena run \
  --mode headless --timing lockstep --allow-exe-bots \
  --config examples/ladder/sparring-plot-7p.json \
  --out runs/self-test-plot

# 2. 有矿柱版（YiKuaiDiOre.yrm）7 人混战自测
./runtime/bin/RaArena run \
  --mode headless --timing lockstep --allow-exe-bots \
  --config examples/ladder/sparring-plot-ore-7p.json \
  --out runs/self-test-plot-ore
```

> **提示**：
> - `--out` 必须是一个**尚不存在的新目录**。
> - 容器中 `runtime/sparring/iron` 为主办方预置的 Linux ELF 陪练，最终强度验收建议对抗该封装版 `iron` + `native-brutal`。

### 5.3 查看结果与调试（Trace / 回放校验）

1. **查看胜负与统计**：
   - `runs/<out>/results.jsonl`：每局的 `status`（`finished` / `timeout` / `forfeit`）、`winner`、`ordersByKind`、`seenBuildingTypes`、`seenUnitTypes`、`gameTimeSeconds` 等。
   - `runs/<out>/standings.json`：各参赛席位胜负平与弃权统计。
2. **开启单席决策追踪（Trace）**：
   调试自己开发的 Bot 时，可加上 `--trace own --trace-bot <你的bot名>`（正式提交前务必确保 `--trace none` 且不超 CPU 预算）：
   ```bash
   ./runtime/bin/RaArena run \
     --mode headless --timing lockstep --trace own --trace-bot my-bot --allow-exe-bots \
     --config examples/ladder/sparring-plot-7p.json --round 1 --out runs/debug-trace
   ```
   详见 [Bot Trace 指南](trace.md)。
3. **回放确定性校验**：
   ```bash
   ./target/release/ra-arena-vera verify --replay runs/self-test-plot/replays/round-1.json
   ```

---

## 6. Agent 行动轨迹、Token 与耗时统计及 GitHub 归档规范

为保证评测可复现与过程可审计，所有参赛 Agent 在开发、调试与自测过程中须保留完整的行动轨迹、**整个开发进程的 Token 使用量**以及**模型开发总耗时**，并随 Bot 源码一同提交至 GitHub：

1. **提交目录结构建议**：
   ```text
   bots/<agent-bot-name>/        # 参赛 Bot 源码（main.lua、bot.json 及子模块）
   submissions/<agent-bot-name>/
     ├── trajectory.jsonl        # Agent 完整行动轨迹（工具调用、思考/决策步骤、命令与输出摘要）
     ├── token-usage.json        # 全开发进程 Token 使用量与开发耗时统计（input/output/cache/subagent/total 及总耗时）
     ├── self-test-summary.md    # 自测战绩摘要（plot 与 plot-ore 7 人混战结果、已知局限）
     └── README.md               # 算法设计说明与核心策略概述
   ```
2. **轨迹、Token 与开发耗时记录要求**：
   - 保留开发全周期的对话/工具调用轨迹文件（如平台导出的 `transcript.jsonl` / `trajectory.jsonl`）。
   - 记录整个开发进程的 Token 消耗明细（`input_tokens`、`output_tokens`、`cached_tokens`、若启用子代理的 `subagent_tokens` 及总计 `total_tokens`），写入 `token-usage.json` 或在 `trajectory.jsonl` 中完整保留用量元数据。
   - **开发耗时记录**：模型开发结束后必须记录总开发耗时（如在 `token-usage.json` 中记录 `total_duration_seconds` 及各分段起止时间）。若中途因欠费/额度耗尽中断，**续跑时只发“继续”**，不得输入其他内容，并将**原时间与续跑时间的总和**作为最终开发耗时记录。
   - 建议使用清晰的 Git 提交记录关键迭代节点，禁止篡改裁判、修改 `third_party/vera20k` 或绕过沙箱限制。
3. **提交前自检清单**：
   - [ ] Bot 在 `plot`（无矿柱）和 `plot-ore`（有矿柱）7 人混战中均能完整开局运营并正常交战，无 `forfeit` / CPU 超限。
   - [ ] 已在 `--timing lockstep`（`botMs: 600`，无 `--no-cpu-limit`）下通过自测。
   - [ ] 完整 `trajectory`、全开发进程 Token 使用量、总开发耗时（含欠费续跑分段总和）与 Bot 源码已一并推送到 GitHub 存档仓库。
