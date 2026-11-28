# P5c 原版 YR 验收记录

测试使用 Windows 上原版 YR 1.001 + CnCNet Spawner，经 `127.0.0.1` 对局。不修改 `runtime/yr`；规则覆写只在测试地图。**已入队**不等于**已验证效果**：桥日志 `inserted=1` 和 trace `executed` 都只证明入队。

## 构建、协议与批次

- `cmd /d /c native\build.cmd` 成功；`cmd /d /c native\tests\run.cmd` 39/39 通过。覆盖 128 行上限、重复/倒序序号、截断文件及驻军、C4、引爆等反滥用谓词。
- .NET 8 Release 构建和 `self-test` 通过，包括 YR1 v6 严格解析、v4 单条投影、原子发布且不覆盖现有信箱、整批末序号、混合分派/拒绝/重试用尽的 TraceSelfTest。
- `runs/p5c-batch-final`：P2 用 `live-multi.lua` 提交 10 批各 11 条，110/110 均 `inserted=1`（散开 44、警戒 33、停止 33）。第一批 seq 1–8 在第 1 帧，seq 9–11 在第 2 帧；随后 `batch ack=11 count=11 frame=2`，最终确认 110。P2 trace 有 110 个 `executed`，无未知回执。
- P1 卖掉唯一建造厂，双方末帧 319/319，裁判确认为 P2 胜。用未改原图复跑 `p5c-batch-release` 仍有 110/110 条和 10 次跨帧 ACK，双方确认 P2 胜（末帧 327/327）。两局无 `SYNC*.TXT`，也没有 `stats.dmp`，使用双方终局视图。另一次战术冒烟提交 10 批各 10 条并正常超时。

```powershell
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config tests/live-yr-batch.json --trace-bot multi --round 1 --out runs/yr-batch-check
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config tests/live-yr-orders.json --trace-bot orders --round 1 --out runs/yr-orders-check
& ./tests/New-SdkYrP5cMap.ps1
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --config tests/live-yr-p5c.json --map runtime/sdk-yr-p5c.dat --trace-bot fixture --round 1 --out runs/yr-effects-check
```

## 动作状态

| 动作 | YR 证据 |
| --- | --- |
| 远格 `move`、禁止不可见格 | **VERIFIED**：`p5c-orders-final` 从 `(91,108)` 到 `(82,113)` 的请求入队，第 61 帧位置改变；`(511,511)` 在桥校验中拒绝，`inserted=0` |
| `stop`、`scatter` | **VERIFIED**：同一灰熊第 125 帧停在原目的地之外的 `(87,111)`，第 197 帧散开到 `(88,110)` |
| `guard`、`guard_cell`、`guard_target` | `p5c-orders-final` 三种均入队（seq 5–7）；尚未独立断言警戒任务与目标字段 |
| `move_target`、`attack_move_target` | 对象攻击移动已入队（seq 9–17）；对象移动仍检查 Move/NoMove/Tote 光标，所测目标被拒绝；尚无对象移动正例 |
| `set_rally`、`primary_factory` | **VERIFIED**：`p5c-effects-v6` seq 21 设置 B 的集结点 `(86,107)`，seq 25 切主工厂；观察到灰熊从 B 出厂，第 1199 帧到达指定格 |
| `enter`（机场、维修厂、坦克碉堡、生化反应堆） | **VERIFIED（碉堡）**：`p5c-effects-v6` 的坦克进入后，原生 `Bunkered` 状态授权卸载；ORCA 的所测时机原版光标拒绝；补弹、维修厂修复、反应堆效果未验证 |
| `unload`（碉堡） | **VERIFIED**：`p5c-effects-eject-retry` seq 73 在第 2691 帧入队，第 2715 帧原生已占据状态解除，碉堡卸载候选消失。原建筑 Unload 虽入队却没有解除连接；改为对已绑定本方乘员发送 Deploy 后通过 |
| `garrison` | **VERIFIED**：`p5c-effects-final` seq 28 驻军入队；第 1190 帧观察到步兵从场上消失，`seenBuildingTypes` 包含归本方的 `CACITY01` |
| `plant_c4` | **VERIFIED**：`p5c-effects-v5` 对敌建造厂的 C4 入队，对手失去唯一建造厂，双方第 1065/1070 帧确认 P1 胜；对手未提交出售 |
| `sell_wall` | **VERIFIED**：`p5c-effects-v6` seq 40 出售 `(76,99)`，第 1176 帧墙候选消失 |
| `deploy` 扩展 | **VERIFIED**：`p5c-effects-v5` 第 763 帧观察到奴隶矿车变成 `YAREFN`；武装直升机和混乱无人机效果另验 |
| `detonate`、`recycle` | 效果尚未验证 |
| `set_archive` | 仅显式开关下授权；已入队，执行后的归档目标未验证 |
| 单步 `superweapon` | 铁幕已入队；保护效果及其他类型（含无目标）未验证 |
| 超时空两步 | **VERIFIED**：`p5c-effects-land` 第 1172 帧选源 `(86,107)`，第 1197 帧选目的 `(88,104)`，第 1299 帧观察到同一灰熊到达 `(88,104)`。第二步只有在原版源实例写入精确 `ChronoMapCoords` 后才开放。此前两次使用不同目的格仅证实两步入队，未证明坦克到达 |
| `power_toggle`、付费超武 | **NOT OFFERED**：原版不加载 Ares，配置显式要求时拒绝启动 |
| 计划模式、黑幕/迷雾目标 | **NOT OFFERED**：不接入计划状态；不允许用指令探测隐藏地格 |

功能夹具 `p5c-effects-land` 和 `p5c-effects-eject-retry` 分别在 3300/3305、3244/3252 帧达成胜负共识；目标席获胜是测试 bot 主动出售的结束信号。`p5c-effects-proof`、`p5c-effects-eject-retry` 再次看到同一坦克被传送。上述回合无 `SYNC*.TXT`，也无 `stats.dmp`；终局使用双方观测。

## 旧夹具回归

| 夹具 | 结果 |
| --- | --- |
| `live-contact` | `p5c-contact`：第 776/776 帧确认 contact 胜 |
| `live-tech` | `p5c-tech`：正常超时；兵营、重工、机场、船厂、防御建筑和陆海空单位都有观测，`hold`、`resume`、`cancel` 均有提交 |
| `live-special` | `p5c-special`：正常超时；观察到己方 `CAOILD`、间谍及伪装/渗透提交 |
| `live-transport` | `p5c-transport`：夹具卖空后确认 idle 胜；有上车、维修 IFV 和卸载记录 |
| `live-transport-modes` | `p5c-transport-modes`：夜鹰有登乘/卸载记录，两栖运输有登乘提交，但未观察到后续卸载；墙钟先到上限，不能计为通过。工作区保留的早期原版海岸记录也有类似超时；本轮不能把该差异定性为新回归 |
| 提交版 Iron 对原生 Brutal | `p5c-iron`：`examples/lua-brutal.json`、未覆写 `PcOfDune`，第 18430 帧墙钟超时，提交 1344 条，`nativeBrutalVerified: true`；并非胜局 |

## 两端差异

- VERA 可在同一模拟帧接纳整批；原版按同步队列容量跨帧分派。原版光标或状态在分派时拒绝某条不会使已接受条目回滚。
- 两端采用同样的超时空请求形式。原版在待定选源期间不提供其他超武；无目标武器用本方当前可见建筑格作为内部事件锚点，不把 `0,0` 当作真实格。这些差异不改变参数形状；无目标正向效果未验证。
- 仍需专用夹具验证不同超武、机场可接受的返航窗口和真实补弹、修理厂修复、飞行形态变化、粉碎退款及手动引爆；不能把完整 SDK 实机验收标为已通过。
