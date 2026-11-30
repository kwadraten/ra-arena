# RA Arena：红色警戒系列 AI 评测

RA Arena 默认使用基于 VERA20K 的无头裁判，另有原版 YR 1.001 + CnCNet Spawner 兼容后端（仅 Windows）。「Red Alert」和「红色警戒」为 EA 商标；本项目为非官方社区项目，与 EA 或 VERA20K 项目无隶属关系。

## 天梯评测与自测（7 人混战 Elo 天梯）

本项目旨在通过真实即时战略游戏 AI 开发，度量 LLM 与 Agent 的算法设计与工程实现能力。为避免静态题库被轻易拟合，采用《每人一小块地》（无矿柱 `plot` 与有矿柱 `YiKuaiDiOre.yrm`）**7 人混战**对抗天梯赛制，以 **50% 两两混合 Elo + 50% Bradley–Terry 模型**计算最终天梯分数：

- **评测计划与赛道优先级**：[EVALUATION_PLAN.md](EVALUATION_PLAN.md)
- **标准化评测规范与自测指南**：[docs/evaluation.md](docs/evaluation.md)
- **Lua AI 开发 API 手册**：[docs/bot-api.md](docs/bot-api.md)
- **控制变量标准化提示词**：[examples/ladder/AGENT_PROMPT.md](examples/ladder/AGENT_PROMPT.md)
- **最小入口模板**：[examples/ladder/minimal-bot/](examples/ladder/minimal-bot/)（含 `bot.json` 国家声明接口与 `main.lua`）
- **7 人混战自测配置**：[无矿柱模板](examples/ladder/sparring-plot-7p.json)、[有矿柱模板](examples/ladder/sparring-plot-ore-7p.json)（内置 `native-easy`/`medium`/`brutal` 与封装版 `iron` 陪练）

---

## 后端说明：VERA 无头评测与观战

当前入口是 .NET 8 平台，Lua bot 运行在独立的沙箱工作进程中（默认自动选择 Rust `ra-arena-lua-worker`），按需查询本席的冻结观测；目录式 bot（如 `bots/rush`、`bots/cohesion`、`bots/iron`）无需编译，也不用解析 JSON。外置可执行 bot 则通过进程协议接收同样受视野限制的观测。

基准阵容是外置规则 bot [Iron](bots/iron)（无经济作弊）对引擎内置 AI（支持 `native-easy`、`native-medium`/`native-normal`、`native-brutal` 全难度，以及多席混战/组队）；见[遭遇战配置](examples/iron-vs-brutal.json)和 [Lua 文档](docs/lua.md#对抗内置冷酷-ai)。原有双外置 bot 与多席陪练示例仍可运行。

准备自备的正版《尤里的复仇》素材、.NET 8 和仓库锁定的 Rust 1.98.0。VERA 使用一个无头进程模拟两席，不需要局域网、窗口或 GPU。游戏目录按 `--game DIR` > `RA_ARENA_GAME_DIR` > `RA2_DIR` > `arena.local.json` 的 `gameDir` 查找；参见 [`arena.local.example.json`](arena.local.example.json)。项目不分发零售素材。

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
cargo build --release --locked -p ra-arena-vera
dotnet run --project dotnet/Arena -c Release -- self-test
dotnet run --project dotnet/Arena -c Release -- run --mode headless --config examples/iron-vs-brutal.json --out runs/iron-vs-brutal
# 可选：构建桌面观战器（需要可用的窗口系统和 GPU）
cargo +1.98.0 build --manifest-path third_party/vera20k/Cargo.toml --locked --profile fast -p vera20k --features arena --bin ra-arena-viewer
dotnet run --project dotnet/Arena -c Release -- run --mode spectate --config examples/iron-vs-brutal.json --round 1 --out runs/iron-vs-brutal-watch
```

默认 `--engine vera --mode headless --timing lockstep`。主机默认从 `target/release` 查找，观战器从 `target/fast` 查找（可用 `--vera-host FILE`、`--vera-viewer FILE` 覆盖）。观战时从实时回放流观看、自由切换视角，关闭观战器不影响评分。完整回放在 `replays/round-N.json`，可用 `ra-arena-vera verify --replay FILE` 校验。详见[观战器指南](docs/vera-viewer.md)。

调试自己的 Lua bot：用 `--trace-bot NAME` 跟随换边，在 [Bot Trace 指南](docs/trace.md) 查候选和日志、离线复跑决策、定位回放帧。默认仅记录 P1 的公开 Lua；隐藏／可执行陪练不记录，正式评测建议 `--trace none`。

用 `RaArena video --auto` 或 `run --video auto` 把 VERA 回放导出为 MP4；导演脚本、自动集锦和己方迷雾锁定见[对局视频指南](docs/video.md)。

`examples/lua-full.json` 从基地车开始运营；`examples/lua-arena.json` 从起始小队开始。VERA 默认地图 `XMP02T2.MAP`，可用配置的 `veraMap` 或 `--map NAME_OR_FILE` 覆盖。两后端使用同一 [Lua SDK](docs/lua.md)；见 [VERA 动作与限制](docs/vera-protocol.md#动作与限制)。

完整模式默认一局最多约 10 分钟游戏时间，可用 `maxGameMinutes` 调整；旧配置的 `maxFrames` 优先。VERA 为 45 逻辑帧/秒；原版 YR 随速度档变化，详见[对局时长与帧率表](docs/lua.md#对局配置与时长)。

`--timing realtime` 会节流并把错过决策期限的动作当作等待。锁步用 `--bot-cpu-ms N` 和可选 `--bot-cpu-bank SECONDS` 裁定，墙钟停顿单独记录。Lua 优先使用 Native AOT worker，`--no-cpu-limit` 的比赛不计正式排名。详见[隔离与计时](docs/lua.md#隔离与计时)。

## 多文件 bot 与封装陪练

`bots` 配置使用目录式 Lua bot：`{ "kind": "lua", "path": "bots/team" }`（单文件 bot 已禁用）。目录默认入口为 `main.lua`，使用受限 `require` 从内存加载模块；详见[多文件规范](docs/multifile-bot.md)。

`RaArena seal --bot DIR --out FILE` 可用预构建 stub 封装 Lua 陪练。封装程序与其他实现 [Bot 进程协议](docs/bot-protocol.md) 的可执行程序一样，配置为 `kind: "exe"`。**只执行可信程序**：必须设置 `trustedBots: true` 或传 `--allow-exe-bots`，Arena 不提供原生沙箱。可执行 bot 和 `hidden: true` 的 Lua bot 不复制源码到输出，错误只报告类别。构建、封装与 Linux 执行权限见[陪练部署指南](docs/sparring-deployment.md)。

## CnCNet 兼容后端（Windows）

使用 `--engine cncnet`。Lua 对战通过本机 `127.0.0.1` 运行两席；也支持原版冷酷 AI 遭遇战。`spectate` 显示只读 P1 窗口，`headless` 使用隐藏桌面。`--runtime`、`--bridge` 仅适用于这个后端。安装说明见 [Lua 文档](docs/lua.md#cncnet-兼容后端windows)与[原生桥构建](engines/cncnet/README.md)。该后端使用公开 Spawner，不连接外部对战服务。

在独立的 CnCNet 客户端副本或 staged runtime 中，`RaArena online` 可把 Lua bot 接到本地单座位，用于遭遇战和经同意的私人实验。部署、恢复、拒绝规则及实测见 [CnCNet 单座位模式](docs/cncnet-online.md)。
