# VERA 无头主机协议（VR1 v6）

`ra-arena-vera` 是链接 vendored VERA20K core 的无头裁判。它在一个进程里推进 2–8 个席位：每席是一个独立的人类规则席（由控制器驱动），或引擎内置 AI。该协议只用于**受信编排器**与主机之间；不要把主机 stdio 或原始对象 ID 直接交给 bot。外部进程使用 [Bot 进程协议](bot-protocol.md)。

## 启动及回放

```powershell
cargo build --release --locked -p ra-arena-vera
cargo run --release --locked -p ra-arena-vera -- run --config examples/vera-hard-match.json --replay-out match.json --controller scripted
cargo run --release --locked -p ra-arena-vera -- verify --replay match.json
```

常规测试不需要零售素材：`cargo test --release --locked -p ra-arena-vera -p ra-arena-live-replay`。设置 `RA2_DIR` 后，用 `cargo test --release --locked -p ra-arena-vera --test retail -- --ignored --nocapture --test-threads=1` 验证两席隔离、回放和终局。当前 vendored core 的 debug-only 指针过期一致性断言可能在长局战斗触发，实机长局验收使用 release。

`--ra2-dir` 优先，其次是 `RA_ARENA_GAME_DIR`、`RA2_DIR`、工作目录 `arena.local.json` 的 `gameDir`。使用自备零售游戏资源；不分发 EA 数据。回放输出必须是一个新文件。

- `map` 为零售地图名或文件路径。相对文件路径以配置文件所在目录为准；零售地图可从游戏素材内查找。
- `seed` 是无符号 32 位种子。`seats` 为 2–8 项；每项有 `name`、`country`（或 `side`，原版国家索引 0–9）、`color`（0–7）、`startWaypoint`（0–7），可选 `team`（0–3，同队开局结盟；省略则各自为战，不能全员同队）和 `nativeAi`（true 时为内置 Hard AI，须排在所有受控席之后，且要求开基地）。名称（不分大小写）、颜色、起点和房屋身份须各自不同；地图须有对应出生点。`map-info --name 地图` 输出地图允许的席位数与出生点（`{"capacity":…,"maxSeats":…,"starts":[…]}`）；文件地图须用绝对路径。
- `rules` 为 `full`（默认，开基地、默认 `unitCount: 0`）或 `tactical`（不开基地、默认 `unitCount: 4`）；可用布尔 `bases` 表达同一选择。`shortGame` 默认与基地开关相同，只在开基地时可启用。`startingCredits` 默认 10000，`superweapons` 默认 false。完整对局中该开关只禁用规则标为 `DisableableFromShell` 的类型。伞兵等能力仍由引擎按本席实际授权、供电和充能状态提供。房间开关与当前可用列表分开判断。`mcvRedeploy` 默认关闭。`fogOfWar` 默认为 `false`，已探索区域不重新起雾，未探索区域保留黑幕。`gameSpeed` 不影响步进。
- `crates` 默认关闭。开启箱子时，Arena 要求 VERA 主机声明 `crates-v1`。显式指定 `gameMode` 的对局还会核对引擎实际加载的开关值。
- `tickMs` 默认 22（整数 `1000 / 45`），必须能用回放的整数 Hz 表达；`intervalFrames` 默认 16。`maxGameMinutes`（1–60）按回放 Hz 换算为帧上限，完整模式默认 10 分钟，战术模式默认 4500 帧；显式 `maxFrames` 优先。帧锁定默认不等待墙钟，但会等待 stdio 控制器的回复；观战时可另选 `--live-pace realtime`。直接运行主机不设 Arena 编排器的 `matchSeconds` 墙钟上限。
- 默认 `--controller stdio`。`idle` 不下单；`scripted` 只部署基地车。一个参数用于全部受控席；多次指定（或逗号分隔）依次对应各受控席，不足的沿用最后一个。内置 AI 席不接受控制器。`--order-receipts SEAT` 接受任一受控席（0 起）。
- `nativeAiSide` 是两席遭遇战的旧写法，等同第二席 `nativeAi: true`，其国家索引须与第二项 `country` 一致；多席时直接用 `nativeAi`。
- `playerRoster: true` 启用公开席位名册及可见对象归属；仅当主机的 `--version` 声明 `player-roster` 时写入。未协商的 stdio 视图不变。
- `ownVeterancy: true` 在本方非建筑的 `o` 行追加 `veterancy 0|1|3`。仅当主机的 `--version` 声明 `own-veterancy` 时写入。
- `mapKnowledge: true` 启用可见盟友 `L` 行和探索底图 `M`、`m` 行，并允许 `march` 与 `attack_march` 以有效地图地格为迷雾目的地。仅当主机的 `--version` 声明 `map-knowledge` 时写入。
- `nativePaths: true` 需要 `strategic-movement` 及 `native-paths-v1`。编排器将协商结果写入 manifest。缺省关闭，旧主机和只使用单点请求的客户端保留原行为。
- 每个决策帧按席位顺序为每个受控席输出 `VIEW n`，`n` 为 0 起的席号。`RESULT` 的 `ordersSent`、`ordersPerStep` 每席一项（内置 AI 席为 0）；`winners` 列出全部获胜席（`p1`…`p8`，组队获胜时多于一项），`winner` 仅在唯一获胜席时给出，否则为 `null`。胜负：引擎宣布的胜者优先；否则存活者只剩一席或同一队时获胜，其余情况为平局。终局视图对获胜席为 `win`，其余为 `loss`，平局全为 `draw`。`--version` 含 `multi-seat` 表示支持本节。

VERA20K v0.5.4 使用诊断回放 v7、开局格式 v6 和 VR1 v6。三个版本独立检查。`ra-arena-vera --version` 报告引擎版本、上游提交、补丁及两种回放版本。旧主机未报告的字段在 manifest 中为 null。

完成文件由 `verify --replay` 或播放器启动参数 `--arena-replay` 分派。新文件的 `arena_engine` 记录实际构建标识，旧版 RA Arena 没有该字段，诊断 v6 文件交给[保留的 v0.4.3 工具](vera-patches.md#版本与回退)。直播和已打开的控制会话使用启动时的引擎。不同版本的回放需分别启动对应播放器。

原版 RA2 使用 `"ra2": true` 与显式 `stockMode`。查询地图或模式时给 `map-info`、`map-catalog`、`retail-map` 或 `mode-info` 加 `--ra2`。主机把实际版本写入 `startup.arena_ra2`（缺省为 false），验证时自动恢复并比对房间版本。

诊断回放为 JSON，包含帧 0 开局信息、每个提交帧的引擎接纳命令和状态哈希、独立末态。Arena 防滥用规则以 `startup.arena_effect_rules` 保存；旧回放缺省为关闭。终局尾步若有哈希也要记录，即使它未增加帧号。`verify` 使用相同零售素材重跑并核对全部帧哈希。文件地图需保留在回放旁（亦查找上一级目录并比对原始 SHA-256），或从游戏目录取得。无头自动交付移动单位也进入回放；拒绝的 bot 命令不进入回放。

### 实时回放流（P2a）

`run --live-out PATH` 另外写一份 UTF-8 JSON Lines 流。`PATH` 为一个新文件，或已创建的 Unix FIFO / Windows 字节模式命名管道端点（`\\.\pipe\NAME`；Windows 需另外提供管道服务端）。不能和 `--replay-out` 共用路径。文件模式主机不等待 viewer；管道的打开或写入可因没有读者或缓冲区已满而阻塞。stdout 的 VR1 不变。

每条记录以 LF 结束，主机逐条 flush；观战器每行最多读取 32 MiB。字段直接使用 `ReplayLog`（v6）的 serde 表示，以下 `…` 为占位：

```text
{"record":"startup","header":…,"startup":…,"initial_scenario_services":[]}
{"record":"frame","frame":…}
{"record":"seal","ending":…}
```

1. `startup` 恰好一条，表示已载入并记录帧 0。拼装普通回放时直接使用这三个字段，空的 `initial_scenario_services` 可省略。
2. `frame` 的内容为一个 `ReplayTick`，含接纳命令和必有的 `state_hash`。按到达顺序追加到 `ticks`，不可按帧号合并。Arena 按存活方结束对局时，带有 `arena_score_tail: true` 的尾步沿用结束帧号，只生成终局比分和对应哈希。哈希在流中沿用 v6 回放的 64 位 JSON 整数，不是 `RESULT.stateHash` 的十六进制字符串；重组回放时须无损保留整数。
3. `seal` 恰好一条，含 `ReplayLog.ending`（独立末态哈希与终局分数快照），在完整回放成功落盘且终局视图已输出后发出。接收端只在消耗全部先前帧并验证 `ending` 后才判定结束。
4. 已打开流后，主机遇到可报告的错误会尽力发 `{"record":"failure","message":"…"}` 代替 `seal`，也可能早于 `startup`。如果主机被强制终止或流本身不可写，不能保证错误记录。管道在无封口时断开等同失败；普通文件的临时 EOF（即使在半行）只表示等帧，不判断写入进程是否还活着。

默认为不节流；`--live-pace realtime` 按记录的 `tick_hz`，默认 45 Hz，限制主机推进帧的速度，不要求 `--live-out`。它不改变模拟的 `tick_ms`、命令接纳或得分，也不需要观众反馈。两种模式都保留独立的 `--replay-out`。

## 消息及确认

stdout 只用于协议，诊断和用时在 stderr。主机从帧 0 开始，在帧号为 `intervalFrames` 倍数时按本局配置中的席位顺序同步交互。席位号从 `0` 开始，对应最终成绩 `p1` 起的编号。每个 `playing` 视图之后控制器必须回复恰好一行；主机收到该行才继续。双方视图基于同一未推进的帧。

```text
VIEW 0
VR1	0	playing	0
v	6
...
END
```

控制器回复 `WAIT <seat>`、兼容单条 `ORDER <seat> <seq>\t<body>` 或 v6 `BATCH <seat> <seq>\t<body>[\t\t<body>…]`。每条 body 为 `<kind>\t<subject>\t<arg1>\t<arg2>[\t<type>[\t<category>]]`，对应单条 `a` 或通过下述本步能力校验。`BATCH` 序号等于上一 `ack` 加本批条数。同一批各条按次序放入同一模拟帧；裁判与主机均检查批次，每对象、生产类别、墙格或本席超武通道至多一次。裁判逐项拒绝非法请求，保留其余合法项。旧主机的 `REJECT <seat> <seq>` 记为该批拒绝，继续比赛。已入队命令若因先前命令改变状态而被引擎拒绝，不判违规。`maxOrdersPerStep` 默认 128，可配置 1–128。

主机声明 `observations-v1` 时裁判设置 `observations: true`。此时所有标准输入席位的非空批次都会收到 `RECEIPT`，额外的 `v` 表示对应项未通过主机校验。启用 `terrainIntel` 后，坐标强攻（`fire_ground`、`turret_fire`）、建筑放置及部署在提交后统一使用 `s`，事件位固定为 `-`，裁判保留 `submitted` 状态。不得根据入队结果或接收器拒绝原因改变这些位。`o` 行可含 `combat flags facing turret experienceBits targetId x y`，flags 从低到高依次是冷却结束、在线、建造中、展开、隐形、寄生、射程内、可开火。`t` 行在现有标记后可含 `ground height bridgeDeck obstructed passable ore` 和可选的 13 个内部区域号。裁判只向本席交付[过滤后的字段](bot-api.md#战术观测)。

开启观测且主机声明 `command-events-v1` 时，仅对配置 `commandEventSeats` 中的席位，回执行为 `RECEIPT <seat> <seq> <bits> <events>`。两串等长，按送入主机的批次顺序对应。`-` 表示无事件，`C` 表示 Commanded，数字为 OrderRefused 的原生 CommandRefusal 编号（0、1、3、4、6、7、8、9）。仅入队项可有事件。每个逻辑请求关联其首条命令，不把规划节点或自动出厂算作单独的 bot 事件。旧四段回执仍可读取。

`placeable-v1` 仅对 `placeableSeats` 中的席位增加 `I` 行，格式为 `类型:类别:地格串`，每 5 个十六进制字符表示一个 `y * 512 + x`，按升序排列，内容见[可放置索引](bot-api.md#生产攻击与运输)。就绪类型优先。放置索引和候选共用按当前席位过滤的占用表，排除未探测对象、未公开的占用预留和不可见供地格。引擎执行时按完整状态复核。该行省略已列入原放置候选的格子，沿用原有 `place` 命令、生产通道、可见性和提交时复查。

未开启该配置时，支持 `order-receipts` 的主机在 `--version` 中声明该能力。Arena 写本席 trace 时可传 `--order-receipts SEAT`。选中席位的非空、未整体拒绝的批次进入模拟后，主机在后续 `VIEW` 前发出 `RECEIPT <seat> <seq> <bits>`；每条指令顺序对应一个 `1`（见于当帧模拟入队日志）或 `0`（未见），没有目标细节或其他席位的回执。入队不等于执行生效；没有该选项时协议消息不变。

```text
ORDER 0 1	produce	0	0	0	GAPOWR	building
WAIT 1
```

视图使用 ASCII TSV 和 LF；回复接受 LF 或 CRLF，整行不超过 16,384 字节（含换行）。`seq` 为本席单调递增的正整数，`ack` 初始为 0，最后确认的序号出现在本席的下一视图。旧 `ORDER` 保留拒绝时静默确认的行为；过期序号不执行、不回退确认值。不匹配的席位、非法头部或管道 EOF 是协议错误。确认只表示读到请求，不表示引擎接纳或完成。`RESULT.ordersPerStep` 是按席记录的提交条数直方图（`0` 包含等待；不含内置 AI 决策及自动出厂）。

对局结束时每个 stdio 席位再收到一个无玩家状态的 `win`、`loss` 或 `draw` 视图，不需要回复。超时的末视图为 `draw`，但须以随后 `RESULT` 判定为**超时**而非计分平局。遭遇战只发 `VIEW 0`，只接受 0 号席的 `WAIT`/`ORDER`，胜者 `p2` 指内置 AI。`not_ready` 是保留表头阶段，当前不主动发送。

```text
RESULT {"status":"timeout","winner":null,"reason":"maxFrames reached","frames":20000,"ordersSent":[0,0],"stateHash":"0123456789abcdef"}
```

`finished` 的 `winner` 为 `"p1"`、`"p2"` 或 `null`（平局）。`ordersSent` 按席统计已读的新序号或内置控制器的提交，不含 `WAIT` 和自动出厂；`stateHash` 是 16 个十六进制字符。P3 主机另提供同样格式的 `rulesHash`（模拟规则）与 `mapHash`（解析后地图），编排器将其记入 manifest。对局完成或达到帧上限均以退出码 0 返回；加载、管道、回放错误不输出正常 `RESULT`。

遭遇战的 `ordersSent[1]` 固定为 0；原生 AI 在模拟内部决策，回放从同一开局配置重新计算，不注入 AI 命令。`RESULT.nativeAiProof` 为 `{"nonPassiveHouses":2,"human":false,"difficulty":"hard","commandDriven":false}`。主机从开局及终局的模拟中核对 P2 房屋与非被动房屋数，不使用配置作证明。双外置席局不返回该字段。证明不出现在 `VIEW`；编排器验证后在 `results.jsonl` 和 manifest 的 `skirmishProofs` 记入 `nativeBrutalVerified`。

协商 `strategic-movement` 时，主机可向己方对象公布 `march` 和 `attack_march` 能力。对当前可见的目标格，主机按正常移动规则验证，也可检查目标旁两格内的可见落点。协商 `mapKnowledge` 后，迷雾或黑幕中的有效地图地格可作为原样移动目标，由仿真负责寻路。未启用 `mapKnowledge` 的移动请求继续要求目标当前可见。其他批次冲突和校验规则照旧。

### 原生路径点

只有本步 `c` 行明确包含对应能力时，单位才可使用 `march_path` 或 `attack_march_path`。VR1 在 `kind subject x₁ y₁` 后再追加 1 至 5 对坐标，字段沿用制表符。进程请求示例为 `r:38:march_path:u3:41:82:46:84:48:85`。每条路径消耗一个批次位置，独占执行者。各地格须互异，坐标分量在 0 至 511 之间，适用同类单点行军的可见性、地图和通行校验。未授权点会使请求非法。已授权但没有可执行落点时，整条路线不执行。

对于帧 F 下达的有效请求，主机安排 F+1 的普通首点移动和后续原生 `PlanningRecord`，F+2 每个有路径的席位合并提交一次计划。首点可替换已有计划。各单位的首点独立，排队部分在同席同帧共用节点。当两条排队路径经过同一节点时，须同时结束，或以相同的行军方式继续到相同的下一点。拒绝会分叉的批次。回放保留各原生命令，逻辑请求只计一次。到达、转向、阻塞和中途改令由仿真决定。

## v6 视图行

字段顺序、行数上限和授权来源见[自动生成的 VR1 速查](../protocol/generated/vr1.md)。`id` 是稳定引擎实体 ID，直接传输，**正 int32**；不截断也不回绕，不可表示的对象不广播亦不提供动作。帧、`ack` 和非坐标数字参数均限非负 int32；`x`、`y` 限 0–511；`type` 是 1–23 个可打印非空格 ASCII 字符，大小写必须与广播一致。

- `VR1` `phase` 为 `playing`、`win`、`loss`、`draw`、`not_ready`
- `v` 唯一版本行；非 `playing` 表头之后只带此行。新编排器的解析器还接受旧 `v 5` 视图，只使用单条 `ORDER` 且不提供参数化请求；正式运行应使用配套的新主机，旧主机可能拒绝新增配置键
- `u` 可接单的本方移动对象；同一 ID 一定有相应 `o`
- `o` 本方对象，精确正整数 HP 和满 HP；仅载有己方工程师的 IFV 带 `repair` 后缀；本方矿车以 `cargo` + 正整数报告可见矿量（VERA 为矿捆数，原版 YR 桥为 Storage 体积单位），即原版侧边栏矿斗图标所示信息。协商列：原版桥仅在席位目录存在 arena-cargo.flag 时输出（本控制器写入，旧桥忽略），VERA 仅在启动配置写入 harvestCargo: true 时输出（主机 --version 广告 harvest-cargo 后控制器才写入，旧主机拒绝未知键故不会收到）；原版桥空载省略，VERA 空载报 0；`mapObjects` 时可驻军建筑另带 `garrison` + 当前驻军数 + 容量
- `p` 三个有符号 int32；本席资金、发电及用电
- `t` 本席当前可见且处于可玩区域的地格，`kind` 为引擎地形枚举 0–11；按 (y, x) 升序输出。仅当 `--version` 声明 `terrain-gems` 且启动配置显式协商 `terrainGems: true` 时，可在可见彩矿格输出 `t x y 5 gems`。`mapObjects` 时另按此顺序附该格第一个存活地形对象的类型（树、矿树等）和非资源覆盖层的类型（墙、桥面、岩石、箱子等）；只给类型名，不给血量。未协商的视图不带这些列。
- `r` 仅 `terrainDelta`：该格离开本席可见集合
- `q` 生产队列，每类别/型号一行；`state` 为 `building`、`paused`、`ready`、`queued`。进度 0–54 按比例截断为 0–100，`ready` 为 100，队尾为 0；`queued` 为额外件数，最多报告 8192
- `e` 敌方可辨认对象，`health` 以 5% 向下取整，存活对象最低为 5%；锚格必有 `t` 证明。`mapObjects` 时可驻军建筑另带 `garrison` + 容量（不报他方驻军数）；`owner` + 所属 House 名与人类玩家从单位颜色读到的归属一致，名字与 `P` 行一致
- `n` 当前可见的中立可占领或可驻军建筑（不含修桥小屋），血量与锚格同 `e`；`garrison` 同上；`owner` 为中立 House 名（不在 `P` 名册中）
- `P` 玩家席位名册，每个参赛 House 一行（按名字排序），`country` 缺失时为 `-`；恰有一行 `own`。已战败席位保留并标 `defeated`。仅在 `playerRoster` 时输出本行和 `owner` 尾列。名字中的 `%` 和非 ASCII 字节以 `%HH` 转义，身份在本局稳定
- `L` `mapKnowledge` 下共享的在场盟友对象。仅共享玩家名册中的盟友，即使地图脚本方（如 `Special`）与本席结盟，也不共享其对象。血量量化为 5%。未提供的数值为 `-1`，无模式用 `-`。盟友行没有己方动作能力，也不充当敌方或地形的视野证明
- `M / m` `mapKnowledge` 下的探索底图标记和行。底图使用开局基础地形，字符 `0–9,a–b` 标记已探索且当前不可见的格子，`g–r` 标记当前可见格，`f` 表示无探索数据。实时地形仍由 `t` 行提供
- `a` 每条动作仅引用本席输出的对象
- `c` 每个本方对象至多一行；按种类授权参数化请求，不枚举对象／格子组合
- `w` 可用超武规则 ID 及目标形式，每席最多 128 项。该类型不引用实体
- `W` 本席已获得超武的倒计时，每种类型一项，最多 128 项。状态为 `idle`、`charging`、`paused`、`ready` 或 `draining`。数值来自模拟器的剩余逻辑帧，暂停时保留剩余量。发射授权仍以当步 `w` 行为准

**本方运输载具（`transportCargo`）**。VR1 v6 主机声明 `transport-cargo-v1` 后，裁判写入 `transportCargo: true`。`o` 行对本方有乘员舱的车辆、舰船和飞机追加 `transport`、实际乘员数、总舱位、已用舱位，三项取自同一帧的乘员舱。空载时人数和已用舱位都为 0。没有协商时省略，敌军和盟军行不追加。裁判映射为 `occupants`、`capacity` 和 `passengerSizeUsed`。已用舱位等于人数时，bot 观测省略第三个字段。

**本席身份**。主机声明 `identity-v1` 后按 `identitySeats` 选择席位。标准 VR1 行之后追加制表符分隔的 `Z frame from to kind`、`G building members…`（驻军）、`B building members…`（吸收步兵）、`K job startFrame category type state product`。未知端点用 0。单独的 `Z` 行提交整批，原始观测放不下时省略整批。只有编排器能接触这些原始编号。重演按相同席位和区间投影。

设置 `RA_ARENA_PROFILE=1` 后，裁判的 `pipeline-*.json` 记录 JSON 顶层值的累计 UTF-8 字节数、各席位裁剪步号、重试次数与级联次数、进程 CPU 时间、最大编码墙钟耗时和已协商接收事件的统计。缺事件计数包含按协议不产生事件的命令。

`decisionCpuMs` 按外部席位列出每次可计量决策的进程 CPU 毫秒数。每次只记一笔。若裁判在应答前因超限终止进程，最后一笔是终止时已用的 CPU 时间。平台等待时间不计入，内置 AI 没有对应的外部进程样本。

**本方单位状态（`unitState`）**。VR1 v6 主机声明 `unit-state-v1` 后，裁判写入 `unitState: true`，同时启用载具观测。非建筑的本方 `o` 行可带 `state mission moving dx dy ammo maxAmmo reloading`（制表符分隔）。任务使用引擎 INI 名，空格换成下划线。布尔字段以 0、1 表示，未知数字或布尔值用 -1。导航目标为对象时省略坐标。空中的单位和地面单位使用相同格式。运输载具在状态后为每个本方乘员追加 `rider id`，仅将席位别名传给 bot。乘员不会因此获得在场单位的操作权。敌方和盟友行均不包含这些扩展。

**地图对象（`mapObjects`）。** `--version` 含 `map-objects` 的主机接受配置键 `mapObjects: true`，启用对应的 `object`、`overlay`、`garrison` 列；Arena 在主机声明该能力时自动写入。在 `terrainDelta` 下，对象标记属于地格行的一部分：砍倒一棵树或拆掉一段墙，该格会以新内容重发 `t` 行。

己方建筑在施工、出售及被超时空移出期间暂不报告驻军容量。这些状态下引擎不会接受进驻命令。

**地形扩展（`terrain-intel-v1`）。** 主机声明能力后，控制器同时启用 `terrainIntel` 和 `observations`。普通 `t` 行在原有对象标记后、`ground` 前增加 `site FLAGS`。独立补充行 `t X Y KIND sparse FLAGS` 只记录额外的可见障碍物，另限 4096 格，不能提供动作、联系人或普通采样的地格证明。两类行共用席位差量表，同格相互替换，离开视野或不再需要补充时用 `r` 删除。地表连通区在扩展模式下只传本格可通行标记，裁判依据可见邻接关系重建编号，避免全图编号变化影响地形差量。主机每步发出 `D STATUS`，值由采样缺口 1、补充表截断 2、放置索引省略 4 按位组合。裁判检查当前视野，按已公开的单位补充占用位，并在可见桥格上重新编号。位定义和裁判降级标记见[建造条件与地图覆盖](bot-api.md#建造条件与地图覆盖)。

**地形增量（`terrainDelta`）。** `--version` 含 `terrain-delta` 的主机接受配置键 `terrainDelta: true`。此时每席的 `playing` 视图只发送与该席上一视图相比新进入或地形种类改变的 `t` 行，以及离开可见集合的 `r` 行；首个视图即完整集合。控制器维护每席的地形副本，按行应用后得到与非增量视图逐行相同的完整 `t` 集合（同样按 (y, x) 排序），`e`/`n` 锚格及动作引用照旧对照这个完整集合校验。同一视图内同一格只出现一次；`r` 一个副本里没有的格属协议错误。终局视图不改变副本。增量行若会超出 1,048,576 字节上限，主机中止对局而不是发出残缺视图。Arena 在主机声明该能力时自动启用，设环境变量 `RA_ARENA_NO_TERRAIN_DELTA=1` 可关闭（用于对照测试）。

对象 `category`：`building` / `infantry` / `vehicle` / `aircraft` / `naval`。生产类别另有 `defense`。无旧桥 `s` 行；无数字 RTTI 或类型下标。.NET 区分 `VR1`/`v 5` 和兼容后端的 `YR1`，只向 bot 传投影后的敌我别名和量化本方血条。

主机只写完整行。联系人优先占用地格预算。活着、在场、当前可见只是必要条件；隐藏、地道、运输、地下、敌方 gap 实际覆盖及冻结雾像皆被排除（即使本方视野让 gap 下格子重新绘制）；完全隐形与活动伪装分别需要本席侦测。对象目标动作，以及采矿和格子强攻，必须有目标格的 `t` 行。

## 动作与限制

`terrain-intel-v1` 与地图知识同时启用时，可手动开火且具有非时空对地武器的建筑可获得 `turret_fire`，机动战斗单位可获得 `fire_ground`。该参数请求无须目标 `t` 行。主机检查执行者、供电、公开地图几何和武器最小及最大平面射程，不读取目标格内容、目标高度或射线结果来决定是否受理。实际执行交给引擎的 `ForceAttackCell`。机动单位的参数请求直接进入引擎命令接收器，区别于原生鼠标点击对黑幕格的移动替换。引擎仅在实际视野发生变化时更新地图。

各指令的字段、授权行和扩展由[VR1 速查](../protocol/generated/vr1.md)列出。内部名称与引擎调用的对应关系见 [actions.rs](../engines/vera/host/src/actions.rs)。下列说明便于调试引擎效果。

- `move` 对应 `Move`
- `attack_move` 对应 `AttackMove`，传目的格
- `attack` 对应 `Attack`，仅当前可辨认敌人
- `harvest` 对应 `MegaMission(Harvest)`，传目的格
- `force_attack` 对应 `ForceAttackCell`，不允许时空武器
- `force_attack_target` 对应 `Attack`，限近距离。可伪装的类型在当前已被识别时可同时提供普通攻击和强攻。禁止对己方出售中的建筑强攻，禁止用时空武器对己方强攻
- `capture` / `infiltrate` / `engineer_repair` 对应 `CaptureBuilding`；分别为占领敌方或中立建筑、渗透敌方建筑、维修己方建筑；不含修桥小屋
- `disguise` 对应 `Attack`；间谍用伪装武器对敌方步兵下令
- `board` 对应 `MegaMission(Enter)`，传己方运输载具为目的对象。协商 `unitState` 后，乘员的 `c` 行可授予 `board`。保留旧候选，另接受本步乘员与己方载具的参数化请求。合法组合被引擎拒载时只跳过该请求，错误别名、越权及批次冲突仍按无效动作处理。
- `repair_vehicle` 对应 `Attack`；维修 IFV 对己方受损载具

VR1 v6 中，可手动开火的本方建筑也可以作为 `attack`、`force_attack_target` 与 `force_attack` 的执行者。执行者来自 `o` 建筑行，无需 `u` 行。建筑对象攻击必须引用有本步地格视野证明的敌方联系人。旧式地格强攻只接受本步提供的地格候选。两种候选强攻均限横纵坐标各相距至多 5 格。主机检查归属、当前可操作状态、供电、武器选择、射程和射线阻挡。蓄能、转向、装填期间仍需独立验证射程。候选轮换与每类预算可能省略合法选择。建筑不因此获得移动、采矿或任意指定目标的权限。动作与同一建筑的维修、出售等命令互斥。没有下令时继续按引擎原有逻辑索敌。

- `unload` 对应 `UnloadPassengers`
- `deploy` 对应 `DeployMcv` 或 `ToggleInfantryDeploy`
- `undeploy` 对应 `UndeployBuilding`。主机在 `--version` 声明 `undeploy` 后，控制器写入 `undeploy: true` 才启用候选。候选只针对本席当前允许收起的建筑，提交时复查引擎条件。基地车仍受 `mcvRedeploy` 限制
- `repair` 和 `stop_repair` 分别开始和停止己方建筑维修。两者都对应 `ToggleRepair`，主机先核对当前维修状态。与 `sell`（`SellBuilding`）等同建筑命令互斥。
- 仅当房间设置 `allowSurrender: true` 时，存活席位才可收到 `surrender 0 0 0`（VR1 v6，字段用制表符分隔）。该命令仅作用于发送席位，对应引擎的 `Destruct`，按正常败北结算。默认禁用。
- `produce` 对应 `QueueProduction`
- `hold` / `resume` 对应 `SuspendProduction` / `QueueProduction`，仅类别队列头允许，且只能恢复手动暂停
- `cancel` 对应 `CancelProductionByType`（取消一件）
- `place` 对应 `PlaceReadyBuilding`，类型必须等于已完成的类别队列头
- 自动出厂 对应 `PlaceProducedMobile`（主机每帧尝试交付两席完成的移动单位）

坦克碉堡弹出复用 `unload`，此时执行者为本方建筑。

每条提交重新检查本方归属、目标、视野和合法性。对象须出现在本步。移动候选仍采样半径 5/3/1，但参数坐标不受该半径或 `t` 行数限制。普通移动与警戒地格要求当前可见且位于可玩区域。战略行军与多点行军适用上文的地图授权。超武的地格目标可位于可玩区域内的迷雾、黑幕或敌方裂缝产生器覆盖下。力场护盾仍要求可见的有效建筑目标，超时空传送仍要求两次点击各自的 3×3 区域在可玩范围内。引擎继续应用各超武自身的目标限制，包括 Ares 规则中的 `SW.FireIntoShroud`。集结请求坐标必须在可玩区域内，实际落点由引擎按地形通行性和移动区域搜索。请求与实际落点均可位于不可见区域。基地车仍有 3×3 边界限制。采矿和候选格子强攻仍使用附近采样。两席复用只读 core 查询，不更换 PlayerPtr。`allowPowerToggle`、`allowSetArchive`、`allowPaidSuperweapons` 默认关闭。断电和付费要求 Ares，断电还需规则的 `TogglePowerAllowed`。计划模式不提供。

Stock 超时空先提交 `ChronoSphereSpecial` 的源格；主机必须先看到其命令被引擎接纳并确认精确源格，之后才公布 `ChronoWarpSpecial` 的目标能力。每席仅保留一个待完成的源；引擎清除选择或完成后即不能重复提交目标。Ares 付费两段则使用引擎的单次事务票据，收到已保存的票据后才公布目的类型。两步不能放在同一批。

外部 bot 启动、预算和赛事计分由 [.NET 编排器](matches.md) 负责，不在主机内执行。若因弃权提前停止主机，不会收到正常 `RESULT` 或完整回放。

## 可见信息和离线投影

主机能力 `shroud-v1` 支持房间开关 `shroud`。默认开启，与 `fogOfWar` 相互独立。`public-visuals-v1` 和房间 `publicVisuals` 启用 VR1 v6 的 S 与 J 行。S 行给公开敌方玩家、类型和显示秒数。J 行给量化后的 x、y、z。每个视图最多 1,024 条 S、8,192 条 J，仍受 1,048,576 字节总上限约束。超出容量终止投影并报错，不截掉候选或按命中概率筛选。字段见 [VR1](../protocol/generated/vr1.md)。

`trace-views-v1` 提供 `verify --config FILE --replay FILE --trace-views SEAT`，座位从 0 计数。每个决策前状态以 `VR FRAME LENGTH` 行和 LENGTH 字节的 VR1 数据输出。`review-v2` 提供 `--review-frame N` 的精确快照和 `--review-snapshots FILE` 的配套事件文件。所有输出在校验通过后使用，详见 [trace](trace.md) 和 [复盘](agent-review.md)。
