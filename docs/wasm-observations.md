# RA Arena 与 VERA20K 的 Wasm 观测接口

## 查询边界

[官方机器人教程](https://github.com/YuriPlanet/vera20k/blob/10886ff0e2f5dfb4d61347a26db404263c25a40d/docs/zh-CN/wasm-modules/bot-tutorial.md)使用 `get`、`get_many`、`find` 和事件回调访问模拟世界。[官方模块指南](https://github.com/YuriPlanet/vera20k/blob/10886ff0e2f5dfb4d61347a26db404263c25a40d/docs/zh-CN/wasm-modules/guide.md)说明原生机器人自行遵守可见性限制。RA Arena 在裁判侧先生成本席的 BotView，再由独立 worker 回答查询。公开接口只允许读取本席有权知道的信息。

在 [Arena 属性绑定](../protocol/wasm/arena.toml) 中查字段来源，在 [Wasm 支持表](../protocol/generated/wasm-abi.json) 中查状态和限制。调用方应检查每次查询的返回状态。`has_kind` 表示支持某种属性查询，并不保证该属性对每个对象、每个时刻或每个调用入口都有值。

## 同名属性的差异

| 查询 | RA Arena 的语义 |
| --- | --- |
| `Mission`、`Moving` | 读取本方移动单位的当前任务编号与移动组件状态。任务编号沿用引擎，255 对应 None。连续几步位置不变可能意味着转向、排队或受阻。 |
| `Destination` | 仅返回地格引用。目标为对象或无坐标时返回 Unsupported。不会借导航引用泄露已失去视野的目标。 |
| `Ammo` | 读取本方有限弹药单位的当前弹量。BotView 还有 `maxAmmo` 和 `reloading`。弹药补给与武器射击冷却是两套状态。 |
| `PassengerCount`、`TransportSpaceLeft` | 舱内人数与按尺寸计算的剩余空间。建筑沿用驻军计数。旧主机缺少载具信息时返回 Unsupported。 |
| `OnMap`、`Transport` | 只能查询在场对象。上船后旧对象句柄失效，不能从该句柄反查载具。C++ 可从 `passengers` 获取本方乘员别名，Wasm 不提供舱内单位句柄。 |
| `HealthPercent`、`Cell` | 血量以 5% 量化，存活对象最低 5%。位置为逻辑格，不含格内偏移和高度。 |
| `Revealed`、`LandType` | 反映探索记录与基础地形。当前视野、物件和覆盖物单独查 [地图采样](../protocol/profiles/wasm.toml)。不要把探索记录当作实时可见性。 |
| `Visible`、`Relation`、`ProductionQueued` | 用于本席 `find` 的筛选条件，不能据此取得任意阵营的视角。 |
| `Placeable`、`ChargePercent` | 只支持已列出的可放置候选和已充满的 100%。缺少候选不能证明地格永久不可用。 |
| `Factory.*` | 读取六类生产线的生产型号、进度、就绪和排队信息，范围限本席。 |

## 缺少直接观测时如何解释结果

| 场景 | 官方接口可查 | RA Arena 的现状 |
| --- | --- | --- |
| 行军、渡海与桥梁 | `Passable.*`、`Zone.*`、`Obstructed`、`Height` | 只有地形类别、当前采样和部分覆盖物。地形通行成本、所属连通区和当前阻塞是三个不同问题。全图连通区会间接披露未探索区域。 |
| 火控与集火 | `Target`、`WeaponReady`、`TargetInRange`、`CanFireAtTarget`、`Facing`、`TurretFacing` | 可观察任务和攻击候选。能下令不代表已经进入射程、炮塔已转好或当前帧能开火。 |
| 经济与建造 | `Ore`、`Buildable`、`UnderConstruction`、`Online` | 能区分矿种、矿车载量、生产进度和总供电。不能判断各矿格剩余价值、某建筑是否已建成并在线或无法建造的具体原因。 |
| 形态与异常状态 | `Deployed`、`Cloaked`、`Parasite`、`DisableWeapons` | 仅有部分动作、模式和外观。不能从缺少某个动作推断对象处于哪一种状态。 |
| 公开规则 | `Speed`、`Sight`、`Range`、`ROF`、`Damage`、`SizeLimit` | 公开科技、成本、前置条件、生产线等信息。武器、战斗参数和单件装载尺寸未完整提供。 |
| 事件与指令结果 | `OrderRefused` 等事件和 `on_events` | BotView 是决策时刻的快照。没有逐条执行结果和两次决策间的完整事件流。命令执行后仍需观察状态变化。 |

## 如何复核覆盖范围

1. 从引擎 [模拟器属性表](../third_party/vera20k/src/sim/ext_modules/mod.rs) 读取 `READABLE`，并合并 [可读修正属性](../third_party/vera20k/src/sim/ext_state/modifiers.rs) 中 `Stat::wired_property` 支持的名称。不要把客户端 UI、未实现的 ABI 常量或写操作计入。
2. 与 [Arena Wasm 配置](../protocol/profiles/wasm.toml) 的 `properties` 比较。对同名项继续查 [worker 的读取和筛选逻辑](../engines/vera/wasm-worker/src/seat.rs)。
3. 单独核对 [BotView](../protocol/types.toml)、地图字符串扩展、候选和回调。ABI 名称缺失不一定表示策略完全拿不到相关信息。
4. 对照不同引擎版本时注明版本。上游 [10886ff0](https://github.com/YuriPlanet/vera20k/blob/10886ff0e2f5dfb4d61347a26db404263c25a40d/src/sim/ext_modules/mod.rs) 比本仓库 0.5.0 多出桥面状态和机器人运行元数据。不要用新版本的能力判断旧版对局。
