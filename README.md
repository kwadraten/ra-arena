# RA Arena：红色警戒系列 AI 评测

RA Arena 默认使用基于 VERA20K 的无头裁判，另有原版 YR 1.001 + CnCNet Spawner 兼容后端（仅 Windows）。「Red Alert」和「红色警戒」为 EA 商标；本项目为非官方社区项目，与 EA 或 VERA20K 项目无隶属关系。

## 快速开始：VERA 无头评测与观战

当前入口是 .NET 8 平台，内嵌 [Lua-CSharp](https://github.com/nuskey8/Lua-CSharp)（NuGet `LuaCSharp` 0.5.8）。每个外置 bot 在独立 .NET 工作进程运行，只按需查询本席的冻结观测。基准阵容是外置规则 bot [Iron](bots/iron.lua)（无经济作弊）对引擎内置冷酷（Hard）AI（有原生经济补贴）；见[遭遇战配置](examples/iron-vs-brutal.json)和 [Lua 文档](docs/lua.md#对抗内置冷酷-ai)。原有双外置 bot 示例仍可运行。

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

`examples/lua-full.json` 从基地车开始运营；`examples/lua-arena.json` 从起始小队开始。VERA 默认地图 `XMP02T2.MAP`，可用配置的 `veraMap` 或 `--map NAME_OR_FILE` 覆盖。两后端使用同一 [Lua SDK](docs/lua.md)；见 [VERA 动作与限制](docs/vera-protocol.md#动作与限制)。

`--timing realtime` 会节流并把错过决策期限的动作当作等待。两后端均支持 `--bot-cpu-ms N`、`--bot-cpu-bank SECONDS`、`--bot-wall-ms N`；`--no-cpu-limit` 不计正式排名。详见[隔离与计时](docs/lua.md#隔离与计时)。

## CnCNet 兼容后端（Windows）

使用 `--engine cncnet`。Lua 对战通过本机 `127.0.0.1` 运行两席；也支持原版冷酷 AI 遭遇战。`spectate` 显示只读 P1 窗口，`headless` 使用隐藏桌面。`--runtime`、`--bridge` 仅适用于这个后端。安装说明见 [Lua 文档](docs/lua.md#cncnet-兼容后端windows)与[原生桥构建](native/README.md)。该后端使用公开 Spawner，不运行鸿图客户端或连接对战服务。相关历史见[联机调查](docs/hongtu.md)。
