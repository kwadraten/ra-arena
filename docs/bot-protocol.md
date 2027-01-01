# Bot 进程协议 v2

本协议位于 Arena 编排器与 bot 进程之间，不是 VERA 主机或 CnCNet 桥的内部协议。正式赛道使用 `kind: "cpp"`；非排名兼容对局可配置明确可信的外部程序：

```json
{
  "trustedBots": true,
  "bots": {
    "challenger": { "kind": "exe", "path": "../runtime/compatible/challenger.exe" },
    "practice": { "kind": "exe", "path": "../runtime/compatible/practice.exe", "args": [] }
  }
}
```

相对 `path` 以配置文件目录为基准；`args` 可省略，由 Arena 直接传给进程，不经 shell。**只允许执行可信的程序**：使用可信配置里的 `trustedBots: true`，或 `run --allow-exe-bots`。原生程序与 Arena 同账号运行，可访问该账号能访问的文件、环境和网络；协议及计时限制不构成沙箱。不要把源码路径、源码或秘密放进 `args`；它们在系统进程列表里可见。

C++ 提交的正式赛道是 `kind: "cpp"`，`path` 指向预构建 staging 目录（含 `bot.json`、`build.json` 回执与 `bot` ELF，Windows 本地开发为 `bot.exe`），构建、门控和复测要求见 [C++ 提交规范](cpp-submission.md) 与 [C++ Linux 部署](cpp-linux-deployment.md)。`cpp` 与 `exe` 同为外部进程：源码不复制进输出、错误只报类别；`cpp` 不接受 `args`，`trustedBots`/`--allow-exe-bots` 与 `cpp` 无关，排名对局要求显式 `--ranked-cpp` 与 `--trace none`。非隐藏的 `cpp` 席位可以作为 trace 目标记录 `act.log`。

## 握手与帧格式

[arena.toml](../examples/cpp-sdk/arena.toml) 是 C++ v2 的机器可读定义。查 `messages` 了解状态转换、帧界限、允许的字段与错误归类。使用[单头文件 SDK](../examples/cpp-sdk/README.md) 时，`ra_arena::run` 处理 BOOT、ready、观测和 act。标准输出只写协议，初始化完成和每次决策后都要刷新。进程正常读到 EOF 时可以退出。

`ready.extensions` 按席协商。用逗号分隔，按 `placeable-v1`、`command-events-v1`、`identity-v1` 的顺序请求任意子集，不加空格。C++ SDK 省略选项时请求 `identity-v1`，`Options::all(cache)` 请求全部三项。Wasm worker 请求前两项。只有支持对应扩展的主机才会发送补充地格或命令处理事件。缺少扩展时仍能使用原放置候选和提交回执。包含补充地格的观测使用 JSON。

从本步候选选择 ID，通过 `ra_arena::request` 创建请求，或使用 [find_placeable](../examples/cpp-sdk/README.md#可放置地格与命令事件) 返回的本步非空放置 ID。空向量表示等待。批量下令前用 `actions.batch` 检查通道冲突，不能混用单个 ID 和数组。日志可通过 `act.log` 提交，计入回复大小，记录范围见 [trace](trace.md)。

## 二进制地形位图

在 SDK 选项中启用 `binary_grid` 可接收 GRID1。地形样本缺失可能由采样上限造成。双参数回调额外提供 `TerrainGrid`。地形位图、标志和字符串限制见定义的 `grid` 部分。

### 完整二进制观测

Wasm 的本席属性、筛选条件和原生引擎差异见[观测接口对照](wasm-observations.md)。

启用 `binary_unit_state` 可协商 VIEW6，仅在 `units` 的每条记录末尾追加舱位占用、任务、移动、目的地、弹药、补弹状态和乘员别名。可选布尔值用单字节 0、1、2 表示假、真、缺省。启用 `binary_visuals` 可协商 VIEW5，在本席计时器之后、地形之前依次编码公开敌方计时器和可见投射体。旧版 VIEW 无法承载非空新字段时回退 JSON。启用 `binary_superweapon_timers` 可协商 VIEW4，SDK 同时接受先前版本和普通 JSON。各版本顺序、缺省值和回退条件见 `view`。本席启用 `--trace own`、设置 `RA_ARENA_NO_BINARY_GRID=1` 或编码无法承载观测时会收到完整 JSON。二进制观测后没有额外的分隔符，按帧头给出的长度读完后继续读下一帧。

## 观测 `BotView`

按 `observation.types.BotView.fields` 查找公开字段，递归查看相应记录。未知观测字段可忽略。可选字段缺省与空数组可能有不同含义，例如 `exploredTerrain` 为空数组时仍允许单位请求向未探索地格行军。实际路径由引擎判定。

己方 `uN` 在同局同席同一对象存续期间可跨步记忆，不复用给另一个对象。动作 ID、目标和执行者仍须通过当步校验。失去视野后，外部目标再次出现时重新分配别名。盟友只读，倒计时不能授权发射。详见 [Bot 开发手册](bot-api.md) 和 [合成观测](../tests/protocol/view4.json)。

### 本席身份扩展

`ready.extensions` 包含 `identity-v1` 时，支持的主机提供 `identityEvents`、`productionJobs` 和己方建筑的 `passengers`。无需启用二进制。仅指定 `observationFormat` 不会开启数据扩展。旧主机或观测降级可能缺项，按未知处理。

`view-v7` 在 VIEW6 基础上为 `buildings` 追加与 `units` 相同的可选状态列，在地形前按顺序追加两张表。字段顺序见 [VIEW 布局](../protocol/transport/view.toml)。携带回执、作战扩展等仅 JSON 字段时仍回退 JSON。VIEW1–6 布局保持不变。参见 [JSON 样例](../tests/protocol/view7.json) 和 [开发手册](bot-api.md#本席身份与生产实例)。

## 计时、限制和弃权

- **启动**使用独立的 10 秒墙钟预算，覆盖加载并验证构建产物或计算可执行文件指纹、创建进程和等待 `ready`。启动窗口中的装载和握手不扣每步 CPU 银行。Wasm 的初始化和场景开始回调在首份观测送达后执行，计入首步。
- **统一预算** 正式赛、天梯和默认陪练对局每 16 帧决策一次。每个外部席位常规额度为每步 800 ms CPU，每局另有 30 秒储备。单步超过 4000 ms CPU 或累计超额达到 30 秒即判负。VERA20K 内置 AI 由引擎执行，不占外部席位的 CPU 预算。
- **储备** 每步只扣超过常规额度的部分。一次 1100 ms 的应答消耗 300 ms 储备。一次 4000 ms 的应答消耗 3200 ms，整局最多允许 9 次这样的应答。未用完的常规额度不结转，储备不回充、不跨席位或对局共享。
- **整局墙钟** [全局上限](matches.md#时间与记录)同时计入引擎推进和全部外部席位的合法计算时间。因该上限提前中断的对局标记为 `match_wall`，不计排名。
- **CPU** 在握手完成、应答时及等待期间采样 bot 进程 CPU 时间。Windows 的进程周期数只用于诊断。预算包括进程的解析、策略与序列化（包括日志）。所有外部席位以握手完成或上次应答时的进程 CPU 为基线，两次请求之间的计算计入下一步。若已测得 CPU 超限，即使同一步收到错误回复也按 `cpu_limit` 裁定。未触发 CPU 限制时保留原错误。`--no-cpu-limit` 关闭 CPU 裁定并使比赛不计排名。
- **锁步墙钟** 默认软墙钟 8000 ms、首步 16000 ms、硬墙钟 32000 ms。合法回复 CPU 合规但超过软墙钟时仍提交，裁判记录 `platform_stall`。超出整轮停顿容许次数或触及硬墙钟的 CPU 合规轮次判无效，独立于 bot 故障。非排名实验可通过 `--bot-wall-ms`、`--bot-first-wall-ms`、`--bot-hard-wall-ms` 和 `--max-platform-stalls` 配置。
- **非排名实验** 可用配置 `botMs` 或 `--bot-cpu-ms` 改常规额度，`--bot-cpu-bank` 设置整局储备秒数，传 0 可关闭。使用其他常规额度或即时模式时默认没有储备，旧实验显式设置的储备沿用原语义。锁步标准额度启用储备时仍有 4000 ms 单步上限。正式赛与天梯要求完整默认时钟和每席 256 MiB 的 `workerMemoryMb`。旧配置请移除自定义计时和内存设置。天梯在开局前核对配置，计分前再核对裁判清单。非排名对练仍可调整内存。
- **即时期限** 为 VERA 的 `intervalFrames × 22 ms`。逾期为 `WAIT`，丢弃晚到回复或故障，忙时不给进程积压观测。CnCNet 不应用 VERA 即时决策期限。
- **进程**：Linux x64 的 `cpp` 席位默认采用每席 **cgroups 轻量隔离**（`cpp-cgroup`），限制 1 个活跃进程（`pids.max=1`）、默认每进程 256 MiB 内存上限（`memory.max`，`workerMemoryMb` 可配，禁用 swap 逃逸）、`RLIMIT_CORE=0` / `RLIMIT_STACK=8 MiB` / `RLIMIT_FSIZE=0`、只读席位目录、可选空网络命名空间并在结束时整组清理（验收清单见 [C++ Linux 部署](cpp-linux-deployment.md)）；无 cgroups v2 写权限的受限 Linux 本机自测可显式加 `--allow-unsandboxed-cpp`（无沙箱）。Windows 保留 AppContainer+Job 用于本地开发或历史兼容（见 [Windows 部署规范（历史）](cpp-windows-deployment.md)）；任意原生程序可以在启动握手前执行，单独的 Job/计时不构成完整沙箱；macOS 不设等效 OS 内存/进程配额。Arena 为照此设置工作的 .NET 程序传入 `DOTNET_GCHeapHardLimit`（配置内存的一半），不是原生进程内存上限。

错误类别见[公开定义](../examples/cpp-sdk/arena.toml)的 `messages.categories`。遇到回复错误，先核对 `messages.act.protocol_error` 与 `messages.act.refused`。前者用于检查字段组合、数组和日志格式，后者对应可恢复的逐条拒绝，检查下一次观测的 [orderResults](bot-api.md#指令回执)。回复超过字节上限、进程退出、报错消息和超时仍按原有故障类别处理。进程故障和超时请结合裁判记录排查。

### 公开规则的增量与恢复

协商 `match-info-v1` 后，显式模式在首步发送本席完整的 `matchInfo`。`matchInfo.map` 公开 `name`（地图文件名或逻辑名，不含路径）、`width`、`height`、`coordinates` 和 `theater`。无变化的决策可以省略它。增量的 `baseRevision` 必须等于已缓存版本，`revision` 必须比它大 1。新类型按代码追加，房间选项、前置满足列表和目标以该次更新为准。`effectiveFrame` 等于本次观测帧。

实时模式下，前次决策仍在执行时会跳过发送。若跳过期间有更新，恢复发送时会给出没有 `baseRevision` 的完整快照，包含截至当前帧该席已获知的全部公开类型。完整快照可跨过版本号，接收方应替换旧缓存。遇到缺少对应基线的增量仍应拒绝。换局时清空缓存。

### 带公开规则的分块观测

需要分块的客户端在 ready 中选择 `match-info-chunks-v1`。它包含 `match-info-v1` 的全部语义。分块格式和限制见 [messages.toml](../protocol/messages.toml) 的 `observation_chunks`。原有客户端继续使用原格式。只有携带 `matchInfo` 且超过单块大小的 JSON 观测才分块。其余决策仍可使用原有 JSON 或协商过的二进制格式。

先将完整观测编码为无换行符的紧凑 UTF-8 JSON。头行声明正文总字节数、块数和正文 SHA-256 小写十六进制摘要。每个块行先写标记、从 0 连续递增的十进制序号和一个空格，然后写原始字节及 LF。字段间用单个 ASCII 空格，整数无前导零。最后一块可以短于前面的块。切分位置可能位于多字节字符内部。接收端应先检查长度和顺序，验证摘要，再解析一次 JSON。

每次决策只有一个请求和一份答复。所有块共用同一次 CPU 和墙钟预算，首步包含重组、校验和模块初始化。有效正文上限沿用普通 JSON 观测上限。裁判生成的观测超限时，在写入管道前终止该局。格式错误时 SDK 不调用策略，不能将部分数据解释为规则禁用。轨迹保留重组后的 JSON 与正文字节数，分块时附加 `observationParts`。

## 地形扩展

`siteFlags`、`deckZone`、`terrainStatus` 和 `obstacles` 使用 JSON。启用 GRID1 或 VIEW 的席位也能自动回退，接收时不要假设编码固定。地形增量由裁判逐席重建，bot 收到的是本步快照。字段缺省和降级含义见[地形扩展](bot-api.md#建造条件与地图覆盖)。
