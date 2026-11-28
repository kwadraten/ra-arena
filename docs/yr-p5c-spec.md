# P5c 规格：原版 YR 1.001 后端与 VERA 动作对齐

来源：2026-11-28 对 `native/`、`runtime/yrpp/`、`runtime/phobos-ref/` 与 `third_party/vera20k/` 的只读调查。此处是规格；每项的 VERIFIED／NOT OFFERED 和验证缺口见 [原版实机验证报告](yr-p5c-validation.md)。

## 关键结论

1. **P5b-1 的全部动作都能用原版已有的事件生产者实现，不需要新的挂钩地址。** 新增的只有批量信箱读取器和合法性校验代码。
2. `CellClickedAction` / `ObjectClickedAction` / `ClickedEvent` / `ClickedMission` / `BuildingClass::SetRallypoint` / `EventClass` 构造都是**生产者**：只把事件追加到 `EventClass::OutList`，由联机同步后在两台客户端执行。**禁止**直接调用执行器（`QueueMission`、`Guard()`、`Scatter()`、`GoOnline/GoOffline`、`UnloadBunker`、`SuperClass::Launch`、`SetArchiveTarget`），它们只在本地生效，会导致不同步。
3. **原版事件执行端对大多数对象指令不检查归属。** 所有权、可见性和合法性必须在桥里、入队之前检查。
4. 原版有 `PowerOn/PowerOff` 事件，但原版界面没有发出它的途径（只有 Ares 有）。
5. 超武的同步路径是 `EventType::SpecialPlace`（超武类型下标加地格），执行端**不检查射程**，射程只在光标判定里，所以桥必须先调用 `SWType->MouseOverObject` 判定。
6. 超时空传送是两条 `SpecialPlace`：先是 ChronoSphere 类型加源地格，再是 ChronoWarp 类型加目标地格。
7. OutList 只有 128 格，桥保留 16 格，每帧最多约 112 条；128 条一步**无法在一帧内完成**，必须跨帧分发。
8. 联机包 558 字节：不同目标的 MegaMission 每包约 21 条，同目标连续的约 104 条，5 字节对象事件约 90 条。

## 动作实现表

| SDK 动作 | 原版生产者 | 事件 / MegaMission 任务 | 合法性（与人类光标一致） |
| --- | --- | --- | --- |
| stop | `ClickedEvent(EventType::Idle)` | Idle 0x06 | 本方、存活、不在 limbo |
| scatter | `ClickedEvent(EventType::Scatter)` | Scatter 0x07 | 本方步兵/载具/飞机，`CanScatter()` |
| guard（自身/地格/对象） | `CellClickedAction(GuardArea)` / MM | MM 11 Area_Guard | 本方可控、非建筑；对象须为本方，原版以其当前可见邻格作固定警戒点 |
| set_rally | `BuildingClass::SetRallypoint` | Archive 0x1E | 本方工厂类建筑 |
| enter（机场、维修厂、坦克碉堡、生化反应堆） | `ObjectClickedAction(MouseOverObject 结果)`；明确返航可用 MM Enter | MM 7 Enter / 20 Repair | 目标本方且可见；通常光标为 Enter / Repair / GRepair。明确返航允许空中缺弹、匹配 Dock 类型、通电且有空位的本方机场 |
| garrison | `ObjectClickedAction(Capture)` | MM 8 Capture | 光标为 Capture，`CanBeOccupied` 且 `CanBeOccupiedBy`；非工程师、非间谍 |
| plant_c4 | `ObjectClickedAction(Demolish/Sabotage)` | MM 17 Sabotage | 兵种 `C4`，建筑 `CanC4`，非铁幕、非隐形、可见 |
| superweapon（单步，含无目标类） | `EventClass(SpecialPlace, 类型下标, 地格)` | SpecialPlace 0x12 | `IsPresent && CanFire()`，供电要求，`SWType->MouseOverObject` 等于类型动作 |
| 超时空传送 | 两条 SpecialPlace | 0x12 ×2 | 第二步须确认 `ChronoMapCoords == 源地格`；两步不在同一帧发送 |
| sell_wall | `EventClass(SellCell, 地格)` | SellCell 0x17 | 地格为围墙且 `WallOwnerIndex == 本方`（执行端不查发送者） |
| primary_factory | `ClickedEvent(EventType::Primary)` | Primary 0x11 | 本方工厂建筑，非建造中、非出售中 |
| move 到对象 | `ObjectClickedAction(Move/NoMove/Tote)`；若默认光标为选择、攻击或进入，显式导航可构造 `EventClass` | MM 2 Move | 只接受当前可见对象；后备路径须有原生光标认可的可见相邻格 |
| attack_move 到对象 | `ObjectClickedAction(AttackMoveTar)` | MM 29 AttackMove | 可见敌方，`IsArmed && CanAttackMove` |
| move / attack_move 任意地格 | `CellClickedAction(Move / AttackMoveNav)` | MM 2 / 29 | 可玩区域、**可见**（不允许迷雾或黑幕中的地格）、光标判定；去掉 5 格限制 |
| 其他可部署单位 | `ClickedEvent(EventType::Deploy)`（已有） | Deploy 0x09 | `CanDeployNow()` 或 `CanDeploySlashUnload()`，不设型号白名单 |
| detonate | `EventClass(Detonate)`，目标字段使用载体的 `TargetClass` | Detonate 0x0A | 炸弹属于本方且附着于该载体，且地图规则允许手动引爆 |
| recycle（粉碎机） | MM | MM 9 Eaten | 本方单位、本方粉碎机、光标为 Repair / Eaten；Ivan 植弹光标覆盖粉碎时另检查空位 |
| 坦克碉堡弹出 | 对本方碉堡的乘员 `ClickedEvent(Deploy)` | Deploy 0x09 | 本方碉堡与本方乘员处于已连接状态；给建筑本身发 Unload 虽入队但未弹出 |

## 不提供或有条件提供

| 动作 | 决定 | 理由 |
| --- | --- | --- |
| 计划模式 / 路径点 | 两个后端都不提供 | 客户端宏，需要 PlanMgr 状态和额外同步事件，风险高；用跨步下达普通指令可达到同样效果 |
| 建筑断电 / 通电、付费超武 | 原版 NOT OFFERED | 原版不加载 Ares，显式打开两个开关之一会报错；VERA 需实际加载对应规则 |
| 非工厂建筑的集结对象 | 默认不提供 | 原版界面不提供；字段多用途，执行端不查归属 |
| 欢呼 | 不提供 | 无玩法效果 |
| 迷雾或黑幕中的地格作为目标 | 不提供 | 人类光标无法指向未探索地格，开放会泄露地图信息。**VERA 的「任意地格」也按同一规则限制为可见地格** |
| 超时空传送 | 提供，但最后实现 | 有状态的两步操作，风险最高；若验证不过，则在两个后端都标为「不提供」 |

## 批量信箱（每步最多 128 条）

YR1 v6 复用 `api.limits()`、`api.order()`、本步对象能力及进程协议 v2 数组，不搬用 VERA 的主机 `BATCH` 传输。按 VERA 约定，生产按类别去重、墙按格去重、超武独立单通道。Stock 超时空须确认第一步真实执行、源格一致，且同批不能有两步。参见 [VR1 v6](vera-protocol.md#v6-视图行) 与 [bot 进程协议](bot-protocol.md)。

- **格式（已实测）：** 沿用 5 字段行，序号严格递增，每批最多 128 行，写临时文件后原子改名为 `arena-command.txt`。原生解析器亦拒绝同批包含两条超武。
- **确认：** `Ack` 等于最后一个**整批消费完**的序号；.NET 侧 `sent` 记录本批最后一个序号。
- **每帧分发：** 在现有每帧挂钩里按顺序处理：
  - 每帧最多处理 8 行；OutList 剩余达到保留余量时暂停，剩余部分留到下一帧，用批次游标和 `g_lastHandledSeq` 去重。
  - 每条指令入队前后比较 `OutList.Count`，以确认真的入队，因为原生生产者在队列满时仍可能返回成功。
  - 生产者临时拒绝的，最多重试 3 帧后丢弃并记日志。
  - 整个文件都处理完才删除文件并确认。
- **不会造成不同步：** 只有发出方的桥向本方 OutList 入队，对方客户端通过正常的联机包收到事件。
- **节奏建议：** 一步下达大量不同指令时，原版需要约 6 个发送周期（约 0.75 秒）才能全部执行。调高 `maxOrdersPerStep` 时，原版后端建议 `intervalFrames ≥ 24`（推荐 32）。同类指令连续排列可被引擎压缩，减少发包次数。
- **单位类无参数动作的表示：** stop、scatter、guard 等不能给每个单位都列一行候选，否则会超出 1800 行的上限。两个后端统一改为「由 bot 指定执行者」的调用方式，或用紧凑的能力标记。

## 反漏洞要点

- 所有对象指令：入队前确认执行者属于本方，并且可下令。
- 集结点、主工厂、断电、坦克碉堡弹出、出售围墙：执行端不查归属，必须由桥检查本方所有。
- 超武：只用光标判定作为射程和目标合法性的依据，不另外实现一套规则。
  - 铁幕作用于 3×3 范围内的全部对象，这是原版行为，保持光标层面的一致即可。
  - 超时空传送移动本方单位是合法的。时空兵冻结本方单位的漏洞已由现有挂钩拦截。
- 引爆：只能引爆本方炸弹。

## 实现顺序

| 步骤 | 内容 |
| --- | --- |
| 0 | 批量信箱、按条游标、整批确认、视图协议升级 |
| 1 | stop、scatter、其他可部署单位、detonate |
| 2 | 任意可见地格 move / attack_move、对象目标 move / attack_move |
| 3 | enter（各类建筑）、坦克碉堡弹出 |
| 4 | garrison、plant_c4 |
| 5 | set_rally |
| 6 | primary_factory、sell_wall |
| 7 | superweapon（单步各类型） |
| 8 | 超时空传送两步 |
