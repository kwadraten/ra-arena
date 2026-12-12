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

C++ 提交的正式赛道是 `kind: "cpp"`，`path` 指向预构建 staging 目录（含 `bot.json`、`build.json` 回执与 `bot.exe`），构建、门控和复测要求见 [C++ 提交规范](cpp-submission.md) 与 [C++ Windows 部署](cpp-windows-deployment.md)。`cpp` 与 `exe` 同为外部进程：源码不复制进输出、错误只报类别；`cpp` 不接受 `args`，`trustedBots`/`--allow-exe-bots` 与 `cpp` 无关，排名对局要求显式 `--ranked-cpp` 与 `--trace none`。非隐藏的 `cpp` 席位可以作为 trace 目标记录 `act.log`。

## 握手与帧格式

1. 每席每场启动一个新进程，重定向标准输入、输出、错误。进程等待 stdin 的 `BOOT\n` 再加载策略或开始计算（Windows 此前会设置 Job）。
2. bot 立即（完成初始化后）向 stdout 写入并刷新 `{"type":"ready","protocolVersion":2}\n`。协议版本是必填整数，当前 `cpp` 和 `exe` 均须声明 `2`。可选 `name`（`[A-Za-z0-9_-]{1,32}`）及 `version`（1–64 个 UTF-16 代码单元，无控制字符）进入 manifest；配置的 `version` 优先。
3. Arena 发送一行 JSON `BotView`，bot 回复并刷新一行 `{"type":"act","tick":12,"actionId":"a12_3"}\n`。`tick` 必须等于本次输入；`actionId` 是当步 `actions` 列表中的一个 id（区分大小写，长度 1–64），`"wait"` 表示不下令。候选不是执行回执；提交的动作仍可能被引擎拒绝。每个进程至多有一个尚未应答的观测。
4. 初始化失败或不能继续决策时，回一行 `{"type":"error","category":"runtime_error"}\n`，随后以非零值退出。`category` 可省略（默认 `runtime_error`），`message` 是可选诊断字符串。除此以外不要附带字段。Arena 只报告类别，不输出诊断、行号、stderr。stdin 正常 EOF 可直接退出（建议退出码 0）；对局结束时 Arena 也可能直接终止工作进程。

使用无 BOM 的 UTF-8、LF 换行（接收侧也接受 CRLF）。单条观测最多 **1 MiB**，握手回复最多 **4096 字节**、决策回复最多 **16 KiB**（不含 LF，CR 如有计入）；回复必须以换行结束。stdout 不得写调试日志、空行或未经请求的消息；stderr 会被流式丢弃。回复字段与类型按上文约定，未知字段或版本不匹配会判协议错误；观测可能增加字段或动作种类，bot 应忽略不认识的内容。读入 JSON 的整数，不要按数字字符串处理。

v2 可用 `{"type":"act","tick":12,"actionIds":["a12_3","a12_7"]}` 替代 `actionId`；两字段互斥。上限由 `maxOrdersPerStep` 告知（VERA 可配 1–128）。空数组等同等待；`wait` 只能放在 `actionId`。重复执行者、生产类别或本席超武通道、过期／非法 id、超限均判弃权。

v2 `act` 可附带 `"log":["message","another line"]`（字符串数组，含在 16 KiB 上限内）；`ready` 及公开协议的 `error` 不接受该字段。对选为 [trace](trace.md) 目标的公开 `cpp` 席位，该步 `log` 原样记入 step 行；`exe` 与隐藏 bot 从不写 trace，日志同样不持久化。stderr 一律流式丢弃。stdout 仍只能输出协议行。

v2 还接受 `r:<tick>:<kind>:<actor>[:<x>:<y>|:<target>]`，其中 actor／target 为本步别名，kind 必须在本方对象 `capabilities` 中，坐标是 0–511 的十进制整数。如 `r:12:guard:u7`、`r:12:move:u7:30:31`、`r:12:move_target:u7:e2`。超武以公开规则 ID 代替 actor，形如 `r:12:superweapon:NukeSpecial:30:31`。目标模式来自 `superweapons` 的 `{type,target}`（`cell` 或 `none`）。核弹等地格超武可以瞄准可玩区域内的不可见地格。力场护盾等带有特殊目标条件的超武仍遵循各自的规则，详见 [VERA 宿主协议](vera-protocol.md)。引擎按指令检查视野、所有权和具体合法性。

`march` 和 `attack_march` 是可选的远程行军能力，沿用格坐标请求，缺少 `exploredTerrain` 时，终点须出现在本步 `terrain` 样本中。提供 `exploredTerrain` 时（含空数组），可请求迷雾或黑幕中的地格，地图合法性由引擎复核。远程行军交给引擎持续执行，允许先从请求格附近挑选可用落点。没有合法落点时，本条可以未入队，其他合法指令照常处理。常规逐步动作适合近身微操和卡住时的调整。

## 二进制地形位图

C++ v2 bot 可在 `ready` 中显式声明 `"observationFormat":"grid-v1"`。支持该扩展的 Arena 可发送 `GRID1 <jsonBytes> <gridBytes>\n`，接着发送指定字节数的 UTF-8 BotView（省略 `terrain`）和二进制格网。两个载荷连续写入，中间和末尾均无分隔符。回复仍是原有 JSON 行。总观测上限与 v2 相同。启用本席 trace、设置 `RA_ARENA_NO_BINARY_GRID=1` 或编码不可用时，Arena 发送完整 JSON 行。声明该扩展的 bot 需要支持该扩展的 Arena，未声明的 bot 沿用原握手和观测。

格网以 4 个小端 `uint16` 开头，依次为原点 `x,y` 和矩形宽、高。空格网的四项均为 0。之后是按行优先排列的 `ceil(width*height/8)` 字节位图，每字节从低位开始。1 表示该格出现在本步 `terrain` 样本，0 表示没有本步样本。位图后只有置位格的地形记录，顺序同位图。每条记录先写一个标志字节，低 4 位为 `kind`，位 4 表示有 `gems`，位 5 表示其布尔值，位 6 和 7 分别表示有 `object` 和 `overlay`。出现的字符串按该顺序用一字节长度和对应 ASCII 字节编码。

位图只编码已通过本席观测筛选的地形。缺样本也可能来自采样上限。SDK 在普通回调中恢复原 `terrain` 数组，在双参数回调中额外提供 `TerrainGrid`。bot 可自行积累历史地形和站位状态。

### 完整二进制观测

C++ v2 bot 可在 `ready` 中选择 `view-v1` 到 `view-v4` 作为 `observationFormat`。Arena 发送相应的 `VIEW1 <bytes>\n` 到 `VIEW4 <bytes>\n`，随后是指定字节数的二进制 BotView。各格式沿用位图的视野、大小上限、JSON 回退和回复规则。所有整数均为小端。对 `view-v1` 到 `view-v3`，观测带有超武倒计时时会发送完整 JSON，以保留字段和原二进制布局。

- 字符串表以 `uint16` 项数开头，每个字符串是 `uint16` 字节长度加 UTF-8。其他字段以 `uint16` 引用字符串，从 1 开始，0 表示缺省。
- 正文开头依次是 `tick, frame, maxOrdersPerStep, rallyX, rallyY`（均为 `int32`）。随后是一字节经济状态标志，有经济信息时追加 `credits, powerOutput, powerDrain`（`int32`）。
- 接下来依次为 `units, buildings, enemies, neutralBuildings, actions, production, superweapons, players` 八个数组。每个数组以 `uint16` 项数开头，65535 表示缺省。
- 对象的字符串字段依次为 `id, category, type, mode, owner`。接着是 `x, y, health, cargo, occupants, capacity`（`int32`）和 `capabilities` 字符串数组。动作的字符串字段依次为 `id, kind, unit, type, category, target`，然后是 `x, y`（`int32`）。可选整数用 `INT32_MIN` 表示缺省。
- `VIEW2` 只在 `units` 数组的每行 `capabilities` 后追加一个可选 `int32 veterancy`。SDK 可用 `Options::binary_veterancy` 选择此格式。
- `VIEW3` 保留 `VIEW2` 布局，在玩家行数组之后、地形位图之前加入 `allies` 和 `exploredTerrain` 数组。盟友行采用 `units` 布局。地形行依次是 `y`、`x`（`int32`）及 `cells` 符号序号。SDK 可用 `Options::binary_map_knowledge` 选择此格式。
- 生产项依次为字符串 `category, type, state` 和 `int32` 的 `progress, queued`。超武项为字符串 `type, target`。席位项为字符串 `name, country` 和一字节标志（最低三位为 `human, defeated, own`）。
- `VIEW4` 在 `VIEW3` 的队友和已探索地图数据后、地形载荷前增加可选 `superweaponTimers` 数组。每项为 `type` 和 `state` 两个符号索引，随后是 `int32 framesRemaining`。超武发射候选数组的布局和含义保持不变。
- 最后是 `uint32` 地形载荷长度和同 `GRID1` 一样的二进制地形。

## 观测 `BotView`

对象字段为 camelCase，`?` 表示可省略，其他字段（含空数组）均提供。坐标、编号和量化值是 JSON 整数。

| 字段 | 类型／含义 |
| --- | --- |
| `tick`, `frame` | 决策编号、本席引擎帧号；实时模式收到的编号可能不连续 |
| `rally` | `[x,y]`，公开集结点 |
| `units`, `buildings` | 本方对象数组 |
| `enemies` | 当前可辨认的敌方对象数组 |
| `neutralBuildings` | 当前可见的可占领中立建筑数组 |
| `allies?` | 共享盟友对象，只读，使用 `l` 前缀别名 |
| `exploredTerrain?` | `{y,x,cells}` 行数组，编码见 [探索底图](bot-api.md) |
| `superweaponTimers?` | `{type,state,framesRemaining}` 数组，倒计时不授予发射权限 |
| `players?` | VERA 公开席位数组：`{name,country?,human,defeated,own}`，恰有一项 `own: true`。`human` 指引擎的人类控制槽，不区分 bot 与真人 |
| `terrain` | `{x,y,kind}` 数组；`kind` 为引擎提供的整数地形类型。经 host 协商可带 `gems?`（资源块为宝石）、`object?`（地物类型，如树木）、`overlay?`（非资源覆盖层类型，如墙/岩石/箱子）。只包含本席可见、未被输出上限裁掉的样本 |
| `economy?` | `{credits,powerOutput,powerDrain}`；旧桥或不提供时省略 |
| `production` | `{category,type,progress,state,queued}` 数组。`category`、`type`、`state` 为字符串；`progress` 为 0–100%，`queued` 是该型号额外排队数 |
| `actions` | `{id,kind,unit?,x?,y?,type?,category?,target?}` 数组，含 `{"id":"wait","kind":"wait"}`；除坐标外均为字符串 |
| `maxOrdersPerStep` | 本席本步允许的最大条数 |
| `superweapons?` | `{type,target}` 数组。VR1 v6 提供，其他后端可省略 |

对象为 `{id,x,y,category?,type?,health?,mode?,capabilities?,cargo?,occupants?,capacity?,owner?,veterancy?}`；`capabilities` 是种类字符串数组，仅本方对象可有。`id`、`category`、`type`、`mode` 为字符串；`health` 是以 5% 为单位量化的百分比，不是原始 HP；`mode: "repair"` 可用于维修 IFV。经 host 协商的可选字段：`cargo?` 为 vehicle/naval（矿车）装载量，`occupants?`/`capacity?` 为建筑驻军现员与容量，`veterancy?` 用于本方单位和可识别的盟友单位，取 0、1 或 3。公开归属可用时，敌方对象的 `owner` 匹配 `players[].name`，而中立归属不在席位名册中；字段只随本席当前可见对象发送。对象别名不是全局 ID，不能借此追踪失去视野的敌人。`unit` 与 `target` 使用本步别名。动作和生产队列细节见 [C++ Bot 开发手册](bot-api.md)。一个最小观测示例：

```json
{"tick":0,"frame":0,"rally":[93,106],"units":[],"buildings":[],"terrain":[],"enemies":[],"neutralBuildings":[],"production":[],"actions":[{"id":"wait","kind":"wait"}],"maxOrdersPerStep":1}
```

### C++ v2 公开观测字段

`kind: "cpp"` 的 bot 只使用 v2，其公开观测字段即上表全集：`tick`、`frame`、`rally`、`units`、`buildings`、`enemies`、`neutralBuildings`、`terrain`、`production`、`actions`、`maxOrdersPerStep`，以及出现时才有的 `players?`、`economy?`、`superweapons?`、`allies?`、`exploredTerrain?`、`superweaponTimers?`。C++ 只跑 VERA 后端，`maxOrdersPerStep` 取配置值（1–128），协商后的可选字段同样可能出现：对象 `cargo?`/`occupants?`/`capacity?`、地形 `gems?`/`object?`/`overlay?`。对象形状、量化、别名与 `owner` 规则同上。C++ 层不得假设字段名集合固定——观测可能新增字段或动作种类，bot 必须忽略不认识的内容；返回侧按 v2 使用 `actionIds`、`r:` 请求或 `wait`。

## 计时、限制和弃权

- **启动**使用独立的 10 秒墙钟预算，覆盖加载并验证构建产物或计算可执行文件指纹、创建进程和等待 `ready`。初始化不扣每步 CPU 银行。
- **CPU** 在发出观测前、应答时及等待期间采样 bot 进程 CPU 时间，并限制单步或可选的超额储备。Windows 的进程周期数只用于诊断。预算包括进程的解析、策略与序列化（包括日志）。`--no-cpu-limit` 关闭 CPU 裁定并使比赛不计排名。
- **锁步墙钟** 默认软墙钟 2000 ms、首步 4000 ms、硬墙钟 10000 ms（CPU 限额或软墙钟提高时随之增长）。合法回复 CPU 合规但超过软墙钟时仍提交，裁判记录 `platform_stall`。超出整轮停顿容许次数或触及硬墙钟的 CPU 合规轮次判无效，独立于 bot 故障。可通过 `--bot-wall-ms`、`--bot-first-wall-ms`、`--bot-hard-wall-ms` 和 `--max-platform-stalls` 配置。
- **即时期限** 为 VERA 的 `intervalFrames × 22 ms`。逾期为 `WAIT`，丢弃晚到回复或故障，忙时不给进程积压观测。CnCNet 不应用 VERA 即时决策期限。
- **进程**：Windows 在 `BOOT` 前尽力装入 Job，限制 1 个活跃进程，默认每进程 256 MiB 提交内存（`workerMemoryMb` 可配），并在结束时清理；任意原生程序可以在启动握手前执行，Job 不隔离文件/网络。Linux/macOS 不设等效 Job 或 OS 内存/进程配额。Windows 的 `cpp` 席位固定走每席 AppContainer+Job 启动（席位开放验收清单见 [C++ Windows 部署](cpp-windows-deployment.md)）；非 Windows 仅能加 `--allow-unsandboxed-cpp` 做可信本机自测。Arena 为照此设置工作的 .NET 程序传入 `DOTNET_GCHeapHardLimit`（配置内存的一半），不是原生进程内存上限。

| 类别 | 典型原因 |
| --- | --- |
| `runtime_error` | 策略运行或初始化错误 |
| `timeout` | 启动超时，或可执行 bot 报告自己的超时 |
| `cpu_limit` | CPU 银行／单步额度 |
| `invalid_action` | 不属于本步的动作、过期 `tick`、重复执行者或超出指令上限 |
| `protocol_error` | 版本、JSON、长度或回复字段 |
| `crashed` | 进程未能启动、提前退出或关闭管道 |
