# RA Arena 标准评测与自测指南

## 1. 目标与控制变量

以《红色警戒2：尤里的复仇》真实即时战略对抗评估参赛 Agent 的算法设计和工程实现。同一轮所有 Agent 使用同一份完整的[参赛提示词](../examples/ladder/AGENT_PROMPT.md)。启动者必须按本轮评测计划将全部特殊要求填入模板的 `{ADDITIONAL_CONDITIONS}`，核对国家选择、`sides` 声明和子代理规则后再启动。不得留空或直接发送未替换的模板。开发过程不限 Token、不限时间；正式对局的运行预算一致。因额度中断而恢复时，仅向选手发送「继续」。不接触隐藏评测材料。

正式提交只收 C++20 源码（含本地 C++ 头文件、可选的源码内嵌权重和 `bot.json`），见[参赛规范](cpp-submission.md)。正式复测使用 Linux x64 上的 VERA 无头裁判与 cgroups 轻量隔离（见[Linux 部署规范](cpp-linux-deployment.md)）；本地开发自测与 Windows 兼容对局均不计排名。

## 2. 长期天梯地图与出生点

长期天梯采用 1v1，八张图中标准对战和海战各四张。四张公开自测图也参加正式比赛，另有两张标准图和两张海战图仅用于隐藏评测。自测与正式对局都必须使用同一条对角线的两端。

| 自测命令中的地图名 | 地图 | 文件 | 天梯模式 | 合法点位（可互换） |
| --- | --- | --- | --- | --- |
| `ice` | 冰天雪地 | `XMP32S8.MAP` | `yr:battle` | 0↔6、1↔3 |
| `egypt` | 埃及之旅 | `TOUROFEGYPT.MAP` | `yr:battle` | 1↔4 |
| `tsunami` | 海啸 | `XTsunami.MAP` | `yr:navalwar` | 0↔2、1↔3 |
| `depth` | 深水炸弹 | `XMP10S4.MAP` | `yr:navalwar` | 0↔2、1↔3 |

[公开配置](../examples/ladder/maps.json)由天梯调度和自测脚本共用。正式对局在合法点位对中等概率抽取，再随机分配两端。隐藏图使用各图唯一的一对出生点。换边时保持同一条对角线。天梯固定 10,000 初始资金、无初始部队、开超武、无箱子、允许基地重新部署，上限 60,000 帧。

从仓库根目录执行，按 bot 声明调整国家。省略 `--waypoints` 时用表中第一组，`--swap` 只交换出生点。直接生成裁判 JSON 时请用地图文件名和对应的 `gameMode`，显式设置两席 `lineup[].waypoint`。

```bash
python3 tools/scrimmage.py ice native-brutal --side 8 --waypoints 1 3
python3 tools/scrimmage.py egypt native-medium --side 8
python3 tools/scrimmage.py tsunami native-brutal --side 8 --swap
python3 tools/scrimmage.py depth native-brutal --side 8 --waypoints 0 2
```

### 第一赛季历史配置

以下四图及随机开局参数仅适用于第一赛季。

评测服务器采用 **1v1 循环赛制**（Round-Robin）：优先安排两两交手次数最少的参赛 bot 对决，每场随机分配先/后手出生点，并从以下 4 张正版零售地图中随机抽取一张：

| 别名 | 地图名 | 地图文件 | 正式 1v1 出生点 | 默认集结点 |
| --- | --- | --- | --- | --- |
| `ice` | 冰天雪地（宝石冰天） | `XMP32S8.MAP` | `0 ↔ 6` 或 `1 ↔ 3`，等概率抽取 | `[100, 100]` |
| `hail-mary` | 万福玛利亚 | `XHAILMARY.MAP` | `0` `(79,109)`、`1` `(89,61)` | `[84, 85]` |
| `egypt` | 埃及之旅 | `TOUROFEGYPT.MAP` | `1` `(41,91)`、`4` `(91,41)` | `[66, 66]` |
| `dune` | 沙丘一角 | `PCOFDUNE.MAP` | `0` `(56,81)`、`1` `(82,54)` | `[69, 68]` |

冰天雪地每组对局随机分配对角线两端。换边局共用同一条对角线并交换双方位置，重试保留原点位。正式评测必须显式指定点位，计分前逐席核对裁判结果。手动自测的[地图默认值](matches.md)保持不变。

单局 1v1 规则参数如下（除特别注明外，每场随机项均独立抽取并记入对局记录）：

| 参数 | 标准 |
| --- | --- |
| 席位 | 1v1 双人对抗，无队伍（`team: null`），出生点随机分配 |
| 模式 | `rules: "full"`（基地车开局） |
| 视野 | `fogOfWar: false`，已探索区域不重新起雾，未探索区域保留黑幕 |
| 快速游戏 | **默认开启**（`shortGame: true`，建筑全部被毁即判负） |
| 基地重新部署 | **允许**（`mcvRedeploy: true`） |
| 盟友基地旁建设 | **允许**（`buildOffAlly: true`，VERA 默认开启，1v1 无队友） |
| 超级武器 | **随机**（`superweapons` 在 `false` / `true` 之间随机抽取） |
| 初始部队数 | **随机**（`unitCount` 在 `0` / `10` 两档之间随机抽取） |
| 初始资金 | **随机**（`startingCredits` 在 `5000` / `10000` / `20000` 三档之间随机抽取） |
| 决策 | 每 16 逻辑帧一次（45 Hz 下约 0.356 秒）；锁步，每席每步 800 ms CPU，每席整局 30 秒超额储备，单步最多 4000 ms CPU，禁止 `--no-cpu-limit` |
| 内存 | 正式赛和天梯每个外部席位固定 256 MiB，默认陪练配置相同。仅用 CPU |
| 单局帧上限 | 首轮 94,500 帧（`maxGameMinutes: 35`）。从第二轮起 108,000 帧（`maxGameMinutes: 40`），相当于联机 6 速以每秒 60 逻辑帧运行现实 30 分钟 |
| 追踪 | 正式关闭 trace；自测可记录自己的一个席位 |

## 3. 统一 Elo（将 1v1 视为两人混战）

第一赛季正式对局与长期榜单采用统一的多人 Elo 计分公式（初始分 $1500$，$K=32$），将 1v1 自然视为 $N=2$ 的两人混战；其他赛季的计分方式以各自赛季规定为准：

$$R_i' = R_i + \frac{K}{N-1}\sum_{j\ne i}(S_{ij}-E_{ij})$$

其中：

- $N$：本场参赛人数（1v1 为 $2$，多人混战为当局席位数）。
- $K$：积分更新系数（默认 $K=32$）。
- $S_{ij}$：将多人混战视为每名选手相互之间两两进行 1v1 战斗后的实际胜负。胜出、生存排名严格更高（活到更后面），或对方弃权而自己正常时 $S_{ij}=1$、$S_{ji}=0$；同帧出局或超时仍同场存活的选手之间记平（$S_{ij}=0.5$）。同局各对使用同一赛前快照，无效局不计分。
- $E_{ij} = \dfrac{1}{1+10^{(R_j-R_i)/400}}$：根据赛前 Elo 计算的两两预期胜率。

当 $N=2$ 时，公式自然退化为标准 1v1 Elo；当 $N=7$ 时，则为经过归一化的多人 Elo。假设所有参赛者实力相同（初始同分）且取 $K=32$：

| 名次 | 1v1 Elo 变化 | 7 人混战 Elo 变化 |
| --- | --- | --- |
| 第 1 名 | +16 | +16 |
| 第 2 名 | −16 | +10.67 |
| 第 3 名 | — | +5.33 |
| 第 4 名 | — | 0 |
| 第 5 名 | — | −5.33 |
| 第 6 名 | — | −10.67 |
| 第 7 名 | — | −16 |

## 4. 四图自测与陪练基准

1. 从[最小参赛模板](../examples/ladder/minimal-cpp-bot/)启动，在 `bots/ladder/<名>/` 维护你的源码；先读[进程协议](bot-protocol.md)。
2. 按[参赛规范](cpp-submission.md)使用 C++20 工具链在开发环境编译到暂存目录。`bot.json` 的 `sides` 声明适用国家；配置未指定 `lineup[].side` 时，裁判使用该声明。
3. **1v1 陪练基准**为 VERA20K 0.5.0 内置 medium AI（`native-medium`）、brutal AI（`native-brutal`）、Vera AI（`native-vera`，或以 `nativeAiDifficulty: "vera"` 启动），以及主办方提供的 Buro、NexGen、Vanguard 陪练（见 [Buro 说明](../sparring/rust/buro/README.md)、[NexGen 说明](../sparring/rust/nexgen/README.md)、[Vanguard 说明](../sparring/rust/vanguard/README.md)）。注意经济差异：三个 native AI 均有 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%）；Buro、NexGen、Vanguard 没有经济加成。按第 2 节的天梯模式和对角点位逐图自测，手动指定 `--out` 时每局用新目录。
   - 本地开发调试阶段，也可自行配置其他内置 AI（如 `native-easy`）进行对练；可选的 [native-vera](../engines/vera/adaptive/README.md) 允许非对称战术训练，只用于开发，不参与排名。
4. 在 `results.jsonl` 查看弃权、动作和产出，在 `standings.json` 查看结果。可用 `--trace own --trace-bot contestant` 看本席候选及回复；对战内置 AI、Buro、NexGen、Vanguard 或其他选手提供的可信二进制时，公开非排名自测可在 `RaArena run` 加 `--review`，赛后查询[全图快照、指令和统计](agent-review.md)。公开自测回放可用 `ra-arena-vera verify --replay FILE` 验证。正式复测前，四图应能正常开局运营、交战且无 CPU 超限或协议弃权。
5. 完成后保存源码、必要的 `bot.json`、可选 `README.md` / `self-test-summary.md`。在最后一条回复的末行单独写「提交」或 `submission` 后结束会话。尚未完成时继续开发和自测。不要把构建产物、权重数据文件、日志、会话、回放、账号或凭据留在提交目录中。
