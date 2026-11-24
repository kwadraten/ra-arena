# 鸿图联机调查与 Arena 适配

## 本机可见证据

只读检查了 `C:\Program Files (x86)\HTPlatform` 与 `C:\Ra2Game412`，未启动鸿图或连接其服务。

| 证据 | 能确认的结论 |
| --- | --- |
| 安装中的 `Config.ini`，`[Net] fwht` | 平台使用 `C:\Ra2Game412\HT\gamemd-spawn.exe`。这里不复制或展示账号配置。 |
| `HTplatform.exe` 静态字符串、HT 游戏进程 PE 元数据 | 大厅有 `\HT\gamemd-spawn.exe -SPAWN` 启动格式；目标版本信息标注 “CnCNet5 Spawner”。 |
| 根目录 `spawn.ini`、HT 游戏的键名 | 有 `Scenario/Seed/PlayerCount/Protocol/FrameSendRate`；游戏二进制还有 `Other1..Other7`、`Ip`、`Port` 和 `Tunnel`。现存示例是单机配置，不是多人流量证据。 |
| `HT\gamemd-spawn.exe` 导入表 | 依赖平台专有 `HTEsport.dll`。不能把这个二进制直接视为公开的 spawner；Arena 不运行它。 |
| 大厅的 `[Tunnel]` 模板及本地日志 | 支持“用户态 UDP 端点/隧道适配”的判断；未实测鸿图实际转发器、回环映射、线上封包或是否按房间选择中继。不从日志推断确切网络拓扑。 |

安装目录下 `RA2\Map` 没有可直接开的地图，实际可复用游戏素材由配置指向的游戏树提供。Arena 的 `stage` 和地图 SHA-256 机制使用这套现成文件；专有 DLL 和安装目录原有对局配置不随之复制。

## 对应公开实现

- [CnCNet xna-cncnet-client：LAN 大厅写入端口、GameID、Host](https://github.com/CnCNet/xna-cncnet-client/blob/ce9154640dd3208a4e0b19757f368698f850e630/DXMainClient/DXGUI/Multiplayer/GameLobby/LANGameLobby.cs#L1232-L1239)
- [写 `spawn.ini` 的公共玩家设置与对端 OtherN](https://github.com/CnCNet/xna-cncnet-client/blob/ce9154640dd3208a4e0b19757f368698f850e630/DXMainClient/DXGUI/Multiplayer/GameLobby/GameLobbyBase.cs#L1755-L1827)
- [yrpp-spawner：读取游戏规则、对战和 Tunnel 配置](https://github.com/CnCNet/yrpp-spawner/blob/v0.0.0.17/src/Spawner/Spawner.Config.cpp)
- [yrpp-spawner：地址映射，无 Tunnel 端口时走直接 UDP](https://github.com/CnCNet/yrpp-spawner/blob/v0.0.0.17/src/Spawner/NetHack.cpp)
- [SyringeEx 启动参数、仅加载指定插件以及默认进程生命周期](https://github.com/Phobos-developers/SyringeEx/tree/v0.1.0.4#command-line-usage)

当前 .NET Arena 用 `spawn.ini` 为同机两席生成配置。省略 `[Tunnel]`，给 `[Other1]` 写 `127.0.0.1` 和对方进程的 UDP 端口。游戏的锁步通信由游戏进程处理；Lua 的 `tick` 是外部决策编号，不是游戏逻辑帧。旧版跨机席位不再提供。

公开 Spawner 的**观察位不是玩家视角**。Arena 两席都用非旁观玩家，禁止战败转观察者。观战窗口保留 P1 的战争迷雾；Lua 观测由[原生桥](../native/README.md)按席过滤，不会把全量快照交给 bot 自行过滤。
