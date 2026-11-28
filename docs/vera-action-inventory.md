# VERA 人类可下达动作盘点与 SDK 覆盖计划

来源：2026-11-28 对 `third_party/vera20k`（@ e9570f84）的只读调查。文件引用相对于 `third_party/vera20k/`；`cmd` = `src/sim/command.rs`，`wcmd` = `src/sim/world/world_commands.rs`。

原则：bot 应能下达人类在 1v1 遭遇战中能下达的全部**玩法动作**；不开放非玩法、作弊、外交和已知漏洞操作。所有新动作都通过 `Command`（或原生同步记录）进入回放，不直接写模拟状态。能力行只说明可发起某类请求；主机会重查精确目标的可见性、归属和核心规则。逐项效果及与人类光标的差异见 [P5b 验收](vera-p5b-validation.md)。

## 覆盖状态

| 动作 | SDK 名 | VERA Command | YR 后端 | VERA 后端 | 阶段 |
| --- | --- | --- | --- | --- | --- |
| 移动 | `move` | `Move` cmd:1570 | ✅ | ✅ | — |
| 攻击（含心控、超时空、附着、吸取、鲍里斯空袭等特殊攻击） | `attack` | `Attack` cmd:1583 | ✅ | ✅ | — |
| 攻击移动（地格） | `attack_move` | `AttackMove` cmd:1591 | ✅ | ✅ | — |
| 部署基地车 / 步兵及车辆架设 | `deploy` | `DeployMcv` / `ToggleInfantryDeploy` | ✅ | Siege Chopper、Chaos Drone、奴隶矿车有零售效果 | P5b |
| 生产 / 取消 / 放置 | `produce` `cancel` `place` | `QueueProduction` / `CancelProductionByType` / `PlaceReadyBuilding` | ✅ | ✅ | — |
| 采矿 | `harvest` | `MegaMission Harvest` | ✅ | P5 | P5 |
| 对地强攻 | `force_attack` | `ForceAttackCell` cmd:1688 | ✅ | P5 | P5 |
| 对物体强攻（含磁暴线圈充能） | `force_attack`（带 target） | `Attack` | ✅ | P5 | P5 |
| 工程师占领 / 维修建筑 | `capture` / `engineer_repair` | `CaptureBuilding` cmd:1651 | ✅ | P5 | P5（必验收） |
| 间谍渗透 / 伪装 | `infiltrate` / `disguise` | `CaptureBuilding` / `Attack` | ✅ | P5 | P5 |
| 登乘运输 | `board` | `MegaMission Enter` cmd:1720 | ✅ | P5 | P5（必验收） |
| 卸载 | `unload` | `UnloadPassengers` cmd:1647 | ✅ | P5 | P5 |
| 维修载具（IFV） | `repair_vehicle` | `Attack` | ✅ | P5 | P5（必验收） |
| 维修建筑（扳手） | `repair` | `ToggleRepair` cmd:1639 | ✅ | P5 | P5 |
| 出售建筑 | `sell` | `SellBuilding` cmd:1637 | ✅ | P5 | P5（必验收） |
| 暂停 / 恢复生产 | `hold` / `resume` | `SuspendProduction` / `QueueProduction` | ✅ | P5 | P5 |
| 停止 | `stop` | `Stop` cmd:1580 | ❌ | 零售效果：取消导航目标 | **P5b-1** |
| 警戒 / 区域警戒 | `guard` | `Guard` cmd:1598 | ❌ | 本格、地格、对象的警戒位置已验 | **P5b-1** |
| 散开 | `scatter` | `Scatter` cmd:1708 | ❌ | 零售效果：步兵换格 | **P5b-1** |
| 设置集结点 | `set_rally` | `SetRally` cmd:1610 | ❌ | 出厂载具实际抵达集结点 | **P5b-1** |
| 进入建筑（机场返航补弹、维修厂、坦克碉堡、生化反应堆） | `enter` | `MegaMission Enter` | ❌ | 四类均有零售效果 | **P5b-1** |
| 步兵驻军 | `garrison` | `CaptureBuilding`（Capture 任务） | ❌ | 驻军效果已验 | **P5b-1** |
| C4 爆破（谭雅、海豹、心灵突击队） | `plant_c4` | `PlantC4` cmd:1663 | ❌ | C4 摧毁目标建筑已验 | **P5b-1** |
| 超级武器施放（核弹、天气、铁幕、力场、心灵控制器、基因突变器、空降、侦察机等） | `superweapon` | `LaunchSuperWeapon` cmd:1668 | ❌ | 十种单步 stock 类型均有零售夹具效果 | **P5b-1** |
| 超时空传送（两步选择源和目标） | `superweapon`（两段） | 两次 `LaunchSuperWeapon` | ❌ | Stock 零售两步及传送效果通过 | **P5b-1** |
| 出售围墙 | `sell_wall` | `SellWallAtCell` cmd:1695 | ❌ | 零售效果：本方围墙消失 | **P5b-1** |
| 切换主工厂 | `primary_factory` | `TogglePrimaryFactory` cmd:1713 | ❌ | 生产载具从选定工厂出厂 | **P5b-1** |
| 移动到对象 / 攻击移动到对象 | `move` / `attack_move`（带 target） | `MoveToObject` 或引擎选择的地格 / `AttackMove{target}` | ❌ | 对象移动及击伤目标均已验 | **P5b-1** |
| 引爆伊文炸弹 | `detonate` | `SynchronizedRecord(Detonate)` | ❌ | 有零售效果；须有允许引爆的规则 | P5b-2 |
| 送入粉碎机回收 | `recycle` | `MegaMission Eaten` | ❌ | 有零售粉碎和退款效果 | P5b-2 |
| 建筑断电 / 通电 | `power_toggle` | `SetBuildingOnLine` cmd:1778 | ❌ | 默认关闭；stock 测试地图不能启用 Ares 读法，未验证正向效果 | P5b-2 |
| 非工厂建筑指定集结对象 | `set_archive` | `ArchiveObject` cmd:1786 | ❌ | 默认关闭，启用后的对象存档已验 | P5b-2 |
| 坦克碉堡弹出 | `unload`（复用） | `EjectBunker` → `Deploy`/Unload | ❌ | 坦克实际弹出已验 | P5b-2 |
| 付费超武（Ares） | `superweapon` | 单段 `LaunchSuperWeapon`；双段 `Begin/CompletePaidSuperWeapon` | ❌ | 默认关闭，需 Ares；实机待验 | P5b-2 |
| 计划模式（排队路径点） | — | — | ❌ | ❌ | 两端均不提供 |

## 不开放的操作

| 操作 | 理由 |
| --- | --- |
| 作弊码 | 破坏公平 |
| 信标、欢呼 | 无玩法效果；信标不进回放 |
| 选择、编队、按类型选择 | 指令按单位 ID 下达，选择是隐含的 |
| 游戏速度、暂停、选项 | 节奏由 Arena 控制 |
| 结盟 | 1v1 无盟友 |
| 投降、退出对局 | 胜负由 Arena 判定，开放会引来故意认输 |
| 智能命令、自动装载（Ctrl+D） | 上游仅单人可用的批量宏 |
| 自动维修选项 | 客户端便利功能，bot 自行下 `repair` |
| 阵型线、摆渡、主工厂轮换 | 客户端宏，只会发出普通指令；bot 用基础动作自行实现 |
| 建造厂回收为基地车 | `MCVRedeploy=No`（假卖防护） |
| 绕过反漏洞规则的自我目标操作 | 自偷、自冻、对出售中建筑修理或强攻等 |

## 与人类不对等的非动作问题

- **移动候选范围：** 目前移动只列出半径 5 格内的采样点（8 方向 × 半径 5/3/1）。人类可以点击全图任意**可见**位置。P5b 中移动和攻击移动改为接受**任意可见的可玩区域地格**作为参数（由 bot 指定坐标，host 用补丁 #8 的判定函数校验），候选列表只保留采样点作为提示。迷雾和黑幕中的地格不允许作为目标，以免泄露地图信息（两个后端统一，见 `docs/yr-p5c-spec.md`）。
- **无参数单位动作的表示：** stop、scatter、guard 等不为每个单位逐条列出候选（会超出动作行上限），改为「由 bot 指定执行者」的参数化调用，由平台校验。两个后端统一。
- **每步指令数（已决定）：** 原版框选上限为 128 个单位。为使人机大体相当，每个决策步每席最多 **128 条**指令（P5b 实现）：
  - 配置项 `maxOrdersPerStep`，默认 128，允许 1–128，超过 128 拒绝；写入 manifest。
  - 同一步内每个单位或建筑最多被指令一次；生产类动作（produce/hold/resume/cancel/place、superweapon）按队列或目标计数，同样计入 128 的总数。
  - Lua 接口：bot 函数可以返回单个动作 id（与现有 bot 兼容），也可以返回 id 数组；数组超过上限、含重复对象或含未提供的 id 时判该 bot 弃权（与现有「返回未提供的动作」规则一致）。
  - 整个批次按本步冻结视图校验，通过后按 bot 给出的顺序执行。前面的指令可能让后面的指令失效（例如目标已死亡）；此类执行时失效不算违规。
  - VERA 后端：指令在同一帧打包成多个 `CommandEnvelope` 提交（引擎原生 OutList 容量恰为 0x80 = 128）。
  - 原版后端：同样补齐到每步最多 128 条（P5c）。原生 OutList 只有 128 格且桥保留 16 格余量，因此信箱需改为批量协议，桥按 OutList 剩余容量分帧执行，未执行完的部分不确认、下一帧继续；执行顺序与 bot 给出的顺序一致。
  - 说明：128 条可以是 128 个不同的指令，而人类一次框选只能给一组单位下同一个指令。这是按「框选上限」取的人机对等，不等同于人类 APM。如需更严格的评测，可调低 `maxOrdersPerStep` 或增大 `intervalFrames`。

## 两个后端的差异

- 原版后端的部署和卸载走原生光标。VERA 的 SimpleDeployer（Siege Chopper）和车辆 DeployFire（Chaos Drone）已做零售效果测试；其他部署型号不据此推定已通过。见 [P5b 验收状态](vera-p5b-validation.md)。
- VERA 支持而原版桥不支持的：停止、警戒、散开、集结点、主工厂、出售围墙、超武等。计划模式两端都不提供。
- **已决定（用户）：原版后端也要相应补齐**（P5c）。目标是两个后端提供同一套 SDK 动作和每步 128 条指令；确实无法在原版引擎上实现的动作，须在本文件中逐项说明原因，并让该动作在原版后端上明确「不提供」，而不是静默失败。
