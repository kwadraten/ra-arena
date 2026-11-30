# P6 CnCNet 单座位模式（Windows）

`RaArena online` 将一个 Lua bot 接到原版 YR／CnCNet Spawner 对局的本地玩家。适用于自己做遭遇战和获得同意的私人 LAN 实验。CnCNet 规则禁止在线或公开活动中利用未公开优势作弊，使用 bot 参与天梯或公开房间可能违反平台规则。优先使用单机和私人 LAN。对其他私有联机场景，先取得平台与所有参与者同意。 [CnCNet 社区规则](https://cncnet.org/community-guidelines-and-rules/)

## 安装和运行

1. 准备独立的 YR CnCNet 客户端副本，或用 `RaArena stage` 创建独立的零售测试运行时。关闭这个副本中的客户端和游戏进程。在 RA Arena 项目根目录用 `engines\cncnet\build.cmd Release` 构建带单席门控的 `ArenaBridge.dll`。
2. 在该副本安装 profile，然后启动控制器等候对局。`--bot` 支持 `.lua`、Lua 目录、Lua bot 配置对象或独立 JSON 配置文件。`--out` 是游戏目录之外的新目录。

   ```powershell
   $arena = 'dotnet/Arena/bin/Release/net8.0/RaArena.dll'
   dotnet $arena online --game-dir '<专用 CnCNet 副本>' --install
   dotnet $arena online --game-dir '<专用 CnCNet 副本>' --bot sparring/iron --out runs/cncnet-local --lua-worker aot
   ```

3. 从该副本的客户端正常开始遭遇战或私人 LAN。`--wait-seconds` 默认 90 秒，`--interval-frames` 默认 32。控制器默认等到游戏结束。`Ctrl+C` 或 `--session-seconds` 可停止控制器，已由客户端启动的游戏继续运行。要在 Arena staging 中测试现有 `spawn.ini` 和 `spawnmap.ini`，加 `--launch` 由工具在私有桌面启动 `Syringe + CnCNet-Spawner + ArenaBridge`，工具退出时关闭它创建的进程。
4. 关闭专用副本中的进程后运行 `dotnet $arena online --game-dir '<专用 CnCNet 副本>' --restore`。工具以 SHA-256 核对备份和安装状态，逐字节复原客户端定义，移除本次新增的桥和标记。用户改过的受管文件会保留并报错。`ra-arena-online-backup` 留有原始文件和恢复回执，重复安装时工具会保护已有备份。

选择在专用副本中注入桥，再让控制器等待本地信箱。官方配置已由 `GameExecutableNames=Syringe.exe` 和 `ExtraCommandLineParams` 提供 DLL 注入入口。安装器只在受支持的启动布局追加桥参数，同时备份原字节。客户端继续使用原游戏可执行文件，负责地图、`spawn.ini`、大厅参数和游戏进程生命周期。这一流程沿用 VERA 配置脚本的专用副本、内容指纹和恢复设计。 [官方客户端定义](https://raw.githubusercontent.com/CnCNet/cncnet-yr-client-package/develop/package/Resources/ClientDefinitions.ini) · [XNA 启动代码](https://github.com/CnCNet/xna-cncnet-client/blob/65732ba38b37c2fdd8639f9abe98f72048007b5e/ClientGUI/GameProcessLogic.cs) · [VERA 配置脚本](../third_party/vera20k/integrations/cncnet/Configure-VERA20k.ps1)

## 本席识别与拒绝规则

- `[Settings]` 是本地玩家，记录 `Name`，有 `SourceIndex` 时验证范围和唯一性。原版 XNA 客户端配置可以只写 `Name`。`SourceIndex` 是参与者来源编号，原生 house 可能由颜色顺序分配。桥固定使用引擎的 `HouseClass::CurrentPlayer`，只有真人、非观察者本席可发布身份。控制器核对实际的游戏目录、进程 ID、创建时间，以及本局在启动前写入的 `spawn.ini`。 [XNA `spawn.ini` 写入代码](https://github.com/CnCNet/xna-cncnet-client/blob/65732ba38b37c2fdd8639f9abe98f72048007b5e/DXMainClient/DXGUI/Multiplayer/GameLobby/GameLobbyBase.cs#L1495)
- `Ranked`、`Ladder`、`QuickMatch`、`Tournament` 等启用标记或明确的排名模式名会被拒绝，即使传了 `--allow-online`。旁观、战役、重复或矛盾的玩家字段也会被拒绝。一名真人对 AI 的遭遇战及无 tunnel／relay 的纯回环 LAN 可以直接启动。外部地址、隧道、原生 Internet 模式或来源不明的匹配要求显式 `--allow-online`。部分 CnCNet 隧道本身也写 `127.0.0.1`，有 `[Tunnel]` 仍视为联机。`spawn.ini` 无法证明房间权限，`--allow-online` 仅表示操作者选择了获准的私人场景。 [Spawner 配置读取](https://github.com/CnCNet/yrpp-spawner/blob/main/src/Spawner/Spawner.Config.cpp) · [XNA 隧道配置写入](https://github.com/CnCNet/xna-cncnet-client/blob/65732ba38b37c2fdd8639f9abe98f72048007b5e/DXMainClient/DXGUI/Multiplayer/GameLobby/CnCNetGameLobby.cs#L2175)
- 桥收到本进程的临时授权令牌后才发布 YR1 v6 视图及消费批量信箱。授权文件由控制器持有，退出时关闭，同一局脱离后不可重新接管。原生桥在每条指令入队前重新核对归属、视野和原生合法性。事件走正常 `OutList` 与原版联机同步。单席模式禁用双桥裁判用的全局间谍和时空执行修正，避免客户端间出现不同的规则。 [YR 批量信箱与入队约束](yr-p5c-spec.md#批量信箱每步最多-128-条)
- 控制器只运行一个 worker，按本席 ACK 节奏出指令。`session.json` 和本席 `trace/round-1/p1-local.jsonl` 记录它的观测、动作、回执与结尾。用 `--trace none` 可关闭 trace。胜／负／和来自本席桥的终局快照，`opponent` 表示本席落败，退出时没收到终局会标记为异常。没有第二席裁判、`stats.dmp` 投票或赛事计分。 [Trace 格式](trace.md)

## 实测与范围

| 环境 | 结果 |
| --- | --- |
| 隔离的零售 YR 1.001 单机，PCOFDUNE，Iron 对 Hard | 用 `Assets.SpawnText` 生成 `spawn.ini`，使用零售 MIX 中的地图写 `spawnmap.ini`，按客户端方式以 Syringe 启动。两次均为 `Arena1` 控制 house 0，终局快照及本席 trace 都记录 `loss`。最终构建在第 16,035 帧确认终局，共 419 次决策、365 条指令，观测到本席移动和建成作战工厂。 |
| 私人 `127.0.0.1` LAN，两个独立的零售客户端，PCOFDUNE | 空闲主机只加载 Spawner。Guest 侧额外加载 ArenaBridge，由外部 `RaArena online` 绑定 `Arena2`、`SourceIndex=1`、house 1。两次 25 秒验证分别达到第 1,040 和 480 帧，入队 31 和 15 条 `attack_move`，并观测到本席单位移动。只有 Guest 出现桥日志和 bot 信箱，两端均无 `SYNC*.TXT`。停止控制器后，两个外部游戏进程仍在运行。 |
| 解析、安装与拒绝 | 自测覆盖无 `SourceIndex` 的单机、非主机座位、回环地址、显式授权、隧道、错误或重复席位、旁观及可识别的天梯标记。临时客户端定义保持 BOM 和 CRLF，安装后原样恢复，手动编辑会阻止恢复。staged 运行时的 `QuickMatch=Yes` 在 `--allow-online` 下仍拒绝启动。 |

两端联机窗口用墙钟结束，覆盖命令传输和同步，完整胜负已在单机样本验证。正式 XNA 客户端 UI、Ares／Phobos 组合以及互联网房间尚未实机验证。优先在独立副本中逐版本确认注入和行为。客户端更新可能覆盖启动参数，配置哈希变更后控制器拒绝连接。现有原生桥只明确发布本席胜负，强行退出、断线等情况可能没有终局快照。
