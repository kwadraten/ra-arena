# RA Arena：红色警戒系列 AI 评测

RA Arena 支持多个红警引擎后端：VERA20K（默认，开发中，用于跨平台无头高性能评测）与原版 YR 1.001 + CnCNet Spawner（兼容后端，仅 Windows，用于接入其他平台对战）。下文介绍 YR 兼容后端。「Red Alert」和「红色警戒」为 EA 商标；本项目为非官方社区项目，与 EA 及 VERA20K 项目无隶属关系。

## C# + Lua：本机原生判分与观战

当前入口是 .NET 8 平台，内嵌 [Lua-CSharp](https://github.com/nuskey8/Lua-CSharp)（NuGet `LuaCSharp` 0.5.8）。`bots/rush.lua` 和 `bots/cohesion.lua` 无需编译，也不用解析 JSON。每个 bot 在独立 .NET 工作进程运行，只按需查询本席的冻结观测。

**不需要真实局域网。** Lua 对战在一台 Windows 机器上通过 `127.0.0.1` 运行两席；原生遭遇战则由一个 YR 实例运行 Lua 玩家和内置冷酷 AI。两种都由原生引擎执行战斗与判定胜负。无头指**不打开可见游戏窗口、不需要焦点或鼠标**，不指替换或关闭旧引擎内部渲染。

两种运行模式共用赛程和计分；`spectate` 直接显示 P1 的《尤里的复仇》原生窗口，保留玩家的战争迷雾，屏蔽手动输入。Lua 对战的 P2 在后台运行。

同卷运行时，两席通过硬链接共享 `runtime/yr` 的静态游戏资源，只保留各自的对局配置、运行状态和日志。

```powershell
dotnet run --project dotnet/Arena -c Release -- self-test
dotnet run --project dotnet/Arena -c Release -- run --mode headless --config examples/lua-arena.json --out runs/lua-score
dotnet run --project dotnet/Arena -c Release -- run --mode spectate --config examples/lua-full.json --round 1 --out runs/lua-full-watch
dotnet run --project dotnet/Arena -c Release -- run --config examples/lua-brutal.json --map runtime/little-piece-of-dune.map --round 1 --out runs/iron-vs-brutal
```

`examples/lua-full.json` 开启基地，默认从基地车开局，启用生产、建造和当前可辨认敌军查询。`examples/lua-arena.json` 保留快速战术对局。本机已准备原生桥和地图；换机器查看 [部署和 Lua SDK](docs/lua.md)，原生桥构建见 [native/README.md](native/README.md)。

换机器部署时，先指定正版《尤里的复仇》的安装目录，例如在 PowerShell 中执行 `$env:RA_ARENA_GAME_DIR = 'D:\Games\YR'`，或将 [`arena.local.example.json`](arena.local.example.json) 复制为项目根目录下的 `arena.local.json` 并修改 `gameDir`。`stage` 按 `--game DIR`、`RA_ARENA_GAME_DIR`、`RA2_DIR`、`arena.local.json` 的顺序查找，不内置默认路径。

比赛允许原生强制攻击、间谍渗透和工程师占领；自偷、自冷冻、假卖和越界卡位受 [比赛规则](docs/lua.md#比赛反漏洞规则) 限制。
SDK v4 也允许本方单位搭乘和卸载原版运输载具，以及用载有工程师的 IFV 维修本方车辆。

项目不需要 Python 或 Docker。旧版跨机席位和屏幕识别判分已退役。Arena 通过公开 Spawner 启动本机引擎，不运行鸿图客户端或连接对战服务。相关历史证据见[联机调查](docs/hongtu.md)。
