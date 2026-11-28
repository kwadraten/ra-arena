# Bot 进程协议 v2（兼容 v1）

本协议位于 Arena 编排器与 bot 之间，与 VERA 主机、CnCNet 桥的内部协议无关。普通 Lua bot 由 Arena 自己托管；用其他语言实现 bot 时，编译成可执行文件，并在配置 `bots` 中填写：

```json
{
  "trustedBots": true,
  "bots": {
    "challenger": "bots/rush.lua",
    "sparring": { "kind": "exe", "path": "sparring/iron.exe", "args": [] }
  }
}
```

相对 `path` 以配置文件目录为基准；`args` 可省略，由 Arena 直接传给进程，不经 shell。**只允许执行可信的程序**：使用可信配置里的 `trustedBots: true`，或 `run --allow-exe-bots`。原生程序与 Arena 同账号运行，可访问该账号能访问的文件、环境和网络；协议及计时限制不构成沙箱。`seal` 生成的可执行文件使用同一种 `exe` 配置，内部仍运行 Lua 沙箱。不要把源码路径、源码或秘密放进 `args`；它们在系统进程列表里可见。

## 握手与帧格式

1. 每席每场启动一个新进程，重定向标准输入、输出、错误。进程等待 stdin 的 `BOOT\n` 再加载策略或开始计算（Windows 此前会设置 Job）。
2. bot 立即（完成初始化后）向 stdout 写入并刷新 `{"type":"ready","protocolVersion":2}\n`。协议版本是必填整数，可用 `1` 或 `2`；v1 只允许单条候选 id。可选 `name`（`[A-Za-z0-9_-]{1,32}`）及 `version`（1–64 个 UTF-16 代码单元，无控制字符）进入 manifest；配置的 `version` 优先。
3. Arena 发送一行 JSON `BotView`，bot 回复并刷新一行 `{"type":"act","tick":12,"actionId":"a12_3"}\n`。`tick` 必须等于本次输入；`actionId` 是当步 `actions` 列表中的一个 id（区分大小写，长度 1–64），`"wait"` 表示不下令。候选不是执行回执；提交的动作仍可能被引擎拒绝。每个进程至多有一个尚未应答的观测。
4. 初始化失败或不能继续决策时，回一行 `{"type":"error","category":"runtime_error"}\n`，随后以非零值退出。`category` 可省略（默认 `runtime_error`），`message` 是可选诊断字符串。除此以外不要附带字段。对于隐藏 Lua 及所有 `exe`，Arena 只报告类别，不输出诊断、行号、stderr。stdin 正常 EOF 可直接退出（建议退出码 0）；对局结束时 Arena 也可能直接终止工作进程。内置 Lua worker：正常 EOF 为 0，初始化错误为 1，就绪后错误为 2。

使用无 BOM 的 UTF-8、LF 换行（接收侧也接受 CRLF）。单条观测最多 **1 MiB**，单条 bot 回复最多 **4096 字节**（不含 LF，CR 如有计入）；回复必须以换行结束。stdout 不得写调试日志、空行或未经请求的消息；stderr 会被流式丢弃。回复字段与类型按上文约定，未知字段或版本不匹配会判协议错误；观测可能增加字段或动作种类，bot 应忽略不认识的内容。读入 JSON 的整数，不要按数字字符串处理。

v2 可用 `{"type":"act","tick":12,"actionIds":["a12_3","a12_7"]}` 替代 `actionId`；两字段互斥。上限由 `maxOrdersPerStep` 告知（VERA 1–128，YR 和 v1 为 1）。空数组等同等待；`wait` 只能放在 `actionId`。重复执行者、生产类别或本席超武通道、过期／非法 id、超限均判弃权。v2 回复大小上限 16 KiB，v1 保持 4096 字节。

v2 `act` 可附带 `"log":["message","another line"]`（字符串数组，含在 16 KiB 上限内）；v1、`ready` 及公开协议的 `error` 不接受该字段。Arena 接收兼容的 `exe` 日志字段但始终丢弃，不为 `exe` 或隐藏陪练写 [trace](trace.md)。stdout 仍只能输出协议行。

v2 还接受 `r:<tick>:<kind>:<actor>[:<x>:<y>|:<target>]`，其中 actor／target 为本步别名，kind 必须在本方对象 `capabilities` 中，坐标是 0–511 的十进制整数。如 `r:12:guard:u7`、`r:12:move:u7:30:31`、`r:12:move_target:u7:e2`。超武以公开规则 ID 代替 actor，形如 `r:12:superweapon:NukeSpecial:30:31`；目标模式来自 `superweapons` 的 `{type,target}`（`cell` 或 `none`）。引擎检查当前视野、所有权和具体合法性，旧版只能使用枚举 id。

普通 Lua 启动有一个内部扩展：Arena 启动自身的 `--worker`（无源码路径参数），在 `BOOT\n` 后发送 `PAYLOAD lua <字节数>\n` 或 `PAYLOAD hidden <字节数>\n`，接实际长度的二进制 Lua 文件快照（上限 1280 KiB），不额外换行。随后同样等待 `ready`。普通 `exe` 及 `seal` 生成的程序都不接收这个帧。

只对被选中记录 trace 的普通 Lua，内部载荷模式改为 `lua-trace`；此时 `act` 或决策期 `error` 可带 `log`、`logTruncated` 和 `instructions`，内部回复上限 48 KiB（不改变公开进程协议）。

## 观测 `BotView`

对象字段为 camelCase，`?` 表示可省略，其他字段（含空数组）均提供。坐标、编号和量化值是 JSON 整数。

| 字段 | 类型／含义 |
| --- | --- |
| `tick`, `frame` | 决策编号、本席引擎帧号；实时模式收到的编号可能不连续 |
| `rally` | `[x,y]`，公开集结点 |
| `units`, `buildings` | 本方对象数组 |
| `enemies` | 当前可辨认的敌方对象数组 |
| `neutralBuildings` | 当前可见的可占领中立建筑数组 |
| `terrain` | `{x,y,kind}` 数组；`kind` 为引擎提供的整数地形类型。只包含本席可见、未被输出上限裁掉的样本 |
| `economy?` | `{credits,powerOutput,powerDrain}`；旧桥或不提供时省略 |
| `production` | `{category,type,progress,state,queued}` 数组。`category`、`type`、`state` 为字符串；`progress` 为 0–100%，`queued` 是该型号额外排队数 |
| `actions` | `{id,kind,unit?,x?,y?,type?,category?,target?}` 数组，含 `{"id":"wait","kind":"wait"}`；除坐标外均为字符串 |
| `maxOrdersPerStep` | 本席本步允许的最大条数 |
| `superweapons?` | `{type,target}` 数组。VR1 v6 提供，其他后端可省略 |

对象为 `{id,x,y,category?,type?,health?,mode?,capabilities?}`；`capabilities` 是种类字符串数组，仅本方对象可有。`id`、`category`、`type`、`mode` 为字符串；`health` 是以 5% 为单位量化的百分比，不是原始 HP；`mode: "repair"` 可用于维修 IFV。对象别名不是全局 ID，不能借此追踪失去视野的敌人。`unit` 与 `target` 使用本步别名。动作和生产队列细节见 [Lua SDK](lua.md#bot-查询-api)。一个最小观测示例：

```json
{"tick":0,"frame":0,"rally":[93,106],"units":[],"buildings":[],"terrain":[],"enemies":[],"neutralBuildings":[],"production":[],"actions":[{"id":"wait","kind":"wait"}],"maxOrdersPerStep":1}
```

## 计时、限制和弃权

- **启动**：读入 Lua 文件快照（每场复用本次赛事的同一快照）、读取可执行文件指纹、创建进程、传输及等 `ready` 使用合计 10 秒墙钟预算；初始化不扣每步 CPU 银行。每步观测写入、刷新和应答共用 `--bot-wall-ms`（默认 `botMs`，默认 400 ms）。
- **CPU**：Arena 采样本 bot 进程 `TotalProcessorTime` 的差值（约每 5 ms 及应答时采样），包含该步 JIT、反序列化和 GC 等，不含子进程或步之间的空闲间隙。`--bot-cpu-ms` 限制每步，默认也是 `botMs`；如设 `--bot-cpu-bank SECONDS`，只扣超出每步额度的部分，耗尽判弃权。Windows 计量粒度约 15.6 ms；不建议用极低预算比较平台。`--no-cpu-limit` 仅关闭 CPU 计量，赛事不计正式排名。
- **即时决策期限**：VERA 锁步等待回复；即时模式的目标为 `intervalFrames × 22 ms`。错过该期限先记作 `wait`，丢弃迟来的有效动作，忙时不给进程积压观测；CPU 和墙钟预算仍生效。CnCNet 不应用 VERA 即时决策期限。
- **进程**：Windows 在 `BOOT` 前尽力装入 Job，限制 1 个活跃进程，默认每进程 256 MiB 提交内存（`workerMemoryMb` 可配），并在结束时清理；任意原生程序可以在启动握手前执行，Job 不隔离文件/网络。Linux/macOS 不设等效 Job 或 OS 内存/进程配额。Arena 为照此设置工作的 .NET 程序传入 `DOTNET_GCHeapHardLimit`（配置内存的一半），不是原生进程内存上限；Lua 另有[指令、调用深度等限制](multifile-bot.md#5-资源限制)。

| 类别 | 典型原因 |
| --- | --- |
| `runtime_error` | 策略运行或初始化错误 |
| `timeout` | 启动或决策墙钟超时 |
| `cpu_limit` | CPU 银行／单步额度、Lua 指令或决策次数上限 |
| `invalid_action` | 不属于本步的动作、过期 `tick`、Lua 返回无效动作 |
| `protocol_error` | 无效启动载荷、版本、JSON、长度或回复字段 |
| `crashed` | 进程未能启动、提前退出或关闭管道 |
