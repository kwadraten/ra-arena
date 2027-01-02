# RA Arena Bot 游戏机制与观测语义

字段和动作定义见 [arena.toml](../examples/cpp-sdk/arena.toml)，C++ 调用方法见 [SDK 指南](../examples/cpp-sdk/README.md)。本手册解释如何判断指令是否生效、解读战场信息和核对规则 ID。

## 指令回执

用 `orderResults` 的 `tick` 和从 0 开始的 `index` 对照原决策的指令列表。等待没有回执。

- `submitted` 表示已提交，后端未报告是否入队。启用地形扩展后，`fire_ground`、`turret_fire`、`place` 和 `deploy` 通过提交前校验后只返回此状态，不报告接收器事件或拒绝原因。请从后续正常观测确认效果。
- `admitted` 表示引擎已接纳。实际效果仍需看后续观测，例如乘员是否出现在载具名单中。
- `refused` 表示该条未执行。根据 `reason` 排查，批内其他指令可能已生效。

| 原因 | 处理方式 |
| --- | --- |
| `wrong_tick`、`invalid_id`、`wait_in_batch` | 使用本步编号和字符串 ID。等待时返回空列表。 |
| `unknown_action` | 核对本步候选、请求参数、单位能力及目标可见性。 |
| `duplicate_channel`、`path_conflict` | 同一通道保留第一条有效指令。共用路径节点时检查后续路线。 |
| `order_limit` | 仅处理前 `maxOrdersPerStep` 项，超出部分合并为一条，指向首个越界下标。 |
| `engine_validation`、`not_admitted` | 主机未通过校验或引擎没有接纳。重新检查单位和目标状态。 |
| `late` | 实时模式下超出本次决策截止时间。 |

### 引擎命令事件

启用 `command-events-v1` 后，同一行的 `event` 和 `eventReason` 反映命令接收器处理结果。已入队的命令仍可能被拒绝，例如 `{"tick":4,"index":0,"status":"admitted","event":"OrderRefused","eventReason":"CannotPlace"}`。各字段只描述本席上次提交。等待、主机预校验未通过、没有上游事件或旧主机均不产生执行事件。

- `Commanded` 表示引擎已对执行者应用命令。移动到达、乘员登车或目标受伤需要后续观测确认。没有执行者的成功生产和放置不产生该事件。
- `OrderRefused` 由引擎给出 `Gone`（执行者消失）、`IllegalTarget`（目标无效）、`Prerequisite`（前置不足）、`QueueFull`（队列或限额）、`CannotPlace`（放置或出厂失败）、`NotReady`（未就绪）、`Vetoed`（模块否决）或 `Other`（其他）。不从资金、隐藏对象或后续位置猜测原因。

## 战术观测

支持 `observations-v1` 的 VERA 主机提供以下可选字段。缺失表示未知。观测接近 1 MiB 上限时，裁判先省略 `zones`，仍超限再省略地格扩展。

- 本方单位和建筑的 `weaponReady` 表示冷却结束。`target` 使用当前可见对象别名，格目标使用 `targetX/Y`。`targetInRange` 和 `canFireAtTarget` 读取引擎对当前目标的判定。没有公开目标时两者为假。
- `online` 表示建筑在线。`underConstruction`、`deployed`、`cloaked`、`parasite` 分别表示正在建造、完全展开、完全隐形和被寄生。`facing` 与可选 `turretFacing` 按一圈 256 级编码。`experience` 是截断的百分数，100 为老兵、200 为精英。`experienceBits` 是原始单精度数的 32 位有符号表示。
- `terrain[].height` 是地格层级。`bridgeDeck` 取 0、1、2，依次表示无桥面、结构桥面、完好的普通桥覆盖物。`obstructed` 检查地面建筑、墙和不可通过的覆盖物。启用地形扩展时也计入阻挡移动的地形物件。选址时另查下方的建造条件。`ore` 是当前剩余矿石或宝石的名义总价值，单位为资金。
- `passable` 是地表通行位掩码，从最低位起为 Foot、Track、Wheel、Hover、Winged、Float、Amphibious、FloatBeach。它不包含建筑阻挡。
- `zones` 依次对应 Normal、Crusher、Destroyer、AmphibiousDestroyer、AmphibiousCrusher、Amphibious、Subterrannean、Infantry、InfantryDestroyer、Fly、Water、WaterBeach、CrusherAll。仅比较同一决策同一移动类型的正数。−1 表示没有可用区域。地形扩展按可见样本的局部通行规则和相邻高度划分区域，不使用全图连通编号。仅连接同高或相差一级且有坡型的相邻格，桥下地面与桥面分开判断。不同编号可能源于视野或采样缺口。
- 启用 `match-info-v1` 后，已公开类型的规则包含 `speed`、`sight` 及主副武器 `primaryDamage/Range/Rof`、`secondaryDamage/Range/Rof`。速度为规则原值，视野以格计，射程以 lepton 计（每格 256），射击间隔以帧计。均为基础值，未计入作战时的加成或减免。

## 本席身份与生产实例

同一局、同一席位内，`uN` 跟随己方对象，临时离场、登车和返回不会换号。新局清空记忆。缺席不能证明死亡。控制权变化后立即停止沿用旧任务，重新核对本步候选、能力和目标。`passengers` 中的别名不能作为在场主体。敌方、盟友和中立别名按当前可见性与归属更新，不与本席键互换。

协商 `identity-v1` 后，`identityEvents` 首行是区间说明，批次序号复用本局单调递增的 `tick`。首份 `snapshot` 从当前帧开始。`interval` 的 `frame` 为上一快照帧，本步覆盖该帧之后到外层 `frame` 为止的变化。`gap`、缺项或跳号都表示不能完整接续，以当前己方快照重新建立可操作集合。事件只覆盖满足本席披露条件的变化。

| kind | 可用信息 |
| --- | --- |
| `transformed` | `fromId` 为上步己方对象，`toId` 为本步己方后继，`frame` 为转换完成后的帧号。`cause` 为 `deploy` 或 `undeploy`，包括基地车和奴隶矿场。 |
| `lost`、`sold`、`destroyed` | 只给前身 `fromId` 和帧号。确认换主或已转换但不能公开后继时只报 `lost`。不提供对方编号、攻击者或地点。 |
| `gained` | 只给本步己方 `toId` 和帧号，不关联原来的外部别名。 |

己方驻军建筑与吸收步兵的电厂在能核实完整本方名单时提供 `passengers`。空数组表示确认无人，缺项表示未知。不能用成员键对容器中的对象下令。敌方驻军人数和名单仍隐藏。

`productionJobs` 每步列出本席常规生产队列的在途实例，以及区间内结束的实例。`jobId` 在本局本席唯一。`category`、`type`、`startFrame` 是通道、型号和首次入队后的帧号。能确认来自本席已接纳的生产请求时，`tick/index` 指向原回复中的位置，包含此前被拒的项。回执仍以 `orderResults` 为准。

- `queued`、`building`、`paused` 和 `ready` 表示采样时状态。放置失败后仍持有原实例。`cancelled` 表示已取消，`interrupted` 表示从队列移除且没有确认交付。缺口后从当前列表恢复，不能补推已消失作业的结果。
- `placed` 和 `released` 分别表示已放置和出厂。`products` 是当前可公开的直接产物别名数组。已消耗或已不可见的产物可能没有别名。不会按类型或位置合并克隆、免费赠送、出售产生的步兵或卸载乘员。
- 接近观测上限时，裁判可省略实例和建筑名单，并标记事件缺口。已知的己方对象和命令回执优先保留。

## 建造条件与地图覆盖

支持 `terrain-intel-v1` 的 VERA 主机会在当前采样格发送 `siteFlags`。低 8 位是坡型，0 表示平坦。其余标志按从 0 开始的位号读取，例如 `(siteFlags & (1 << 10)) != 0`。字段缺失表示未知。所有信息只对当前决策有效。

| 位号 | 置位含义 |
| --- | --- |
| 8、9 | 地表规则允许陆地建筑、图块属于 WaterSet |
| 10、11 | 活的地形对象占格、有覆盖物（包括资源） |
| 12、13、14、15 | 墙、本席所有的墙、墙已到损坏阶段、覆盖物可碾压 |
| 16、17 | 桥体禁止普通建造、已识别的地面建筑占格 |
| 18 | 本步已公开的步兵、车辆或舰船锚点。隐形、未探测和未下发的单位不计入 |
| 19 | 本席当前可用的建造范围提供格 |
| 20、21、22 | 桥面可走、覆盖物归入墙或不可通行区域、岩石 |
| 23、24、25 | 地形对象阻挡移动、覆盖物阻挡移动、桥面过渡格 |

一般陆地建筑的静态阻挡可用 `(flags & 0x30cff) != 0 || (flags & 256) == 0` 初筛，另检查第 18 位。该检查不覆盖门、墙、激光围栏、水上建筑等特殊规则。沿地基的所有偏移逐格检查。未发现已知障碍也不能证明可建，实际放置仍查本步 `find_placeable`。本步 `deckZone` 为可行走桥面的四邻接分区，只连接同时采样到的桥格，不能与地表 `zones` 混用或跨步比较。不会查询不可见的远端桥头。

`terrainStatus` 按位组合。值 0 表示正常，1 表示实时采样有缺口，2 表示补充障碍不完整，4 表示有放置索引被省略，8 表示省略地表连通区，16 表示省略地格扩展。旧主机缺省时覆盖情况未知。`obstacles` 为采样范围之外、当前可见的地形对象、覆盖物及可识别建筑的补充列表，依次为 `[y*512+x, siteFlags, ...]`，最多 4096 对。它不含动态单位占用，也不授权地格动作。每步替换整份列表，离开视野后不得当作实时信息。只用 `exploredTerrain` 判断基础地形和探索状态。

公开型号表 `matchInfo.typeRules` 增加以下可选字段。规则按型号缓存，手动下单仍须检查本步能力。

- `foundation` 为相对放置原点的有符号偏移数组 `[dx0,dy0,dx1,dy1,...]`，保留非矩形地基。`adjacent` 为扩展距离，`baseProvider` 为型号的 BaseNormal 属性。实际供地还取决于归属、状态及盟友规则，查地格第 19 位。
- `speedType` 和 `movementZone` 分别对应 `passable` 位号与 `zones` 下标。无效值不应用作下标。`landCosts` 按地形类别 0–11 存储该型号的地表速度倍率，1000 表示原速，500 表示半速，0 表示不可通行，−1 表示无数据。估算耗时要用倍率的倒数。

## 国家编号

下表用于核对 `side` 与国家规则名。可选国家及提交数量以赛制和[提交规范](cpp-submission.md)为准。

| `side` | 阵营 | 国家规则名 | `side` | 阵营 | 国家规则名 |
| ---: | --- | --- | ---: | --- | --- |
| 0 | 盟军 | 美国 `Americans` | 5 | 苏联 | 利比亚 `Africans` |
| 1 | 盟军 | 韩国 `Alliance` | 6 | 苏联 | 伊拉克 `Arabs` |
| 2 | 盟军 | 法国 `French` | 7 | 苏联 | 古巴 `Confederation` |
| 3 | 盟军 | 德国 `Germans` | 8 | 苏联 | 俄国 `Russians` |
| 4 | 盟军 | 英国 `British` | 9 | 尤里 | 尤里 `YuriCountry` |

## 从本席观测做决策

- **时间和位置**。`tick` 从 0 开始计决策次数，`frame` 计引擎帧。VERA 每游戏秒 45 帧。坐标为整数逻辑格，`rally` 只表示公开集结格。
- **血量**。每档 5%，己方就近舍入，可见接触向下取整。存活对象最低显示 5%。
- **敌我识别**。`enemies` 仅含本席可辨认的敌人。失视后别名可能改变，保留情报时记录位置和时间。用 `owner` 对照 `players[].name` 可确认归属。`human` 表示引擎的人类控制槽，不能据此判断真人参与。
- **盟友与中立建筑**。`allies` 可显示本席迷雾中的盟友单位和建筑，别名以 `l` 开头，只能观察。`neutralBuildings` 单列可见的可占领或可驻军建筑，如油井 `CAOILD`。敌方建筑不公开驻军人数。
- **探索与视野**。`exploredTerrain` 每行从 `(x,y)` 起沿横向连续编码。`0–9`、`a–b` 表示已探索但当前不可见的 0–11 类地形，`g–r` 表示当前可见的同类地形，`f` 或缺失格表示没有探索数据。实时 `terrain` 只采样可见格。
- **资源与生产**。`kind == 5` 表示资源格，`gems: true` 表示彩矿。`object` 可含树木或矿柱，`overlay` 可含墙、桥面、岩石或箱子。供电不足会影响建造与部分设施。`production[].queued` 只计该型号额外排队数，不含在制件。

### 本方单位状态

- `mission` 是引擎当前执行的任务名，例如 `Guard`、`Move`、`Attack`、`Area_Guard`、`Enter`、`Harvest`、`Unload`、`Sleep`。`None` 表示没有已提交的任务，`Unknown` 表示无法识别。刚提交的命令可能还在排队。
- `moving` 是移动组件的运动状态。判断受阻还需比较几步内的位置变化。当前导航目标是地格时，`destinationX` 与 `destinationY` 成对出现。对象目标不展开为坐标。
- 有限弹药单位可读取 `ammo`、`maxAmmo` 和 `reloading`。0 发与没有该字段含义不同。补弹状态依据弹药计时器或机场对停靠飞机的服务阶段判断。补弹完成可用 `ammo == maxAmmo` 确认，武器开火间隔另计。
- 乘员登车后从 `units` 消失，卸载后以原别名重新出现。`passengers` 为空表示空载，缺失表示名单未知。

## 下单与工程约束

### 行军与路线

有 `exploredTerrain` 且单位具备相应能力时，`march` 和 `attack_march` 可指向迷雾或黑幕。引擎负责寻路，沿途障碍和对象仍需探索。

`march_path` 和 `attack_march_path` 的 2–6 个互异地格共占一个操作名额。坐标分量为 0–511，每格须满足单点行军要求。首点立即开始行军，后续点交给原生计划模式。重发会替换路线。同批多个单位若共用排队节点，从该处起的路线、动作及终点必须一致。首点不受此限制。

### 生产、攻击与运输

- `produce`、`hold`、`resume`、`cancel` 共用同一生产类别的操作名额。`place` 候选只覆盖部分可建地格。可用 [SDK 分页查询](../examples/cpp-sdk/README.md#可放置地格与命令事件) 搜索当前可生产或生产线上的建筑。启用 `placeable-v1` 后，SDK 合并 `actions` 中的 `place` 和可选 `placeable` 数组。每行形如 `{"type":"GAPOWR","category":"building","keys":[2052,2054]}`，`keys` 按 `y * 512 + x` 升序排列，仅含候选未覆盖的格子。已有候选使用原 ID，补充格就绪后使用 `r:{tick}:place:{type}:{x}:{y}`。放置占用同类别生产通道。索引只包含地基可见且按本席可见占用通过预检的格子。未探测的单位、移动预留及执行前的变化可能使实际放置失败，超出观测容量时会按类型整行省略。`sell` 会出售建筑，不能用来收起基地车。同一墙格每步只能卖一次。
- `attack` 和 `force_attack` 的执行者也可能是建筑。建筑只能对可辨认的敌人指定对象攻击，地格强攻可以使用当步候选。支持 `fire_ground` 的机动单位（如 V3）另可提交 `r:{tick}:fire_ground:{单位别名}:{x}:{y}`，带 `turret_fire` 能力的手控炮塔可提交 `r:{tick}:turret_fire:{建筑别名}:{x}:{y}`。两种请求均允许射程内的黑幕或迷雾格。RA Arena 直接提交引擎的地格强攻命令，原生鼠标点击黑幕时则可能改为移动。V3 火箭飞行时可以揭示沿途地格，不保证照亮指定落点。回执仅表示命令处理结果，不能证明有目标、已开火或已命中。即使没有手动候选，防御建筑仍可能自动开火。
- 受损的己方建筑可提供 `repair`。维修期间会提供 `stop_repair`，选择该候选即可停止后续维修支出。之后如仍需维修，可重新选择 `repair`。每步只对同一建筑提交一个动作。
- 若房间允许主动投降，存活席位的候选中会出现 `surrender`。直接提交该候选的 ID，无需指定单位或目标。投降立即生效且不可撤销，队友可以继续对局。
- 工程师用 `capture` 占领，用 `engineer_repair` 进入受损己方建筑维修。`enter` 和 `garrison` 用于符合条件的建筑。维修 IFV 可显示 `mode: "repair"` 并提供 `repair_vehicle`。
- 每席每步的 `board` 与 `repair_vehicle` 候选合计最多 64 条，还受目标动作总数限制。直接登车请求不占这 64 条候选。即使权限合法，单件尺寸或载具状态也可能阻止接载。靠岸后若没有卸载候选，检查地形和当前任务。

### 超武与投射体

- `superweaponTimers` 按逻辑帧计本席超武剩余时间。断电暂停时保留余量，`draining` 表示持续效果消耗中。每步最多操作一次超武，须以当步 `superweapons` 列表确认发射权限。
- 敌方公开倒计时取剩余帧数除以 15 的整数部分，显示 0 时仍可能尚未就绪。
- `enemyProjectiles` 仅含视野内可绘制的投射体，排除已知己方和盟友发射物，保留归属未知的点。坐标向下取整到 16 的倍数，同一位置可有多个点。没有稳定编号、来源或目标，短暂飞行可能跨过两次采样。

## 常用规则 ID

这些是常见 ID，不是保证可生产的白名单；以本步 `produce` 候选为准。有些国家特有单位、公民或任务对象不列在此表。

| 类别 | 盟军 | 苏联 | 尤里 |
| --- | --- | --- | --- |
| 基地车 / 建造厂 | `AMCV` / `GACNST` | `SMCV` / `NACNST` | `PCV` / `YACNST` |
| 电厂 | `GAPOWR` | `NAPOWR` | `YAPOWR` |
| 矿场 / 矿车 | `GAREFN` / `CMIN` | `NAREFN` / `HARV` | `YAREFN` / `SMIN` |
| 兵营 | `GAPILE` | `NAHAND` | `YABRCK` |
| 战车工厂 | `GAWEAP` | `NAWEAP` | `YAWEAP` |
| 雷达 / 作战实验室 | `GAAIRC` / `GATECH` | `NARADR` / `NATECH` | `NAPSIS` / `YATECH` |
| 维修厂 / 粉碎机 | `GADEPT` | `NADEPT` | `YAGRND`（粉碎机） |
| 常见步兵 | `E1`、`ADOG`、`GGI` | `E2`、`DOG`、`FLAKT`、`SHK` | `INIT`、`YURI`、`BRUTE` |
| 常见载具 | `MTNK`、`FV`、`MGTK`、`SREF` | `HTNK`、`HTK`、`APOC`、`V3` | `LTNK`、`YTNK`、`MIND` |
| 常见空军 | `ORCA` | `ZEP` | `DISK` |
