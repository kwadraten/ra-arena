# RA Arena Bot 游戏机制与观测语义

字段和动作定义见 [arena.toml](../examples/cpp-sdk/arena.toml)，C++ 调用方法见 [SDK 指南](../examples/cpp-sdk/README.md)。本手册解释如何判断指令是否生效、解读战场信息和核对规则 ID。

## 指令回执

用 `orderResults` 的 `tick` 和从 0 开始的 `index` 对照原决策的指令列表。等待没有回执。

- `submitted` 表示已提交，后端未报告是否入队。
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
- `terrain[].height` 是地格层级。`bridgeDeck` 取 0、1、2，依次表示无桥面、结构桥面、完好的普通桥覆盖物。`obstructed` 检查地面建筑、墙和不可通过的覆盖物。`ore` 是当前剩余矿石或宝石的名义总价值，单位为资金。
- `passable` 是地表通行位掩码，从最低位起为 Foot、Track、Wheel、Hover、Winged、Float、Amphibious、FloatBeach。它不包含建筑阻挡。
- `zones` 依次对应 Normal、Crusher、Destroyer、AmphibiousDestroyer、AmphibiousCrusher、Amphibious、Subterrannean、Infantry、InfantryDestroyer、Fly、Water、WaterBeach、CrusherAll。仅比较同一决策同一移动类型的正数。−1 表示没有可用区域。按可见采样内相邻且引擎区域相同的格子编号，桥下地面与桥面分开判断。不同编号可能源于视野或采样缺口。
- 启用 `match-info-v1` 后，已公开类型的规则包含 `speed`、`sight` 及主副武器 `primaryDamage/Range/Rof`、`secondaryDamage/Range/Rof`。速度为规则原值，视野以格计，射程以 lepton 计（每格 256），射击间隔以帧计。均为基础值，未计入作战时的加成或减免。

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

- `produce`、`hold`、`resume`、`cancel` 共用同一生产类别的操作名额。`place` 候选只覆盖部分可建地格。可用 [SDK 分页查询](../examples/cpp-sdk/README.md#可放置地格与命令事件) 搜索当前可生产或生产线上的建筑。启用 `placeable-v1` 后，SDK 合并 `actions` 中的 `place` 和可选 `placeable` 数组。每行形如 `{"type":"GAPOWR","category":"building","keys":[2052,2054]}`，`keys` 按 `y * 512 + x` 升序排列，仅含候选未覆盖的格子。已有候选使用原 ID，补充格就绪后使用 `r:{tick}:place:{type}:{x}:{y}`。放置占用同类别生产通道。索引只包含地基可见且通过建造检查的格子，超出观测容量时会按类型整行省略。`sell` 会出售建筑，不能用来收起基地车。同一墙格每步只能卖一次。
- `attack` 和 `force_attack` 的执行者也可能是建筑。建筑只能对可辨认的敌人指定对象攻击，无目标对象的强攻须用当步地格候选。即使没有手动候选，防御建筑仍可能自动开火。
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
