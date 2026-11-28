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

进一步复验使用 `cmd /d /c native\build.cmd Debug`（仅诊断读取，不改变模拟）。`tests/live-yr-missions.json` 使用默认战术地图；`tests/live-yr-service.json` 使用上面的 `sdk-yr-p5c.dat`；`tests/live-yr-super.json` 使用 `tests/New-SdkYrSuperMap.ps1` 的输出，另加 `-NoTarget -Out runtime/sdk-yr-super-none.dat` 可复验无目标风暴。运行时把相应文件传给 `--config` 和 `--map`，每局指定新输出目录。正式比赛须重建 Release DLL。

## 动作状态

| 动作 | YR 证据 |
| --- | --- |
| 远格 `move`、禁止不可见格 | **VERIFIED**：`p5c-orders-final` 从 `(91,108)` 到 `(82,113)` 的请求入队，第 61 帧位置改变；`(511,511)` 在桥校验中拒绝，`inserted=0` |
| `stop`、`scatter` | **VERIFIED**：同一灰熊第 125 帧停在原目的地之外的 `(87,111)`，第 197 帧散开到 `(88,110)` |
| `guard`、`guard_cell`、`guard_target` | **VERIFIED**：`p5c2-missions-proof` 第 32 帧灰熊进入 `Area_Guard`、锚为自己原格 `(91,108)`；地格操作驶到 `(87,111)` 再进入 `Area_Guard`。`p5c2-missions-adjacent` 对位于 `(87,112)` 的本方对象下单后到达并停在邻格 `(88,112)`（第 290–302 帧）；这次停驻状态为原生 `Guard`，未验证跟随移动对象 |
| `move_target`、`attack_move_target` | **VERIFIED**：`p5c2-missions` 对友军对象导航后灰熊驶离 `(87,111)` 到 `(88,108)` 并指向目标相邻格 `(87,105)`；切换到对象攻击移动后驶向敌人，对象血条 45→20% |
| `set_rally`、`primary_factory` | **VERIFIED**：`p5c-effects-v6` seq 21 设置 B 的集结点 `(86,107)`，seq 25 切主工厂；观察到灰熊从 B 出厂，第 1199 帧到达指定格 |
| `enter`（机场、维修厂、坦克碉堡、生化反应堆） | **VERIFIED（机场、碉堡、维修厂）**：`p5c2-service-proof` ORCA 第 765 帧弹药为 0，对机场显式下单后回到 `(81,96)`，第 1166 帧弹药恢复为 1；`p5c2-service-v2` 坦克在维修厂由 291 恢复到 300 HP；碉堡进入后原生 `Bunkered` 状态授权卸载。`p5c2-service-close` 反应堆下单已入队，但步兵未实际被收纳；不能标为通过 |
| `unload`（碉堡） | **VERIFIED**：`p5c-effects-eject-retry` seq 73 在第 2691 帧入队，第 2715 帧原生已占据状态解除，碉堡卸载候选消失。原建筑 Unload 虽入队却没有解除连接；改为对已绑定本方乘员发送 Deploy 后通过 |
| `garrison` | **VERIFIED**：`p5c-effects-final` seq 28 驻军入队；第 1190 帧观察到步兵从场上消失，`seenBuildingTypes` 包含归本方的 `CACITY01` |
| `plant_c4` | **VERIFIED**：`p5c-effects-v5` 对敌建造厂的 C4 入队，对手失去唯一建造厂，双方第 1065/1070 帧确认 P1 胜；对手未提交出售 |
| `sell_wall` | **VERIFIED**：`p5c-effects-v6` seq 40 出售 `(76,99)`，第 1176 帧墙候选消失 |
| `deploy` 扩展 | **VERIFIED**：`p5c-effects-v5` 第 763 帧矿车变成 `YAREFN`；`p5c2-service-close` 第 1161 帧 `SCHP` 的原生 `Deployed` 置位；`p5c2-service-proof` 第 1013 帧对 CAOS 下单，随后处于部署开火的原生 `Unload` 任务，尚未独立证明附近单位变成混乱状态 |
| `detonate` | **VERIFIED**：`p5c2-service-v3` seq 21 第 551 帧手动引爆自有已附着炸弹，第 562 帧载体仍满血，第 565 帧载体消失、相邻兵营仅 93 HP；地图使用 `[CombatDamage]` 开启手动引爆并延长定时引信 |
| `recycle` | **VERIFIED**：`p5c2-service-proof` seq 61，Ivan 对自有粉碎机进入 `Eaten` 任务，随后消失，余额 21500→21800；Ivan 的植弹光标优先于粉碎光标，因此显式粉碎只在本方粉碎机还有空位时接受这一分支 |
| `set_archive` | 仅显式开关下授权；已入队，执行后的归档目标未验证 |
| 铁幕、力场 | **VERIFIED**：`p5c2-super` 第 161 帧建造厂进入原生无敌状态；`p5c2-super-targeted` 第 421 帧目标兵营进入相同无敌状态 |
| 核弹、闪电风暴、心灵控制器 | **VERIFIED**：`p5c2-super` 第 1778 帧核爆闪光、第 1497 帧指定格 `(70,97)` 风暴进入运行、第 1154 帧心灵控制器进入引擎作用阶段 |
| 侦察机、两种空降 | **VERIFIED**：`p5c2-super` 第 604 帧生成 `SPYP`；第 731/855 帧分别生成独立 `PDPLANE`，之后两批均有非 limbo 的落地步兵 |
| 心灵探测 | **VERIFIED**：`p5c2-super` 下单后、维修厂未放置前，当前可见地格 388→442（第 401 到 427 帧） |
| 基因突变 | **VERIFIED**：`p5c2-super-final` 第 1648 帧向在场步兵请求突变，第 1724 帧观察到新生成的 `BRUTE` |
| 无目标 | **VERIFIED（光标为 None 的风暴）**：`p5c2-super-none` 请求无坐标、桥信箱是 `(0,0)`；第 1484 帧风暴实际运行在本方建造厂 `(81,105)`，不是 `(0,0)` |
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
| `live-transport-modes` | **通过**：在相同海岸图用 `a4414ada` 重建 DLL 和编排器，旧夹具到第 4188 帧仍只有一次卸载。改为先驶向可登陆会合区，再登乘，不改地图及引擎：`p5c2-transport-rendezvous` 同一乘员第 1042/3488 帧分别从夜鹰和 LCRF 返回，双方第 3744/3752 帧确认 idle 胜 |
| 提交版 Iron 对原生 Brutal | `p5c2-iron`：`examples/lua-brutal.json`、未覆写 `PcOfDune`，第 16395 帧原生 Brutal 获胜；Iron 提交 1181 条，`nativeBrutalVerified: true`。上一轮 `p5c-iron` 第 18430 帧墙钟超时 |

第二轮复跑（`runs/p5c2-reg-*`）：contact 第 592/597 帧终局；tech 第 3044/3051 帧与 special 第 1773/1782 帧正常超时，观测到预期生产和占领；transport 第 5720/5727 帧终局；transport-modes 第 3980/3985 帧终局，两种运输均卸载；batch 第 327/331 帧终局，十批各 11 条。Debug 桥的 `effect` 行只写裁判私有日志，不写 bot 观测或 trace；Release 不包含这些行。

## 两端差异

- VERA 可在同一模拟帧接纳整批；原版按同步队列容量跨帧分派。原版光标或状态在分派时拒绝某条不会使已接受条目回滚。
- 两端采用同样的超时空请求形式。原版在待定选源期间不提供其他超武；无目标武器用本方当前可见建筑格作为内部事件锚点，不把 `0,0` 当作真实格。调用形状相同，但不承诺同一效果位置。
- VERA 回归 `p5c2-vera`：未修改的 `bots/iron.lua` 对内置 Hard 推进 2500 帧，`verify` 核对全部 2500 帧，末态 `86f6ded603a75de7`。
- 仍不把完整实机验收视为通过：反应堆需要观察到步兵真的被收纳；混乱无人机已进入部署任务，但还需要证明目标受混乱效果。对无敌、心灵控制器等项目，上表分别注明所观察的状态，不把光标或队列证据当作伤害或换主。
