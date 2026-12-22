# RA Arena C++ Bot 开发手册

正式提交只收 C++20 源码及 `bot.json`。先查阅[机器可读接口定义](../examples/cpp-sdk/arena.toml)，从[最小 C++ 模板](../examples/ladder/minimal-cpp-bot/)起步，使用 `ra_arena_bot.hpp` 的 `Value` 和 `run`，或自行实现同一个 [Bot 进程协议 v2](bot-protocol.md)。每席每局独立进程；可在内存中保留自己的策略状态，不通过文件、网络或其他席位共享。战术与生产不要求使用机器学习。

## 指令回执

把本步返回的指令列表存到下一次决策。`orderResults` 中的 `tick` 指向原决策，`index` 是原列表从 0 开始的下标。单条回复的下标为 0。等待没有回执。例子中，第一条指令无效，第二条已入队。

```json
[{"tick":7,"index":0,"status":"refused","reason":"unknown_action"},
 {"tick":7,"index":1,"status":"admitted"}]
```

`submitted` 表示已提交但后端未提供入队结果。`admitted` 只确认引擎接纳，登船是否成功还要看乘客清单。`refused` 表示未执行。检查 `reason` 后再调整策略。

| 原因 | 处理方式 |
| --- | --- |
| `wrong_tick`、`invalid_id`、`wait_in_batch` | 使用本步编号和字符串 ID。等待时返回空列表。 |
| `unknown_action` | 核对本步候选、请求参数、单位能力及目标可见性。 |
| `duplicate_channel`、`path_conflict` | 同一通道保留第一条有效指令。共用路径节点时检查后续路线。 |
| `order_limit` | 仅处理前 `maxOrdersPerStep` 项，超出部分合并为一条，指向首个越界下标。 |
| `engine_validation`、`not_admitted` | 主机未通过校验或引擎没有接纳。重新检查单位和目标状态。 |
| `late` | 实时模式下超出本次决策截止时间。 |

## 战术观测

支持 `observations-v1` 的 VERA 主机提供以下可选字段。缺失表示未知。旧二进制格式无法表示扩展时，SDK 自动接收 JSON。观测接近 1 MiB 上限时，裁判先省略 `zones`，仍超限再省略地格扩展。

- 本方单位和建筑的 `weaponReady` 表示冷却结束。`target` 使用当前可见对象别名，格目标使用 `targetX/Y`。`targetInRange` 和 `canFireAtTarget` 读取引擎对当前目标的判定。没有公开目标时两者为假。
- `online` 表示建筑在线。`underConstruction`、`deployed`、`cloaked`、`parasite` 分别表示正在建造、完全展开、完全隐形和被寄生。`facing` 与可选 `turretFacing` 按一圈 256 级编码。`experience` 是截断的百分数，100 为老兵、200 为精英。`experienceBits` 是原始单精度数的 32 位有符号表示。
- `terrain[].height` 是地格层级。`bridgeDeck` 取 0、1、2，依次表示无桥面、结构桥面、完好的普通桥覆盖物。`obstructed` 检查地面建筑、墙和不可通过的覆盖物。`ore` 是当前剩余矿石或宝石的名义总价值，单位为资金。
- `passable` 是地表通行位掩码，从最低位起为 Foot、Track、Wheel、Hover、Winged、Float、Amphibious、FloatBeach。它不包含建筑阻挡。
- `zones` 依次对应 Normal、Crusher、Destroyer、AmphibiousDestroyer、AmphibiousCrusher、Amphibious、Subterrannean、Infantry、InfantryDestroyer、Fly、Water、WaterBeach、CrusherAll。仅比较同一决策同一移动类型的正数。−1 表示没有可用区域。按可见采样内相邻且引擎区域相同的格子编号，桥下地面与桥面分开判断。不同编号可能源于视野或采样缺口。
- 启用 `match-info-v1` 后，已公开类型的规则包含 `speed`、`sight` 及主副武器 `primaryDamage/Range/Rof`、`secondaryDamage/Range/Rof`。速度为规则原值，视野以格计，射程以 lepton 计（每格 256），射击间隔以帧计。均为基础值，未计入作战时的加成或减免。

## 国家编号

`bot.json` 的 `sides` 声明所支持的国家；没有指定 `lineup[].side` 等席位覆盖时，裁判使用该声明。按[提交规范](cpp-submission.md)填写 1–10 个互不重复的编号。

| `side` | 阵营 | 国家规则名 | `side` | 阵营 | 国家规则名 |
| ---: | --- | --- | ---: | --- | --- |
| 0 | 盟军 | 美国 `Americans` | 5 | 苏联 | 利比亚 `Africans` |
| 1 | 盟军 | 韩国 `Alliance` | 6 | 苏联 | 伊拉克 `Arabs` |
| 2 | 盟军 | 法国 `French` | 7 | 苏联 | 古巴 `Confederation` |
| 3 | 盟军 | 德国 `Germans` | 8 | 苏联 | 俄国 `Russians` |
| 4 | 盟军 | 英国 `British` | 9 | 尤里 | 尤里 `YuriCountry` |

## 从本席观测做决策

- `tick` 是从 0 开始的决策号，`frame` 是本席引擎帧。VERA 每游戏秒 45 逻辑帧；正式间隔 16 帧。`rally` 是公开集结格，不是即时敌方位置。坐标是整数逻辑格。
- `units`、`buildings` 是本方对象；血量是以 5% 为单位的量化百分比。本方血条就近舍入，可见接触对象向下取整。存活对象最低显示 5%。`enemies` 仅含本席可辨认的敌方；对象失去视野后可能换别名。`neutralBuildings` 单列当前可见的可占领或可驻军中立建筑，如油井 `CAOILD`。`players` 若提供，可把可见敌方对象 `owner` 与 `players[].name` 对照；不透露黑幕中的位置、资产或资金。`human` 表示引擎的人类控制槽，不等于真人。按位置和新鲜度保存自己的情报，不用上一步别名下令。
- `allies` 共享盟友的在场单位和建筑，支持在本席迷雾中查阅，包含归属、位置、类型、血量以及可用的星级、维修模式、装载量和驻军信息。盟友别名以 `l` 开头，不能用来指挥盟军。
- `exploredTerrain` 是探索底图。每行 `{y,x,cells}` 从 `x` 开始连续编码。`0–9`、`a–b` 表示已探索但当前不可见的 0–11 类基础地形，`g–r` 表示当前可见的同类地形，`f` 或缺失格表示尚无探索数据。SDK 的 `explored_cell_at` 可查询格子的 `kind` 和 `visible`。用 `cell_sample(view, x, y)` 读取本步视野与实时地形。格子已失视时只保留视野状态，缺少探索数据时视野为未知，仍可读取本步提供的采样。返回的物件和覆盖物名称只在本次回调内有效。
- 协商 `match-info-v1` 后，`matchInfo.map.name` 给出当前地图的文件名或逻辑名（不含路径，例如 `XMP32S8.MAP`），并另有 `width`、`height`、`coordinates` 和 `theater`。地图名不由地形样本推断；未收到公开快照时保持未知。
- 有 `exploredTerrain` 时，具有相应能力的己方单位可以用 `march` 或 `attack_march` 向迷雾或黑幕内的地格下令。引擎按单位移动规则寻路；目标格的障碍和对象需要实际探索才会出现在观测里。
- 本步能力含 `march_path` 或 `attack_march_path` 时，可一次提交 2 至 6 个互不重复的地格。例如 `ra_arena::request::march_path(tick, actor, {{41, 82}, {46, 84}, {48, 85}})` 生成一条请求，只占一个单位的一个操作名额。坐标分量均在 0 至 511 之间，每个地格须满足同类单点行军的地图和视野要求。未提供路径能力时继续用原单点接口。
- 首点开始行军，后续地格交给原生计划模式。任务未变且仍在前进时，可省略该单位的新命令。重发会替换原路线。新目标、受阻或危险出现时可另行改令。一个批次中，多个单位的排队节点一旦重合，从那里起的后续地格和动作须一致，包含同时结束。首点不参与这个限制。
- `economy`（若提供）含 `credits`、`powerOutput`、`powerDrain`；供电不足会影响建造与部分设施。`production` 列出生产类别、规则 `type`、`progress`（0–100）、`state`（`building`、`paused`、`ready`、`queued`）及 `queued`（该型号额外排队数，不含在制件）。
- `terrain` 为可见格采样，不是整张地图；`kind == 5` 是资源格，`gems: true` 标示彩矿，`object` 可报告树木或矿柱（如 `TIBTRE01`），`overlay` 可报告墙、桥面、岩石或箱子。若提供 `cargo`，它是矿车的载矿量。可驻军建筑的 `occupants` 和 `capacity` 分别为驻军人数和容量，敌方建筑不报告现员。
- 本方运输载具的 `occupants` 是实际乘员数，`capacity` 是总舱位。空载返回 0 人，缺字段表示未知。车辆可能占多个舱位。若 `passengerSizeUsed` 缺省，已用舱位等于 `occupants`。例如载有一辆占 3 格的车时，`occupants=1`、`capacity=12`、`passengerSizeUsed=3`，还剩 9 格。实际能否登车还受单件尺寸等规则限制。

### 本方单位状态

- `mission` 是引擎当前执行的任务名，例如 `Guard`、`Move`、`Attack`、`Area_Guard`、`Enter`、`Harvest`、`Unload`、`Sleep`。`None` 表示没有已提交的任务，`Unknown` 表示无法识别。刚提交的命令可能还在排队。
- `moving` 是移动组件的运动状态。判断受阻还需比较几步内的位置变化。当前导航目标是地格时，`destinationX` 与 `destinationY` 成对出现。对象目标不展开为坐标。
- 有限弹药单位可读取 `ammo`、`maxAmmo` 和 `reloading`。0 发与没有该字段含义不同。补弹状态依据弹药计时器或机场对停靠飞机的服务阶段判断。补弹完成可用 `ammo == maxAmmo` 确认，武器开火间隔另计。
- `passengers` 列出舱内本方单位的别名，例如 `["u3", "u9"]`。乘员在舱内不能单独下令，卸载后重新出现在 `units`，别名保持不变。空名单与未提供名单含义不同。

## 下单与工程约束

优先从本步 `actions` 选择 `id`，用 `actionIds` 数组回复，空数组表示等待。参数化请求按[协议](bot-protocol.md#握手与帧格式)构造：`capabilities` 只表示本步执行者及参数形状，目标还须通过引擎的视野、所有权及状态校验。候选不是执行回执，提交成功也不保证到达或产生伤害；可用[本席 trace](trace.md)查看回执。

- 不超过本步 `maxOrdersPerStep`；每单位或建筑每步最多一令；`produce`、`hold`、`resume`、`cancel` 每生产类别每步合计最多一令。生产类别为 `building`、`defense`、`infantry`、`vehicle`、`aircraft`、`naval`。同一步只可操作一次超武，同一墙格只卖一次。
- 当前步的动作 ID、执行者/目标别名不能跨步使用；过期、非法、重复或超限的回复可能导致弃权。合法批内按序提交，较早的命令改变局面后，较晚的命令也可能失效。
- 完整模式从基地车开局：先找 `deploy`，再从 `produce` 选当前科技允许的型号，及时用 `place` 安放就绪建筑（候选不是格子的穷举）。`repair` 是建筑扳手，`sell` 是出售，不是收车。矿车用 `harvest`；战斗优先用 `attack` 对可见对象，或 `attack_move` 前往候选格。额外能力（如 `stop`、`scatter`、`guard`、`force_attack`、`set_rally`、`primary_factory`）仅在本步提供时使用。
- 在 VERA20K 对局中，`attack` 和 `force_attack` 的 `unit` 也可能来自 `buildings`。有 `target` 的建筑攻击只指向当前可辨认的敌人。没有 `target` 的 `force_attack` 只能使用当步提供的地格候选。历史位置和已探索地形不能替代候选。防御建筑仍可自动索敌，未列出手动候选也可能开火。
- 工程师的 `capture` 与 `engineer_repair` 分别用于占领和进入受损己方建筑维修。上运输载具可选 `board` 候选，或在乘员具有 `board` 能力时用 `ra_arena::request::board(tick, unitId, transportId)` 指定本方载具。登船时让载具停稳，避免反复改令。收到指令后，等载具的 `occupants` 增加再出发。乘员在舱内时从 `units` 消失。靠岸后按 `unload` 候选卸载，等乘员重新出现。没有卸载候选也可能是地形或当前任务不允许卸载。VERA 每席每步的 `board` 和 `repair_vehicle` 合计最多 64 条，且受目标动作总数限制。直接请求不受这 64 条候选的限制。对象和权限合法但暂时无法接载时，该次请求不产生引擎命令。`enter` / `garrison` 作用于符合条件的建筑。维修 IFV 可报告 `mode: "repair"`，并提供 `repair_vehicle`。
- `disguise`、`infiltrate`、`plant_c4`、`detonate` 等特殊动作以本步候选或能力为准。超武开启时，从 `superweapons` 读取可发射的武器和 `cell` / `none` 目标形状。
- `enemySuperweaponTimers` 提供敌方界面公开的 `player`、`type` 和 `displaySecondsRemaining`。显示秒数按界面规则取剩余帧数除以 15 的整数部分。显示 0 不保证已经就绪。没有敌方可执行请求或精确帧数。
- `enemyProjectiles` 只给当前视野内可绘制的投射体位置 `{x,y,z}`。每格 256 个坐标单位，向下取整到 16 的倍数。排除已知己方和盟友发射物，无法归属的可见点保留。按坐标排序，同一位置可有多个点。没有来源、目标、速度、稳定编号、预计命中或历史。允许用自己观察到的各帧推断运动。短暂出现的点可能落在两次观测之间。
- 两个数组都可缺省。无公开内容或旧主机未提供时按空集合处理。
- VERA 提供的可选 `superweaponTimers` 列出本席已获得的超武，包括 `type`、`state` 和 `framesRemaining`。状态表示空闲（`idle`）、充能（`charging`）、暂停（`paused`）、已充满（`ready`）或持续效果消耗中（`draining`）。剩余量以逻辑帧计，断电暂停时保留。发射前仍须确认该类型在本步的 `superweapons` 中，并选择合法目标。
- 禁止利用漏洞作弊。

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

可从最小模板的「展开 → 建造、放置 → 出兵 → 接战」闭环扩展。先确认不弃权且能在两图运营，再优化经济、侦察和目标选择；开 `--trace own --trace-bot contestant` 对照候选与实际选择。公开自测可加 `--review`，在赛后查询[全图 JSON 快照、双方操作与基础统计](agent-review.md)。正式预算、地图与自测见[评测规范](evaluation.md)。
