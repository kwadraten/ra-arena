# C# 平台与 Lua Bot

.NET 8 编排器默认启动 `ra-arena-vera`，由一个无头 VERA 进程模拟两席并判定胜负。`--engine cncnet` 切换到 Windows 上的原版 YR 1.001。两者共用 Lua SDK：Lua-CSharp 0.5.8 在**每 bot、每场独立的工作进程**里解释脚本，不进入游戏地址空间。

## 使用

从项目根目录运行。正版游戏目录按 `--game DIR` > `RA_ARENA_GAME_DIR` > `RA2_DIR` > 项目根目录 `arena.local.json` 的 `gameDir` 查找。先用 Rust 1.98.0 构建主机；仅观战需要构建 viewer：

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
cargo build --release --locked -p ra-arena-vera
cargo +1.98.0 build --manifest-path third_party/vera20k/Cargo.toml --locked --profile fast -p vera20k --features arena --bin ra-arena-viewer
dotnet restore dotnet/Arena --locked-mode
dotnet build dotnet/Arena -c Release --no-restore
dotnet run --project dotnet/Arena -c Release --no-build -- self-test
dotnet run --project dotnet/Arena -c Release --no-build -- run --mode spectate --config examples/lua-full.json --round 1 --out runs/lua-full-watch
dotnet run --project dotnet/Arena -c Release --no-build -- run --mode headless --config examples/lua-arena.json --out runs/lua-score
```

`--round N` 只执行指定轮次；省略则运行整个赛程。Lua 对战两两循环，同一种子换边。`--out` 必须是新目录。停止赛事用终端 `Ctrl+C`。出分文件为 `results.jsonl` 和 `standings.json`，胜/和/负为 3/1/0 分，超时或引擎无法确认不判胜。非法 Lua 回复、异常或用尽预算判弃权。`manifest.json` 记录后端、计时、版本及可用的指纹。

VERA 的 `headless` 只启动主机；`spectate` 以实时速度生成 `live/round-N.jsonl` 并启动独立 viewer。观战器可切换全图或本方迷雾，不可下令，启动失败或退出不影响计分。默认查找项目根目录的 `target/release/ra-arena-vera` 和 `target/fast/ra-arena-viewer`（Windows 加 `.exe`），也可显式指定 `--vera-host FILE`、`--vera-viewer FILE`。正常结束（含帧上限）生成 `replays/round-N.json`，可用 `ra-arena-vera verify --replay FILE` 校验；如果对局因 Lua 弃权提前终止，则没有完整回放。观战器操作见[观战器指南](vera-viewer.md)。

### 对局配置与时长

`rules: "full"` 开基地，`unitCount: 0` 表示没有额外起始部队。完整模式默认启用 Short Game，可设置 `shortGame: false` 关闭。`rules: "tactical"` 不开基地，默认四个起始单位。VERA 未选图时仍用 `XMP02T2.MAP`。

### 内置地图别名

两个后端都支持 `--map ice|b2|plot` 或配置中的 `"map": "ice"` 等写法，不区分大小写。优先级为 `--map` > `map` > `veraMap`；`veraMap` 在 CnCNet 上仅接受下表的别名。也可直接指定地图文件（命令行相对于当前目录，配置项相对于配置文件）；VERA 另外接受零售图文件名。显式设置的 `waypoints`、`rally` 优先于地图默认值。出生点编号从 0 开始，坐标为 YR 逻辑格 `(X,Y)`。

| 别名 | 地图 / 文件 | `[Map] Size`（可玩 `LocalSize`） | 默认 1v1 出生点 | 默认集结点 |
| --- | --- | --- | --- | --- |
| `ice` | 冰天雪地 / Heck Freezes Over, `XMP32S8.MAP` | 90×110（84×90） | 0 `(39,82)` 对 6 `(146,76)`（原图 8 个点） | `(100,100)` |
| `b2` | 正式锦标赛地图 B / Official Tournament Map B, `XTN04T2.MAP` | 85×92（81×80） | 0 `(89,124)` 对 1 `(93,58)` | `(88,88)` |
| `plot` | 每人一小块地（`YiKuaiDi.yrm` 版本） | 50×54（42×48） | 0 `(32,54)` 对 4 `(68,47)`（原图 8 个点） | `(52,52)` |

`ice`、`b2` 无需另找地图：VERA 直接从授权素材加载；CnCNet 用同一个 `ra-arena-vera` 程序从已 staging 的 `multimd.mix` 读取并将原字节写入每席 `spawnmap.ini`（可用 `--vera-host FILE` 指定解包程序）。两个后端均记录 SHA-256。若想手动导出，例如审核地图，可执行 `target/release/ra-arena-vera retail-map --name XTN04T2.MAP --out runtime/b2.map`。本机 `langmd.mix/MISSIONSMD.PKT` 中 `[XMP32S8]` 的 `DESC:MP32S8` 在 `RA2MD.CSF` 中为「冰天雪地（2-8）」；标准战 `[XTN04T2]` 的 `NAME:TOURNEY5` 为「正式錦標賽地圖 B（2）」，[社区攻略](https://www.uc129.com/zhanshu/1.006/21180.html)称它为 B2，不是 Lake Blitzen 或巨富模式的 `XTN04MW`。

`plot` 不是零售图，地图字节不随仓库分发。请从[玩慈利网的「红警一小块地地图.zip」](https://www.wancili.com/thread-78990-1-1.html)解出 `YiKuaiDi.yrm` 保存为 `runtime/maps/YiKuaiDi.yrm`；目录可自行建立。别名校验 SHA-256 `e5b375fd96078566ca689e3327f6419cbe2968637447531ee3089320803f4821`，不认同帖的「有矿」版及其他同名改图。想测试其他版本请直接指定文件并自行配置规则。

此版没有触发器。`[GACNST]`、`[NACNST]`、`[YACNST]` 设 `SpySat=yes`、`Radar=yes`；基地车初始为收起状态，只有本地视野，展开为建造厂后本席揭开地图，最后一个有效卫星来源消失时重置本席黑幕。原图的 `[SpecialFlags] FogOfWar=no` 不是全图开关；`plot` 别名在双方启动配置也默认关闭灰雾（黑幕仍启用）。请在 `rules: "full"` 下体验此机制；战术模式没有初始基地车，完整模式默认启用 `mcvRedeploy`。Lua 的 `sell` 是出售，不是收基地车的命令。无灰雾时，可见的远处目标正常出现在 API 里；仍然禁止隔着黑幕、敌方裂缝发生器或隐形机制取目标。

在此版地图的 0 / 4 号点实测，VERA 和原版 YR 的两席均从 121 个可见逻辑格变为 3,735 个；展开后双方可见远处敌方建造厂。VERA 回归测试通过原生模拟的收基地车事件验证本席失去敌方目标且无法继续下令攻击，另一席仍为 3,735 格；原版 CnCNet 桥实测用出售移除建造厂（跌至约 205 格），没有把出售当成收车。冰天雪地的原始出生点在两个后端都可启动；VERA 可能需要先移动基地车再展开，不能保证开局原地可部署。

对局示例：[冰天雪地](../examples/maps/ice-iron-vs-brutal.json)、[B2](../examples/maps/b2-iron-vs-brutal.json)、[每人一小块地](../examples/maps/plot-iron-vs-brutal.json)。例如：

```powershell
dotnet run --project dotnet/Arena -c Release -- run --config examples/maps/b2-iron-vs-brutal.json --out runs/b2-vera
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config examples/maps/b2-iron-vs-brutal.json --out runs/b2-yr
```

配置好零售路径后可运行 `cargo test --release -p ra-arena-vera --test retail catalog_retail_maps -- --ignored`；放入上述社区图后再运行 `cargo test --release -p ra-arena-vera --test retail plot_spy_sat -- --ignored`。

完整模式默认一局最多约 10 分钟游戏时间：`maxGameMinutes`（整数 1–60）乘以 60 再乘逻辑帧率。战术模式缺省保留 4500 帧；也可显式设置分钟数。旧配置的 `maxFrames`（30–216000）仍有效，两者都填时以 `maxFrames` 为准，两个值仍须各自合法。

| 引擎 / 模式 | `gameSpeed: 0` | 1 | 2 | 3（默认） | 4 | 5 | 6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| VERA（不使用 `gameSpeed`） | 45 | 45 | 45 | 45 | 45 | 45 | 45 |
| YR 1.001 双 bot（LAN） | 60 | 45 | 30 | 20 | 15 | 12 | 10 |
| YR 1.001 对内置 AI（遭遇战） | 不限速（按 60 换算） | 60 | 30 | 20 | 15 | 12 | 10 |

表中单位为逻辑帧/游戏秒。VERA 用主机的整数回放时钟（`tickMs: 22` → 45 Hz，见 [P0 §3](vera-p0.md#3-回放和步长--verified)及 `engines/vera/host/src/config.rs` 的 `hz()`）。[CnCNet Spawner](https://github.com/CnCNet/yrpp-spawner/blob/v0.0.0.17/src/Spawner/Spawner.cpp#L232) 使用 `spawn.ini` 的速度档，并根据人类席位数选择 LAN 或遭遇战。YR 多人档位见 [VERA 对原版 `PreCalcFrameRate` 的移植](../third_party/vera20k/src/net/lockstep.rs)；遭遇战档位见 [Phobos 的原版计时换算](https://github.com/Phobos-developers/Phobos/blob/develop/src/Misc/Hooks.Timers.cpp)。遭遇战速度 0 没有固定帧率，Arena 以最快固定档的 60 fps 作为换算基准，不代表实测速度。

`matchSeconds`（5–28800）是独立的墙钟保护，不是游戏秒。省略时，YR 按有效帧上限 ÷ 当前帧率 × 1.5（向上取整），再加 `loadSeconds` 作为余量；等候就绪仍受单独的 `loadSeconds` 约束。VERA 从启动主机开始计时，默认取 30 分钟与「有效游戏秒 × 3（向上取整）+ `loadSeconds`」中的较大者；帧锁定模式不必按实时跑，bot 的每步 CPU/墙钟预算仍单独执行。超时不是和局，不计分；VERA 墙钟超时没有完整回放。

`manifest.json` 的 `matchLimits` 记录分钟设置、有效帧上限、有效墙钟上限、帧率和速度档（VERA 的档位为 `null`）。`results.jsonl` 保留各席的 `frames`，另记 `gameTimeFrames` 和 `gameTimeSeconds`。YR 从首次同时读到参赛席的进行中快照起，以较慢一席的已观察帧计时；VERA 从帧 0 计时。

### CnCNet 兼容后端（Windows）

`engine/p1` 和 `engine/p2` 仍有独立的对局配置、命令、观测和日志，但静态游戏资源通过硬链接复用 `runtime/yr`，无需再为两席各存约 0.66 GiB。桥和可选的 `rulesmd.ini` 每次运行保留一份快照，两席共享。如果 `--out` 在另一卷，两席优先共享目标卷上的一份副本；不支持硬链接时才按席复制。硬链接下各路径显示的文件大小仍相同，不代表实际存了多份。不要就地修改 `runtime/yr` 或席位目录中的共享文件；升级游戏素材时请 `stage` 到新目录。

用 `--engine cncnet` 选择。两席原版 YR 在 `127.0.0.1` 上对战；`headless` 用隐藏桌面，`spectate` 显示只读原版 P1 窗口。完整模式默认 `runtime/reference-map.dat`，战术模式默认 `runtime/native-duel.dat`。需要支持 `YR1 v6` 的 `ArenaBridge.dll`。`--runtime`、`--bridge` 只用于 CnCNet。大批量下单（超过 16 条）建议 `intervalFrames ≥ 24`，优先用 32；桥可能跨多帧入队，收到整批 ACK 后才允许下一步。

### 多席对战（VERA）

VERA 后端支持一局 2–8 席，上限取地图允许的出生点数（`ice`、`plot` 为 8，`b2` 为 2）。同一 bot 可占多个席位，各席独立启动 worker、互不共享视野与记忆；也可混入任意数量的内置冷酷 AI（`native-brutal`），需 `rules: full`。CnCNet 原版后端仍只支持两席。

- `lineup`：逐席列出 `{ "bot": 名称, "side"?: 国家, "team"?: 0–3, "waypoint"?: 0–7 }`。`bot` 须为 `bots` 中的名称或 `native-brutal`。内置 AI 席自动排到所有 bot 席之后（席号随之确定）。
- `players`：席位数 2–8，或 `"max"` 取地图上限；`lineup` 不足的席位由 `fill`（bot 名称或 `native-brutal`；只配置一个 bot 时可省略）补齐。
- `teams`：2–4，把未显式指定 `team` 的席位按席号轮流分队；不设则各自为战。同队开局结盟，同队存活到最后即全队获胜，每名获胜席各得 3 分。
- 未指定 `waypoint` 的席位依次取 `waypoints` 与地图其余出生点；`repeats` 大于 1 时在这些出生点之间轮换。同一 bot 多席时主机席名依次为 `名称-1`、`名称-2`…，记分仍汇总到该 bot。
- 一席 bot 出错只判该席负；两席以上不因此判其他席获胜。`results.jsonl` 的 `bots`、`waypoints`（及组队时的 `teams`）按 `p1`…`pN` 列出，`winners` 列出组队获胜的全部席位。`video --lock-seat`、导演脚本 `view` 支持 `1..8` / `p1..p8`。

```powershell
# 每人一小块地 8 人 Iron 混战
dotnet run --project dotnet/Arena -c Release -- run --config examples/maps/plot-iron-ffa.json --out runs/plot-ffa
# 2 Iron 组队对 2 冷酷 AI
dotnet run --project dotnet/Arena -c Release -- run --mode spectate --config examples/maps/plot-iron-2v2-brutal.json --out runs/plot-2v2
```

### 对抗内置冷酷 AI

使用 [Iron](../bots/iron.lua) 和 [VERA 冷酷遭遇战配置](../examples/iron-vs-brutal.json)；原版 YR 用 [CnCNet 配置](../examples/lua-brutal.json)。设置 `nativeAiSide` 时，`rules` 必须为 `full`，`bots` 只填一个外置参赛 bot：单文件 Lua、多文件 Lua 或可信的可执行 bot（包括封装 bot）均可，见[参赛配置](#参赛配置多文件与封装)。`side` 为该 bot 的国家索引，`nativeAiSide` 为引擎内置冷酷 AI 的国家索引。`repeats` 大于 1 时交替换出生点。外置 bot 始终是 P1，内置 AI 始终是 P2（记分名 `native-brutal`），不为 P2 启动 bot 进程。只有至少一场经验证的 P1 胜利，遭遇战命令才返回 `0`，否则返回 `2`。

```powershell
dotnet run --project dotnet/Arena -c Release -- run --engine vera --config examples/iron-vs-brutal.json --out runs/iron-vs-vera-brutal
.\target\release\ra-arena-vera verify --replay runs/iron-vs-vera-brutal/replays/round-1.json
```

VERA 可直接从零售素材载入 `PCOFDUNE.MAP`，以帧锁定模式运行，无需桥接 DLL。内置 AI 为 `Hard`（原版难度索引 0）；零售 `[General] MultiplayerAICM=400,0,0` 在初始部队生成后一次性给 Hard AI 增加当时余额的 400%。示例中 Iron 开局 10,000，AI 加 40,000 后开局 50,000；编排器不另发补贴。VERA 的 AI 在重放时由其模拟重新计算，不保证与原版 YR 行为或战绩完全一致。VERA 主机从模拟核对 P2 是非人类、非命令驱动的 Hard AI，且不存在第三个非被动房屋；证明只经 `RESULT` 传给裁判，见[协议](vera-protocol.md#消息及确认)。`--mode spectate` 用 VERA viewer 跟随回放。

内置 AI 还沿用引擎的非人类生产规则：零售 `CanBuild` 的 AI 分支不检查普通建造前置条件和数量上限，但具体生产路径仍有各自的限制，也仍需支付生产费用。这不是 Hard 独有的资金补贴。`nativeBrutalVerified` 证明对手身份和难度，不保证地图或规则未被修改。

#### CnCNet / 原版 YR

Iron 使用法国开局快攻：单矿、电厂、兵营、战车工厂，不等高科技。首批灰熊和军犬先出击，然后视资金和电力补一至两门前沿巨炮。宏观只安排生产、集结点和进攻方向；每辆坦克分别选目标、攻击移动或脱离集火，每条狗在坦克前方走侧翼、掩护装甲，并择机扑步兵。普通 IFV 在坦克后方优先防空和反步兵；工程师能搭乘 IFV 后，维修车留在后方修受损坦克，避免拆掉仅有的防空火力。

这版 Iron 的战术调度每次读到新快照时给各单位的动作建议打分，自行选择最多发一条原生命令。`intervalFrames: 1` 不跳过新快照；原生桥仍约每 100 ms 发布一次。短冷却和执行状态记忆用于减少打断进行中的射击、移动。

示例搭配《Little Piece of Dune》，即本机授权素材 `multimd.mix` 内未经修改的 `PcOfDune.map`，本地副本为 `runtime/little-piece-of-dune.map`。换机器时可从自己的游戏素材提取该文件，或用 `--map` 指向提取件。此配置为法国对德国、10,000 开局资金、零额外起始部队的 1 对 1 短遭遇战，不开超级武器、箱子或基地车回收。

旧法国巨炮方案保存在 [`iron-cannon.lua`](../bots/iron-cannon.lua)，不作为快攻版的成绩。带维修车的快攻已有原生登车和维修记录（`runs/iron-france-combined`），但该场超时，尚无冷酷胜局。

```powershell
cmd /d /c native\build.cmd
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --mode headless --config examples/lua-brutal.json --map runtime/little-piece-of-dune.map --round 1 --out runs/iron-vs-brutal
```

换用 `--mode spectate` 可观看原版遭遇战窗口。两个后端都在 `results.jsonl` 中以 `nativeBrutalVerified: true` 表示裁判确认本局确有一名冷酷 AI；只有同时出现 `status: "finished"` 和 `winner: "p1"` 才算外置 bot 胜利。超时不计胜。凭证状态也写入 `manifest.json` 的 `skirmishProofs`，VERA 还提供 `nativeAiProof` 详情。两端都只向 bot 传本席合法视野，不会把裁判核对的对手信息交给 bot。对照原版结果时，用未覆盖 `rulesmd.ini` 的游戏素材及未改科技、经济和生产数值的地图。

### 运输实机验证

```powershell
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config tests/live-transport.json --map runtime/little-piece-of-dune.map --round 1 --out runs/transport-check
& ./tests/New-SdkTechMap.ps1 -Out runtime/sdk-transport-coast.dat
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config tests/live-transport-modes.json --map runtime/sdk-transport-coast.dat --round 1 --out runs/transport-modes-check
```

前者在真实引擎检验工程师登上 IFV、修复受损坦克和下车；后者用海岸测试图检验夜鹰直升机和两栖运输。两个脚本只在观察到所需效果后才卖掉基地结束对局，因此测试对手 `idle` 的原生胜利是夹具结束信号，不是冷酷 AI 成绩。

IFV 实机验证已通过，见 `runs/lua-transport-live/results.jsonl` 和该轮 `engine/p1/arena-native.log`。

### 换机器部署

换机器时，准备有授权的 YR 1.001 游戏。`upstream` 从官方 GitHub Releases 下载 [CnCNet Spawner v0.0.0.17](https://github.com/CnCNet/yrpp-spawner/releases/tag/v0.0.0.17)（非加固）、[SyringeEx v0.1.0.4](https://github.com/Phobos-developers/SyringeEx/releases/tag/v0.1.0.4) 和 [cnc-ddraw v7.1.0.0](https://github.com/FunkyFr3sh/cnc-ddraw/releases/tag/v7.1.0.0)，校验 SHA-256 后仅提取所需的三个文件。已有原始压缩包时，可加 `--archives DIR` 离线校验和解包，文件名为 `spawner.zip`、`syringe.zip`、`ddraw.zip`。`upstream` 和 `stage` 的输出都必须是新目录。

在项目根目录运行以下命令，把示例路径改为实际安装目录。`stage` 按 `--game DIR`、环境变量 `RA_ARENA_GAME_DIR`、环境变量 `RA2_DIR`、项目根目录下 `arena.local.json` 的 `gameDir` 字段依次查找。若希望保存本机配置，可将 [`arena.local.example.json`](../arena.local.example.json) 复制为 `arena.local.json` 后修改 `gameDir`。`duel-map` 默认从前一步复制的 `runtime/reference-map.dat` 生成对战地图。

```powershell
$env:RA_ARENA_GAME_DIR = 'D:\Games\YR'
dotnet run --project dotnet/Arena -c Release -- upstream --out runtime/upstream
dotnet run --project dotnet/Arena -c Release -- stage --out runtime/yr
[IO.File]::Copy((Join-Path $env:RA_ARENA_GAME_DIR 'mp.dat'), "$PWD\runtime\reference-map.dat", $false)
dotnet run --project dotnet/Arena -c Release -- duel-map --out runtime/native-duel.dat
cmd /d /c native\build.cmd
```

引擎桥是原生 YR 适配器，不是 bot SDK；编写 Lua bot 不需要 Visual Studio C++ 工具，也无需自己重建游戏桥。

## Bot 查询 API

脚本返回一个 `function(api)`。每次从冻结的本方状态按需查询，返回 `api.actions()` 给出的 id、`api.order()` 生成的请求字符串，或由两者组成的稠密数组。返回 `"wait"`、`nil`、`false` 或空数组表示等待；数组内不使用 `"wait"`。由 `intervalFrames` 控制决策间隔。Lua 不需要处理任何传输协议。

| 调用 | 返回 |
| --- | --- |
| `api.tick()` / `api.frame()` | 决策编号 / 本席引擎帧号 |
| `api.log(...)` / `print(...)` | 写本席调试日志，不返回值。只在选中的公开 Lua trace 中保存；每步 4 KiB、每局 1 MiB，截断有标记。开局、未选中、隐藏或封装 bot 的日志丢弃。见 [Bot Trace](trace.md) |
| `api.rally()` | 赛前公开集结点，`{x, y}` |
| `api.units()` / `api.buildings()` | 本方对象数组；字段 `id`、`x`、`y`，此外可带 `category`、`type`、`health`。`health` 是以 5% 为单位的血条比例，不是精确 HP。SDK v4 中已载入本方工程师的 IFV 另有 `mode = "repair"`；本方矿车非空载时另带整数 cargo（VERA 为矿捆数，原版 YR 桥为 Storage 体积单位），与原版侧边栏矿斗同源；原版桥空载省略、VERA 空载报 0，未协商时字段整体缺席，使用方必须容忍其不存在。VERA 中可驻军的本方建筑另带 `occupants`（当前驻军数）和 `capacity`（容量） |
| `api.economy()` | 本方 `{credits, powerOutput, powerDrain}`；没有扩展桥数据时为 `nil` |
| `api.terrain()` | 本席当前可见格子的 `{x, y, kind}` 数组。支持彩矿投影的 YR 桥或 VERA 主机可额外给 `kind == 5` 的彩矿格标 `gems = true`；缺字段表示没有彩矿证据，仍按普通矿处理。VERA 还会给格子标 `object`（该格第一个地形对象的类型，如 `TREE01`、矿树 `TIBTRE01`）和 `overlay`（墙、桥面、岩石、箱子等非资源覆盖层类型）。受输出上限约束，不是整张地图 |
| `api.enemies()` / `api.enemy(id)` | 本席当前可辨认的敌方对象。字段 `id`、`x`、`y`、`category`、`type`、`health`；类别为 `building`、`infantry`、`vehicle`、`aircraft`、`naval`，查不到返回 `nil` |
| `api.neutral_buildings()` | 当前可见、可占领或可驻军的中立建筑（如油井、民房），字段同 `api.enemies()`，别名以 `n` 开头，不进入敌军列表。VERA 中可驻军建筑另带 `capacity`；敌方建筑同样带 `capacity`，但不提供他方驻军数 |
| `api.unit(id)` | 找本方当前快照中可查到的单位或建筑；未知对象返回 `nil` |
| `api.production()` | 本方队列记录 `{category, type, progress, state, queued}`。类别为 `building`、`defense`、`infantry`、`vehicle`、`aircraft`、`naval`；`progress` 是 0–100 的整数。`state` 为 `building`（在制）、`paused`、`ready` 或 `queued`；`queued` 是该型号额外排队的件数，不含在制品 |
| `api.actions()` / `api.actions(kind)` | 本步可提交的候选，不带参数则都返回。字段 `{id, kind, unit?, x?, y?, type?, category?, target?}` |
| `api.limits()` | `{maxOrdersPerStep,maxCellCoordinate}`；两个后端配置默认 128（1–128）；坐标上限 511 |
| `api.order(kind, actor [, target])` | 造本步请求字符串；执行者为本方别名，目标为 `{x,y}`、对象别名或省略；不支持的能力／参数形状返回 `nil`。成功造字符串不代表该目标合法 |
| `api.superweapons()` | `{type,target}` 数组，目标为 `cell` 或 `none`，使用 `type` 代替普通 actor 调用 `api.order("superweapon", type, …)` |

动作主流程：

运输会合时，`api.actions("board")` 给出的当前候选才是乘员上车指令。不能用 `api.order("enter", 乘员, 运输车)` 代替；`enter` 的友方目标是建筑。若运输车要停车，应在其能力允许时构造 `api.order("stop", 运输车)`。持续刷新移动命令可能使它一直处于行驶状态，即使画面上几帧都没换格，此时不会产生登车候选。

| 动作 | 意义 |
| --- | --- |
| `deploy` | 部署符合原生条件的本方基地车或单位，以实际提供的候选为准 |
| `produce` / `hold` / `resume` / `cancel` | 开始或追加生产、暂停、恢复、取消；`type` 是规则 ID（如 `GAPOWR`），`category` 是生产类别。开工先看 `api.actions("produce")` 给出的当前可生产型号 |
| `place` | 放置已造好的建筑。`type`、`x`、`y` 来自引擎验证过的候选，不保证穷举所有格子 |
| `repair` / `sell` | 开始修理受损且未在维修的本方建筑 / 出售符合条件的本方建筑 |
| `harvest` | 向满足原生采矿动作条件的可见格下令 |
| `move` / `attack_move` / `attack` | 移动、攻击移动、对当前可见敌方别名攻击 |
| `force_attack` | 原生 Ctrl 强制攻击。`target` 存在时是对象别名，可包括本方对象；否则是可见地格 `x,y`。只枚举单位附近的候选；常规敌方攻击仍选 `attack`，不重复列出 |
| `disguise` / `infiltrate` | 间谍伪装成当前可选敌方步兵 / 渗透当前可见、由对手拥有且原生允许渗透的建筑 |
| `capture` / `engineer_repair` | 工程师占领合法敌方或中立建筑 / 进入受损的本方建筑进行维修；后者不同于建筑扳手 `repair` |
| `board` / `unload` | 进入本方运输载具 / 原地执行原版卸载。地面、水上、空中运输不按型号做白名单，乘员限制、容量和卸载条件由原版光标及引擎判断 |
| `repair_vehicle` | 维修 IFV 修理可见的本方受损载具；`unit` 是维修 IFV，`target` 是本方载具的别名 |
| `wait` | 本步不下令 |

动作 id 和请求只在当前决策步有效，不要缓存后复用。超过已声明的上限、同一单位或建筑多次下令、同一生产类别多次下令或非法／过期请求均判弃权。每席每步也只允许一项超武操作、同一墙格只允许一次出售。已验证的指令按数组顺序处理，若因前一条指令失效则只丢弃，不判违规。输出 `ordersPerStep` 按席统计提交条数直方图（不等于引擎接纳或产生效果）。

### 扩展动作与后端差异

| 操作 | VERA（VR1 v6） | 原版 YR（YR1 v6） |
| --- | --- | --- |
| `stop`、`scatter`、`guard` | 参数化；警戒可用自身、可见格、本方对象 | 同样的请求形式；对象警戒使用下单时对象附近的可见合法格作固定警戒点，不跟随对象 |
| `move`、`attack_move` | 支持可见格和对象，保留原有采样候选；对象攻击移动须为合法敌方目标 | 同样的请求形式，按原版光标检查 |
| `set_rally`、`primary_factory` | 参数化，限本方工厂 | 同样的请求形式 |
| `enter`、`garrison`、`plant_c4`、`recycle` | 参数化，仅合法建筑；`enter` 不等于 `board` | 同样的请求形式，按原版光标检查 |
| `sell_wall`、`detonate` | 枚举候选；限本方墙、附着的本方炸弹 | 同样的候选形式；手动引爆仍受地图规则限制 |
| `unload`、`deploy` | 沿用候选，增加碉堡弹出和额外部署单位 | 同样的候选形式 |
| `superweapon` | 对局须启用超武且武器已就绪；见 `api.superweapons()`。`cell` 目标须可见，`none` 不传格；stock 超时空须在不同决策步选源、选目的格 | 同样的请求形式；超时空选源期间独占本席超武通道，分项验证见 [YR 验收](yr-p5c-validation.md) |
| `power_toggle`、`set_archive`、付费超武 | 默认关闭；`set_archive` 可显式启用，断电和付费另需实际加载 Ares 规则；stock 启动不因此切到 Ares | `set_archive` 可显式启用；stock YR 拒绝 Ares 断电和付费开关 |
| 计划模式／任意路径点 | 不提供 | 不提供 |

`unit.capabilities`（建筑同样适用）列出本步可构造的请求形式：`move_target` 对应 `api.order("move", id, targetId)`，`guard_cell` 对应 `api.order("guard", id, {x=…,y=…})`，`guard_target` 和 `attack_move_target` 同理。坐标不受采样半径限制，但只能指向当前可见可玩的地格；建议从 `api.terrain()` 或候选选择。能力只授权执行者和形状，主机仍会检查具体目标及游戏状态。对象只能使用本步别名。

上表是两个后端的 SDK 总表。VERA 的映射见[主机协议](vera-protocol.md#动作与限制)，移动单位由主机自动出厂。VERA 敌方血量按 5% 向下取整，己方 Lua 血条按 5% 四舍五入，建造进度从引擎的 0–54 步截断换算。两后端的迷雾与动作候选可能不同；脚本应以本步的 `api.actions(kind)` 为准，空数组不算错误。

原版 YR 选中超时空源格后，在确认前 `api.superweapons()` 可能为空，确认后只会列出 `ChronoWarpSpecial`，直到完成或等待超时。VERA 在等目的格期间仍可列出其他就绪武器；可移植 bot 应每步重读列表，并优先完成正在进行的超时空传送。两个后端的 `none` 均用 `api.order("superweapon", type)`，不能提供坐标；`none` 不代表全图效果。原版事件仍需要地格，桥选取本方第一个合法可见建筑格，不保证与 VERA 的作用位置或效果范围一致。

### 比赛反漏洞规则

| 禁止行为 | Arena 执行规则 |
| --- | --- |
| 自偷 | 间谍渗透只允许敌方建筑；命令提交时检查一次，间谍抵达、引擎发放收益前再检查当前归属。中立、本方和盟友建筑都不会发放渗透收益 |
| 假卖基地 | 关闭建造厂回收成基地车（`MCVRedeploy=No`），不提供撤销出售，并阻止对出售中的本方建筑提交维修或对象强攻；正常出售不禁用 |
| 自冷冻 | 不对本方或盟友应用时空冷冻；原生生效点再次判定双方归属。避免绕过对象检查，对地强制攻击不开放时空武器；对敌冷冻保留 |
| 基地车卡出地图、卡空气墙 | 目标格和建筑地基须通过原生可玩区域检查，基地车移动目的地额外留一格边缘缓冲；同时封住假卖产生幽灵建筑的入口。超时不作为有积分的平局 |

这些限制用于 Arena 的受信地图及 Lua 接口，不宣称修复原版引擎或任意自定义地图里的所有卡位问题。

```lua
return function(api)
  local deploy = api.actions("deploy")
  if deploy[1] then return deploy[1].id end
  for _, action in ipairs(api.actions("place")) do
    if action.type == "GAPOWR" then return action.id end
  end
  local money = api.economy()
  local has_power = false
  for _, b in ipairs(api.buildings()) do
    if b.type == "GAPOWR" then has_power = true end
  end
  if not has_power and money and money.credits >= 800 then
    local building = false
    for _, item in ipairs(api.production()) do
      if item.type == "GAPOWR" then building = true end
    end
    if not building then
      for _, action in ipairs(api.actions("produce")) do
        if action.type == "GAPOWR" then return action.id end
      end
    end
  end
  local attacks = api.actions("attack")
  if attacks[1] then return attacks[1].id end
  return "wait"
end
```

Bot 可以在自己的 Lua 闭包里保存上一帧观测。黑幕、迷雾、隐形（包括仅显示探测提示）、伪装、中立对象不进入敌军列表；再次出现的敌军可能得到新别名，不能按过去的别名追踪雾中单位。不能直接按引擎指针、原始对象 ID 或任意坐标查询。原生桥会重新校验队列、放置、所有权和目标可见性；不把失败的内部原因返回给 bot。

## 参赛配置、多文件与封装

参赛名单通过 `--config` 的 `bots` 字典填写，路径相对于配置文件：

```json
{
  "bots": {
    "rush": "bots/rush.lua",
    "team": { "kind": "lua", "path": "bots/team", "entry": "main.lua" },
    "sparring": { "kind": "exe", "path": "sparring/iron.exe" }
  },
  "trustedBots": true
}
```

- 字符串仍表示单个 `.lua`。目录 bot 可以用 `require("lib.util")` 加载启动时读入内存的同目录模块，也可以提供 `bot.json`。完整规则及旧版单文件 `pack` 工具见[多文件 Lua bot 规范](multifile-bot.md)。
- `kind: "exe"` 包括独立实现 [Bot 进程协议](bot-protocol.md) 的程序，及 `RaArena seal --bot FILE_OR_DIR --out FILE` 封装的 Lua bot。Arena 不为原生程序提供 Lua 沙箱，**只执行可信二进制**。需要可信配置的 `trustedBots: true` 或 `run --allow-exe-bots`。构建 stub、封装与权限配置见[陪练部署指南](sparring-deployment.md)。
- 默认保存公开 Lua 的源码快照到输出的 `bots/`。对象写法的 `"hidden": true` 禁止复制源码并将弃权诊断简化为类别；`exe` 默认如此，不能关闭。manifest 不记录 bot 路径或参数，只记录名字、类型、版本（若提供）及内容哈希。Worker 的 Lua 快照通过 stdin 传递，不在工作进程命令行中。隐藏不改变原始源码的读取权限。

`scenarioSeed` 可选，用于固定引擎初始种子；不填则由赛事种子派生，同一组换边赛仍共用一枚种子。参见[完整对局配置](../examples/lua-full.json)、[经济 bot](../bots/economy.lua)、[压制 bot](../bots/pressure.lua)。

## CnCNet 实机验收

```powershell
dotnet run --project dotnet/Arena -c Release --no-build -- run --engine cncnet --mode headless --config tests/live-contact.json --round 1 --out runs/check-contact
& ./tests/New-SdkTechMap.ps1 -Out runtime/sdk-tech-map.dat
dotnet run --project dotnet/Arena -c Release --no-build -- run --engine cncnet --mode headless --config tests/live-tech.json --map runtime/sdk-tech-map.dat --round 1 --out runs/check-production
& ./tests/New-SdkSpecialMap.ps1 -Out runtime/sdk-special-test.dat
dotnet run --project dotnet/Arena -c Release --no-build -- run --engine cncnet --mode headless --config tests/live-special.json --map runtime/sdk-special-test.dat --round 1 --out runs/check-special
```

- 近距对局验证了敌军别名查询与直接攻击；`contact` 通过原生 YR 获胜。没有视野证明的敌军及其攻击候选会被裁掉，别名刷新与拒绝旧动作由 `self-test` 覆盖。
- 生产探针在复制的沿海测试图验证六条队列：部署 `AMCV`，落地电厂、矿场、兵营、战车工厂、机场、船厂和机枪碉堡，实际生成 `E1`、`MTNK`、`ORCA`、`DEST`。测试图只为缩短验收调了建设时间、基地视野和船厂落点，正常对局不加载这些调整。
- 已在另一次原生对局验证暂停、恢复、取消及 P1 的只读原生观战窗口。生产探针对战空闲脚本，未产生胜负时退出码为 2；看 `results.jsonl` 的 `seenBuildingTypes`、`seenUnitTypes` 确认实际产物，`ordersByKind` 只统计已提交命令。
- 特殊动作探针确认 `force_attack` 对地通过原生点击、工程师成功占领中立油井、间谍伪装指令通过原生点击，以及间谍抵达敌方建筑并走原生渗透。反漏洞规则的独立单测可用 `cmd /d /c native\tests\run.cmd` 运行。

## VERA 实机验收

共用上述 Lua 脚本及从自备零售地图生成的测试图。先用 `duel-map` 生成 `runtime/native-duel.dat`，用 `New-SdkTechMap.ps1` 分别生成 `runtime/sdk-tech-map.dat` 和 `runtime/sdk-transport-coast.dat`，用 `New-SdkSpecialMap.ps1` 生成 `runtime/sdk-special-test.dat`。`live-transport` 直接使用零售 `PCOFDUNE.MAP`；其他配置的 `veraMap` 指向生成的本地文件。无需原生 DLL。

```powershell
foreach ($test in 'contact','tech','special','transport','transport-modes') {
    $out = "runs/vera-check-$test"
    dotnet run --project dotnet/Arena -c Release --no-build -- run --engine vera --mode headless --config "tests/live-$test.json" --round 1 --out $out
    & ./target/release/ra-arena-vera verify --replay "$out/replays/round-1.json"
}
```

检查 `results.jsonl` 的 `seenBuildingTypes`、`seenUnitTypes` 和 `ordersByKind`。后者仅表明提交过命令，不代表效果；两套运输夹具必须实际观察到登乘、修理（IFV 夹具）和卸载后才出售基地。特殊动作可由回放中的归属变化和抵达效果确认。无胜负的探针可能以超时结束；仍应有完整可校验回放。

P5 验收中，近距 `contact` 击败 `rush`；生产探针建造六类生产项并实际暂停、恢复和取消坦克；特殊探针占领中立油井并提交对地强攻、伪装和渗透；IFV 探针完成登乘、维修、卸载与卖空基地；海岸探针分别验证夜鹰直升机和两栖运输的登乘、卸载。两场常规 Lua 示例仍超时：`lua-full` 的订单主要是攻击移动和采矿，双方接战有限；`lua-arena` 两席都只提交攻击移动。未调整常规 bot 策略。

批量指令冒烟：用 `--config tests/live-multi.json --round 1`，`multi` 对 `idle` 在战术模式交替发送 `scatter`、`guard`、`stop`；查看 `results.jsonl` 中 `ordersPerStep`，并用 `ra-arena-vera verify --replay <输出目录>/replays/round-1.json` 复验。Rust 扩展动作实机夹具可用 `cargo test --release --locked -p ra-arena-vera --test retail extended_ -- --ignored --nocapture --test-threads=1`。超武夹具只在临时测试地图缩短充电，不覆盖安装目录的规则。

## 隔离与计时

- Lua 只能访问宿主允许的库和查询函数，没有文件、进程、网络、通用模块加载、调试或通用 CLR/反射接口。目录 bot 的受限 `require` 只能访问自己的内存快照。Lua 中的表来自本席已过滤的观测，不是 CLR 上的引擎对象。工作进程间不共享 Lua 环境。
- Windows 在放行脚本前设置 Job 的进程数与内存上限。Linux/macOS 不使用 Job，也没有等效的系统级进程数/内存配额；仍有 .NET GC 堆上限、解释器指令预算、CPU 计量与墙钟保护。VERA 无头和 Lua 工作进程不依赖 Windows 桌面 API。
- VERA 默认为 `--timing lockstep`。每步以 bot 进程的 CPU 时间裁定。`--bot-cpu-ms N` 默认继承 `botMs`（400 ms），包括反序列化、Lua 表构建、解释器、日志和 GC。可选 `--bot-cpu-bank SECONDS` 只扣超出单步额度的部分，储备耗尽判弃权。Windows 同时记录进程周期数用于诊断，判定使用以时间为单位的进程 CPU 采样，实测粒度约 15.625 ms。
- `--bot-wall-ms N` 是软墙钟线，默认取 2000 ms 与 CPU 限额四倍中的较大值。`--bot-first-wall-ms N` 给首步更多余量，默认取 4000 ms 与软墙钟两倍中的较大值。`--bot-hard-wall-ms N` 默认取 10000 ms 与首步软墙钟两倍中的较大值。CPU 合规的超软墙钟回复记为 `platform_stall`，锁步照常提交指令。整轮超过 `--max-platform-stalls N`（默认 3）或触发一次硬墙钟即判无效，退出正式排名。有效 CPU 超限仍判 bot 弃权。
- VERA 的 `--timing realtime` 将主机节流至约 45 Hz，每席目标期限为 `intervalFrames × 22 ms`。错过期限即 `WAIT`，晚到的回复或故障不改判为弃权。进程忙时不积压观测，硬墙钟会清理阻塞的 worker。主机按席同步握手，繁忙时可能慢于目标帧率。VERA 的 `spectate` 即使采用锁步决策也会节流。CnCNet 始终按原版引擎时钟运行，使用同步桥接与 CPU／墙钟保护。
- `--lua-worker auto` 默认选用已发布的 Native AOT worker。找不到它时使用 .NET JIT，在 `ready` 前用单独的 Lua 状态运行内置预热样例。预热读取固定的合成观测，参赛脚本首次收到的仍是真实首步观测。带 RID 的 Arena 发布默认启用 ReadyToRun，JIT worker 关闭分层编译和动态 PGO 以减少异步重编译。可用 `--lua-worker aot` 要求安装 AOT，或 `--lua-worker jit` 做对照。

Windows x64 发布示例。Native AOT 构建需要 .NET 10 SDK 和 Visual Studio C++ 构建工具。

```powershell
dotnet publish dotnet/LuaBotWorker -c Release -r win-x64 -o runtime/lua-workers/win-x64
dotnet publish dotnet/Arena -c Release -r win-x64 --self-contained false
```

Arena 优先查找与自身同目录的 `LuaBotWorker.exe`，然后查找项目下的 `runtime/lua-workers/<RID>/`。其他平台使用该平台的 RID 与可执行文件名。

日常调试可开 `--trace own`。剖析重负载时可用 `--no-cpu-limit`，它保留指令预算与墙钟保护，结果不计正式排名。正式评测使用同一机器级别、同一 worker 构建、锁步与 `--trace none`，固定 CPU 和墙钟限额。当前完整对局默认值为 CPU 400 ms、普通墙钟 2000 ms、首步 4000 ms、硬墙钟 10000 ms。实测依据见 [P9 性能报告](perf-report.md)。

`api.log(...)` 和 `print(...)` 在 bot worker 内执行，调用、参数构造和启用 trace 时的格式化都计入 CPU。在 `decide(api)` 内调用下面的 `log_units(api)`，开启调试时每 160 帧最多输出一次逐单位日志。

```lua
local debug_enabled = false
local last_log_frame = -160
local function log_units(api)
    local frame = api.frame()
    if not debug_enabled or frame - last_log_frame < 160 then return end
    last_log_frame = frame
    for _, unit in ipairs(api.units()) do
        api.log(unit.id, unit.x, unit.y)
    end
end
```
