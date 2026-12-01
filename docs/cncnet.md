# CnCNet 兼容后端（Windows，本机）

`run --engine cncnet` 使用原版《尤里的复仇》1.001 和 CnCNet Spawner。本机可运行两席或一席对内置冷酷 AI；不是天梯复测平台，不连接外部对战服务，不提供单座位客户端接管入口。`headless` 使用隐藏桌面，`spectate` 显示只读 P1 窗口。只接受**明确选择执行的可信** `kind: "exe"` 程序，不接受 `kind: "cpp"` staging；Arena 不隔离这类程序，不要运行陌生选手二进制。协议见 [Bot 进程协议](bot-protocol.md)。该后端不提供本席 trace 或 VERA 回放。

## 安装与本机验证

在项目根目录执行。需要正版 YR 1.001 素材、.NET 8 SDK，以及用于构建 32 位原生桥的 Visual Studio C++ 工具。`upstream` 下载、校验并提取固定版本的 Spawner、SyringeEx 和 cnc-ddraw；也可用 `--archives DIR` 离线提供 `spawner.zip`、`syringe.zip`、`ddraw.zip`。`upstream`、`stage` 和 `run` 的输出均应为新目录；`--runtime`、`--bridge` 只用于此后端。原生桥细节见[桥接器说明](../engines/cncnet/README.md)。

```powershell
$env:RA_ARENA_GAME_DIR = 'D:\Games\YR' # 改成本机正版游戏目录
dotnet run --project dotnet/Arena -c Release -- upstream --out runtime/upstream
dotnet run --project dotnet/Arena -c Release -- stage --out runtime/yr
[IO.File]::Copy((Join-Path $env:RA_ARENA_GAME_DIR 'mp.dat'), "$PWD\runtime\reference-map.dat", $false)
cmd /d /c engines\cncnet\build.cmd
python tools/build-cpp-bot.py --bot examples/ladder/minimal-cpp-bot --out runtime/cpp-bots/contestant
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config examples/cncnet-vs-brutal.json --allow-exe-bots --out runs/cncnet-vs-brutal
```

从 MSVC x64 Developer PowerShell 构建公开 C++ 模板；兼容示例引用的是同一构建产物里的 `bot.exe`，不使用 staging 方式启动。只在明确准备运行自己刚构建的程序时加 `--allow-exe-bots`。`stage` 可通过 `--game DIR` 指向正版原始素材；本机对局通过 `run --runtime DIR` 选择已暂存的游戏目录，不接受 `run --game`。完整模式默认 `runtime/reference-map.dat`；战术模式默认 `runtime/native-duel.dat`（按需由 `duel-map --out runtime/native-duel.dat` 生成）。`ice`、`b2` 可用已 staging 的零售素材与 `ra-arena-vera` 解包；也可用 `--map` 指向授权地图文件。不要就地修改 `runtime/yr` 或硬链接共享的席位素材；升级请 staging 到新目录。

桥和 bot 各有自己的协议。不要向 bot 暴露信箱和内部日志；以收到的候选、能力与观测为准，不假设它等同 VERA。桥的大批量指令可能跨帧处理；每批超过 16 条时建议 `intervalFrames` 为 24 或 32。运行原生遭遇战后看 `results.jsonl` 的 `nativeBrutalVerified`、`status`、`winner`；**只有确认冷酷身份且 P1 正常胜出才算胜利**。上面的模板是互通示例，不保证击败内置 AI。

## 原版计时

| 逻辑帧/游戏秒 | `gameSpeed: 0` | 1 | 2 | 3（默认） | 4 | 5 | 6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 双 bot（LAN，仅回环） | 60 | 45 | 30 | 20 | 15 | 12 | 10 |
| 一席对内置 AI | 不限速（按 60 换算） | 60 | 30 | 20 | 15 | 12 | 10 |

独立 `matchSeconds` 默认按有效帧上限 ÷ 当前帧率 × 1.5 向上取整，加 `loadSeconds`。引擎按原版时钟推进，不使用 VERA 即时决策期限。
