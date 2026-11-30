# Bot Trace：看候选、复跑决策、定位回放

Trace 是给自己调试 bot 的逐步记录，VERA 和 CnCNet 都支持。正常运行默认 `trace: "own"`，只记每轮**一个**非隐藏 Lua 席位；不指定名称时取 P1。循环赛换边时建议明确指定 `traceBot: "iron"` 或 `--trace-bot iron`，这样 Iron 在 P2 也会被记录；没有 Iron 的轮次不记录。若要练习对一个不公开的 bot，把它标为 `hidden: true`，并显式指定自己的名称。CLI 的 `--trace own|none` 覆盖配置；正式评测建议用 `--trace none`，避免额外 I/O 或调试日志消耗真实 CPU/墙钟额度。

**不记录对手视角、回复或日志。** 本席 `observation.enemies` 仍包括 bot 按迷雾规则本来就能看见的对象。隐藏 Lua、任何 `kind: "exe"`（含 `seal` 陪练）及引擎内置 AI 都没有 trace；选中这些席位也**不会**回退去记录另一席。回放／观战器用于分析对手行为，其可见信息范围与 trace 不同。trace 不是访问权限机制；若分发练习材料，请只给作者本席 trace，按评测规则单独处理回放和裁判目录。

在支持席位名册的 VERA 版本上，`observation.players` 和可见对象的 `owner` 与 bot 收到的内容相同。Iron 的 `mission` 日志标记集结、投入、撤回和目标建筑清除，可用于区分交付延迟和战斗停滞。

## 文件格式 v1

`--out runs/debug` 下的 `trace/round-N/p1-iron.jsonl`（P2 则为 `p2-iron.jsonl`）是无 BOM 的 UTF-8 JSON Lines；当前不压缩，也不按大小丢弃观测。长局可能较大，关注磁盘空间。`manifest.json` 记录有效的 `trace` 和 `traceBot`；`results.jsonl` 每轮的 `traceFiles` 是相对输出根目录的路径数组（没有记录或写入失败时为空）。磁盘写入错误不判 bot 弃权，异常停止也可能留下没有结尾的文件。

1. `type: "header"`：`traceVersion`、轮次、席位、引擎、地图名、种子、bot 名称／类型／SHA-256（有时有显示名、版本）、bot 和引擎观测协议版本、计时及内存配置、`maxOrdersPerStep`、VERA 回放相对路径。启动失败时可能没有协议版本或指纹。
2. `type: "step"`：`step` 是从 0 开始的决策编号（即 `observation.tick`，实时模式可能跳号）；`frame` 是本席观测的引擎帧。`observation` 原样嵌入发送给 bot 的 JSON 字节，只省略管道末尾 LF。`reply` 是单个 id／请求字符串、数组，或无有效格式回复时的 `null`。`outcomes` 每项包含本席指令 `id`、能从本席观测解析的 `kind`/`type`、`status` 和可选安全类别 `reason`。`wallMs`、`cpuMs` 是协调器采样（不含 trace 写盘），`instructions` 是 Lua 指令 hook 以 100 条为粒度的估计；无法测量时字段省略。`log` 为本步日志，`logTruncated` 表示丢弃部分内容。`fault` 是本席故障类别。`late` 表示错过即时决策期限；`incomplete` 表示对局先结束，协调器没有拿到最后一次回复。没发送观测的忙步不写行。P9 的观测计数包括 `observationBytes`（不含 LF）、`units`、`buildings`、`contacts`、`terrainCells`、`actions`。首步另记 `startupMs`（拉起进程至 ready）。
3. `type: "result"`：状态、赢家、本席结果（`win`、`loss`、`draw` 或状态值）、最后可用帧及裁判的决策轮数。不复制任何一方的裁判诊断文字、引擎日志或对手观测。

`admitted` 是 VERA 模拟入队／收录回放，不保证之后指令应用成功；`executed` 是 CnCNet 桥确认已经分派给原生引擎，不保证产生移动、伤害等效果。`rejected` 是 bot 回复或主机校验拒绝。`invalidated` 是未被引擎接收／分派、决策过期或因本轮结束而没提交。`unknown` 表示缺少回执，例如旧版 VERA 主机只确认收到批次；CnCNet 如果未能读到本席桥的分派记录，也不把 ACK 猜作成功。原因只有通用类别（如 `engine_validation`、`not_admitted`、`native_not_dispatched`）；不会输出隐藏目标状态或实体内部编号。

YR v6 每批最多 128 条，原生桥可跨帧处理，直到整个信箱被消费才发布末条序号的 ACK。收到 ACK 后，编排器按条目序号收集本席最终回执，保持原回复顺序：实际插入 `OutList` 是 `executed`，校验拒绝是 `rejected`，重试用尽是 `invalidated`（`native_retry_limit`）。暂缓分派不是最终状态，只保留在裁判私有桥日志；无最终记录不推断成功。序号、原始日志和引擎 ID 不进入 bot trace。

`api.log(...)` 和 `print(...)` 用制表符连接参数。不执行 `__tostring`，复合值仅显示类型。只在 trace 所选公开 Lua 的 `decide` 期间保存；启动输出、隐藏／可执行陪练输出、stderr 都丢弃。每步 4 KiB、每局 1 MiB（UTF-8，按每行另算一个字节）；截断不割断字符，不抛错且不给脚本回执。日志不参与模拟和决策比较，但格式化与传输仍有开销，紧贴时限的实时运行可能受影响。

P9 的计时字段使用毫秒。`serializeMs` 是协调器生成观测 JSON，`transferMs` 从协调器开始写观测到 worker 收完一行，`jsonMs` 是 worker 的 UTF-8 验证与反序列化，`materializeMs` 是观测索引和 Lua 观测表构建，`luaMs` 是扣除该构建时间的 Lua 调用及返回值检查，`replyMs` 从 worker 开始生成回复到协调器读完。传输、回复及 Lua 墙钟都包含各阶段内的进程调度等待。阶段时间与总墙钟之差包含协调器验证、计时和未单列的开销。

`gen0`、`gen1`、`gen2`、`gcPauseMs`、`jitMs`、`jitMethods`、`jitIlBytes`、`allocatedBytes` 是收完观测至生成回复前的计数差。`heapBytes` 为最近一次 GC 后报告的堆大小。`cpuCycles` 是 Windows 进程周期数差值，随硬件变化。`timingEvent` 为 `platform_stall` 或 `hard_platform_stall` 时，该步分别超过软墙钟或碰到硬墙钟。结果末行记录本席的 `platformStalls`，无效轮次附 `timingFault`。header 的 `luaWorker` 是该席实际使用的 worker。

## CLI

```powershell
$arena = '.\dotnet\Arena\bin\Release\net8.0\RaArena.exe'
& $arena run --config examples/iron-vs-brutal.json --round 1 --out runs/debug --trace own --trace-bot iron
$trace = 'runs/debug/trace/round-1/p1-iron.jsonl'
& $arena trace summary runs/debug
& $arena trace summary $trace --json
& $arena trace show $trace --step 20 --context 2
& $arena trace show $trace --step 20 --full
& $arena trace query $trace --kind produce --offered
& $arena trace query $trace --kind produce --type GAAIRC --offered
& $arena trace query $trace --kind produce --chosen --from 10 --to 80
& $arena trace query $trace --kind produce --rejected
& $arena trace rerun $trace --bot sparring/iron --diff
& $arena trace frame $trace --step 20
```

- **summary**：文件或目录，按 bot/轮次列出步数、结果、资金和发电／耗电系列统计、各指令种类的接收／拒绝比例、原因计数、墙钟／CPU／指令的 p50/p95/p99（最近秩）和日志统计。接收含 `admitted`/`executed`，拒绝含 `rejected`/`invalidated`，分母含未知结果。以 `error` 开头的日志（忽略大小写和前导空白）计为错误；决策故障另计。`--json` 输出结构化数组，含系列起点和末值。
- **show**：默认只显示观测摘要，以及回复、回执、计时与日志。`--full`（也可用 `--json`）包含完整观测；`--context K` 查看前后 K 个决策编号。
- **query**：逐行列出匹配步骤，最后列出出现过的型号；`--offered`（默认）查枚举候选，`--chosen` 查回复选择（含可解析的参数化请求），`--rejected` 查拒绝或失效的指令。`--kind` 和 `--type` 精确区分大小写，上下界包含端点。
- **rerun**：`--bot` 接受 `.lua`、多文件目录、内联 bot 配置对象或独立 JSON 配置对象文件（文件内路径相对其目录）；可信 `exe` 额外要求 `--allow-exe-bots`。由 Arena 进程直接拉起正常 `BotSession`，维持 Windows 的单活跃进程 Job 约束，不在 Lua worker 内嵌套启动进程。使用 trace 的原始观测字节、内存和 CPU／墙钟预算，不尝试重现即时调度期限；同协议版本才能精确保留输入。可显式指定 `--lua-worker aot|jit` 比较两种 worker。比较有序指令（单条与单元素数组等价，空数组与 `wait` 等价）或故障类别。`--diff` 列出差异；返回码 0 表示全部一致，2 表示检测到差异，1 表示出错或未比较完。**这是开环对比**：后续观测仍来自旧版策略的真实对局，不会因为新版采取不同动作而更新；没有运行引擎，也不能据此验证战果。
- **frame**：仅 VERA，需要已封口的 `replays/round-N.json`。返回帧号并打印可执行的 [viewer 控制模式](vera-viewer.md#脚本控制与离屏渲染p2b) 命令（从项目根目录运行，设置 `RA2_DIR` 并构建 viewer），定位到本席视角后渲染 PNG。观测帧 `F` 对应回放 `seek F`，是做出决策前的画面；正常锁步时 `F = step × intervalFrames`，本步提交的命令调度到 `F+1`，不应把它加到观察帧上。
