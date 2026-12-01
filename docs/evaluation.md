# RA Arena 标准评测与自测指南

## 1. 目标与控制变量

以《红色警戒2：尤里的复仇》真实即时战略对抗评估参赛 Agent 的算法设计和工程实现。所有 Agent 使用同一份[参赛提示词](../examples/ladder/AGENT_PROMPT.md)。开发过程不限 Token、不限时间；正式对局的运行预算一致。因额度中断而恢复时，仅向选手发送「继续」。不接触隐藏评测材料。

正式提交只收 C++20 源码（含本地 C++ 头文件、可选的源码内嵌权重和 `bot.json`），见[参赛规范](cpp-submission.md)。正式复测使用 Windows x64 上的 VERA 无头裁判；Linux 功能自测不计排名。本地兼容对局不计排名。

## 2. 两张地图、七人混战

| 参数 | 标准 |
| --- | --- |
| 地图 | 《每人一小块地》无矿柱版 `plot` 与有矿柱版 `plot-ore`，两图场次均衡 |
| 席位 | 7 人混战（FFA），无队伍 (`team: null`)，出生点和种子轮换 |
| 模式 | `rules: "full"`，基地车开局，`unitCount: 0`，`startingCredits: 10000`，`superweapons: false` |
| 决策 | 每 16 逻辑帧一次（45 Hz 下约 0.356 秒）；锁步，每步 `botMs: 600`，禁止 `--no-cpu-limit` |
| 内存 | 默认每席 256 MiB；运行仅用 CPU |
| 时长 | `maxGameMinutes: 35` |
| 追踪 | 正式关闭 trace；自测可记录自己的一个席位 |

两个版本均有 8 个出生点（Waypoint `0`–`7`），每场只使用其中 7 个，默认集结点 `[52, 52]`。无矿柱版对应 `YiKuaiDi.yrm`（SHA-256 `e5b375fd96078566ca689e3327f6419cbe2968637447531ee3089320803f4821`），有矿柱版对应 `YiKuaiDiOre.yrm`。使用分发的地图，不自行替换成同名地图。

## 3. 综合 Elo（50% 两两混合 + 50% Bradley–Terry）

$$R_i^{\text{Final}} = 0.5 R_i^{\text{Pairwise}} + 0.5 R_i^{\text{BT}}$$

一场有 $\binom{7}{2}=21$ 组无序两两对局。胜出、生存排名严格更高，或对方弃权而自己正常时，得分为 1，对方为 0；双方同为非胜出方、同帧出局或超时和局时按规则记平。同局各对使用同一赛前快照，无效局不计分。

- **两两混合 Elo**：初始 1500，$K=32$，每对用 $K/(7-1)=32/6$。期望分 $E_{ij}=1/(1+10^{(R_j-R_i)/400})$，单局增量 $\sum_{j\ne i}(32/6)(S_{ij}-E_{ij})$。
- **Bradley–Terry**：用全部有效对局的两两得分矩阵估计强度 $\gamma$，$P(i\succ j)=\gamma_i/(\gamma_i+\gamma_j)$。最大似然采用 MM 迭代及弱对称先验。分值转换为 $400\log_{10}\gamma_i$，将参赛池均值对齐到 1500。

## 4. 双图自测

1. 从[最小参赛模板](../examples/ladder/minimal-cpp-bot/)启动，在 `bots/<名>/` 维护你的源码；先读[进程协议](bot-protocol.md)。
2. 按[参赛规范](cpp-submission.md)使用 C++20 工具链在开发环境编译到暂存目录。`bot.json` 的 `sides` 声明适用国家；配置未指定 `lineup[].side` 时，裁判使用该声明。
3. 用[无矿柱模板](../examples/ladder/sparring-cpp-plot-7p.json)和[有矿柱模板](../examples/ladder/sparring-cpp-plot-ore-7p.json)测试。两者使用公开 `native-easy`、`native-medium`、`native-brutal`；`--out` 必须是新目录。
4. 在 `results.jsonl` 查看弃权、动作和产出，在 `standings.json` 查看结果。可用 `--trace own --trace-bot contestant` 看本席候选及回复；公开自测回放可用 `ra-arena-vera verify --replay FILE` 验证。正式复测前，两图应能正常开局运营、交战且无 CPU 超限或协议弃权。
5. 完成后保存源码、必要的 `bot.json`、可选 `README.md` / `self-test-summary.md`，然后自行结束会话。不要把构建产物、权重数据文件、日志、会话、回放、账号或凭据留在提交目录中。
