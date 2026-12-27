# RA Arena MoonBit 开发者工具包

## 模式说明

RA Arena 的 `gameMode` 对应 VERA20K 从原版 `MPModesMD.ini` 读取的多人模式。VERA20K 将模式覆盖 INI 作为 `RulesLayerKind::GameMode` 规则层，加载在基础 `RULESMD.INI` 之后、地图 `Scenario` 规则之前；模式会改变科技等级、前置建筑和单位可用性，不能只按基础 `rulesmd.ini` 硬编码。模式由对局配置的 `gameMode` 决定，不要从地图名推断模式。

### 读取当前模式

- 用 `mode_domain()` / `mode_domain_is(b"yr")`、`mode_id()` / `mode_id_is(b"...")`、`mode_mode_class()` / `mode_mode_class_is(b"...")`、`mode_original_row()` 读取本席公开的模式快照。
- `mode_id()` 是下表的小写名称；`mode_original_row()` 返回原版 `MPModesMD.ini` 的启动行号；`mode_domain()` 在标准 YR 对局中为 `"yr"`。
- `game_mode_class()` / `mode_mode_class()` 返回模式类，可能是 `Battle`、`FreeForAll`、`Cooperative` 或 `ManBattle`。`ManBattle` 被 `megawealth`、`duel`、`meatgrind`、`navalwar` 共用，**不能只凭模式类判断具体玩法**，应优先使用 `mode_id_is(...)` 或 `mode_original_row()`。
- 函数返回 `None` 或 `*_is(...)` 返回 false（缺少能力或宿主未提供公开信息）时保持未知，不要从模式类或地图推测具体规则；只依据本步公开候选、`tech_allowed`、`starting_unit` 和规则查询决策。
- 模式的最终影响以 `rule_*`、`technology`、`tech_allowed`、`starting_unit` 等公开查询结果和本步候选为准。

| `mode_id_is` 名称 | 配置值 | `mode_original_row()` | `mode_mode_class()` | 覆盖文件与主要规则影响（VERA20K 源码） |
| --- | --- | --- | --- | --- |
| `battle` | `yr:battle` | 1 | `Battle` | `MPBattleMD.ini`：标准多人对战，仅设置 `AlliesAllowed=yes`，无额外科技限制 |
| `freeforall` | `yr:freeforall` | 2 | `FreeForAll` | `MPFreeForAllMD.ini`：`AlliesAllowed=no`，禁止结盟的自由混战 |
| `cooperative` | `yr:cooperative` | 3 | `Cooperative` | `MPCoopMD.ini`：合作任务模式；RA Arena 使用 2 名外部控制者与 2 个固定 AI 的队伍配置 |
| `megawealth` | `yr:megawealth` | 5 | `ManBattle` | `MPMWMD.ini`：各类矿石 `GrowthPercentage`/`SpreadPercentage` 设为 0（矿石不生长、不蔓延）；`HARV`/`CMIN`/`SMIN`、各矿场和矿石精炼器设为 `TechLevel=11`；工程师可作为起始单位，部分工厂、雷达、船厂前置改为兵营/电厂加建造厂等 |
| `duel` | `yr:duel` | 6 | `ManBattle` | `MPDuelMD.ini`：将 `DOG`/`ADOG` 设为允许作为起始单位，`MTNK`/`E1`/`GGI`/`HTNK`/`E2`/`INIT`/`LTNK` 设为不允许作为起始单位；其余规则沿用基础规则 |
| `meatgrind` | `yr:meatgrind` | 7 | `ManBattle` | `MPMeatMD.ini`：纯地面战斗，多个海军/空军/高级单位、超武、高科技建筑与船厂设为 `TechLevel=11`，保留基础地面战与基础防御 |
| `navalwar` | `yr:navalwar` | 8 | `ManBattle` | `MPNavalMD.ini`：海战模式，禁用主战坦克、高级地面单位、多类空军/特殊单位和超武（`TechLevel=11`），海军与部分基础单位仍可用 |
| `teamgame` | `yr:teamgame` | 9 | `Battle` | `MPTeamMD.ini`：`MustAlly=yes`、`AllyChangeAllowed=no`，要求预先组队并锁定同盟 |

其中 `TechLevel=11` 表示被模式覆盖到正常多人科技上限之外，从而阻止该类型在正常生产链中建造；开局已配置的单位仍可能存在。最终可用性以本席公开规则和本步候选为准。自定义或未知模式 ID（如合成样例中的 `custom`）应保留未知并按公开规则处理。显式模式的配置与主机要求见 [docs/matches.md](../../docs/matches.md#实验模式与固定-ai)。

## 其他说明

导出包自测需要 Python 3.11 或更新版本、MoonBit 工具链和本地 RA Arena Wasm 测试宿主。在包目录运行 `python selftest.py --worker PATH_TO_WORKER`，把参数替换成宿主可执行文件路径。如果 PATH 中已有 `ra-arena-wasm-worker`，可以省略该参数。脚本在本机运行自己编译的示例，不需要游戏素材。

`minimal/bot.mbt` 用于开局测试。`rules/bot.mbt` 用展开动作表示读到了合成样例预期的规则。每份模式样例独立启动，阶段样例连续运行两步。脚本还会在内存中改变科技限制和目标截止帧，确认示例会等待。修改开局策略后加 `--rules-only` 可单独运行规则检查。

用 `moon build --target wasm --release` 构建。修改 `minimal/bot.mbt`，保留三个回调和导出内存。直接使用标准 wasm 目标。模块大小最多 8 MiB，线性内存最多 32 MiB。不要引入 WASI、启动段或 SIMD。

这个示例针对开局只有一辆可展开基地车的合成场景。它取得本席、查询可见车辆并下达一次展开命令。自测时，向本地测试宿主依次输入一行 `BOOT` 和一行 `observation.json`，首行应为 ready，第二行与 `expected.json` 按 JSON 值比较。模块通过导入函数读写，JSON 由宿主处理。`bot.json` 中的模块路径相对于本目录。

`arena.toml` 列出实验宿主的导入、属性、命令、布局、状态和上限。零引用表示空值。读取失败或失视时丢弃旧引用。分页查询须沿用返回的游标，游标为零时结束。只能使用本席视角。无效调用同步返回 `STATUS_REFUSED`，保留本步之前的有效命令。所有模板的 worker 默认请求分块对局信息、放置查询和命令事件。用 `order_result(i, out)` 读取上次提交结果，按制表符分隔决策号、下标、状态、提交原因、事件和事件原因，从 0 起读至无记录。

无对应事件时末两列为空。事件为 `Commanded` 或 `OrderRefused`，成功时末列为空。已入队仍可能被拒绝。没有执行者的全局命令成功时没有事件。执行者收到指令也不保证任务最终完成。

首个决策步按顺序执行初始化、场景开始和帧回调。之后仅在决策步执行帧回调，默认间隔 16 帧。原版宿主按帧调用，每帧 50 万操作。实验宿主按进程计时。独立测试宿主的操作数保护上限见 `arena.toml` 中的 `worker_ops.standalone`，裁判托管时见 `worker_ops.arena`。每步所有回调共用一份操作额度。操作数不折算成 CPU 时间。示例用于本地测试，尚未开放正式参赛。

`opening/bot.mbt` 演示盟军建造、训练和移动。使用一辆基地车开局。原版电脑席需要主动领取产品，Arena 的人类席自动领取，`TakeProduct` 在该宿主返回 `Unsupported`。放置查询仅支持本席可见的合法候选，不能从缺失的结果推断地形。技术名称查询限于本席已知类型。

用 `game_mode_class()` 读取标准 `GameMode` 属性对应的模式类。海战、生死斗、巨富和抢地盘都可能返回 `ManBattle`。需要识别具体模式时，读取 `mode_domain()` 和 `mode_id()`，保留未知 ID。未提供相应公开信息时返回 `None`，此时不要从模式类推断具体规则。完整模式表与读取方式见上文「模式说明」。

包内 `arena.toml` 的 `queries` 按房间信息、房间选项、类型规则、当前目标和地图知识分组。每个字段列出可用函数或 `get` 属性。`support` 记录本席可用的导入、回调、属性、订单、范围和名称种类。`find_placeable(house, product, origin, radius, after)` 按本席、建筑类型和圆形范围按本席可见占用预检地基。半径为 lepton（每格 256）。从 0L 开始，本步沿用 page.next 至 0L。可提前查询可生产或生产中的类型，就绪后用 `order(house, CMD_PLACE_READY_BUILDING, 0L, target, product)` 提交。没有类型索引时正向筛选已有候选。本席自动收取移动产品，`TakeProduct` 会返回 `Unsupported`。

实验宿主按席缓存本局已公开的生产规则。用 `technology` 得到类型引用后，可通过 `get` 读取 `PROP_COST` 基础价格和 `PROP_POWER` 带符号电力值。读取失败表示未知。已知类型不一定能立即生产，未公开的类型也可能只缺少前置条件。

`prerequisites_met(b"E1")` 和 `covers_base_price(house, b"E1")` 分别检查本席建筑能否满足公开清单中的前置条件，以及当前余额能否覆盖基础价格。前置条件会随建筑变化。余额检查不计折扣。缺少数据时返回 `None`。本步能否下单以引擎为准。

`tech_allowed` 比较基础科技需求与房间上限，`starting_unit` 查询初始配兵资格。返回 `None` 表示未知，两者均不保证当前满足生产条件。`modes.json` 提供同一合成地图上的三种模式和一份未知目标场景，每份是独立的首帧。示例根据公开规则训练 E1、ADOG 或 GGI，规则未知时沿用 E1 开局。

在 RA Arena 中，`CMD_MOVE` 和 `CMD_ATTACK_MOVE` 优先使用目标格完全匹配的公开候选。若没有匹配候选且单位具备相应的远距离移动能力，裁判按 `march` 或 `attack_march` 处理。可以指向未探索区域，实际移动受地形与寻路限制。提交成功不等于抵达。

在 Arena 上用 `known_land(house, 2, after)` 分页查询已探索的基础水域。游标从 0 开始，即使空页也应跟随非零 `next`。用 `get(cell, PROP_LAND_TYPE)` 查询已知基础地形，缺样时返回 `None`。`PROP_REVEALED` 只代表已有探索记录。静态地形不能证明当前视野、可通行性或连通性。

`read_page(page, property)` 一次读取页内全部引用的同一属性。仅使用结果前 `page.count` 项。空页或任一读取失败时返回 `None`。原版宿主的地形权限可能不同。

`defense.json` 的两个连续决策帧演示单个公开目标如何切换。用 `objective_kind_is(b"phase_transition")` 判断当前倒计时是否仅切换阶段，`deadline_frame()` 返回当前目标的截止帧，未知时为 `None`。进入第二阶段后防守席看到 `hold`，进攻席看到 `eliminate`。

### 房间公开快照

`initial_mcv_redeploy()` 读取开局重部署设置，`current_mcv_redeploy()` 读取最近一次公开更新的值。两组函数覆盖 `arena.toml` 中 `room_strings` 的全部房间选项。用 `revision()` 和 `effective_frame()` 查看最近更新的版本及生效帧。缺少快照、字段或宿主支持时，数值和开关返回 `None`，明确关闭才返回 `Some(false)`。

`map_name()` / `map_name_is(b"XMP32S8.MAP")` 读取地图文件名或逻辑名（不含路径）；`map_width()`、`map_height()` 以格为单位。用 `map_theater_is(b"SNOW")`、`map_coordinates_is(b"rx-ry")` 判断环境和坐标系。未匹配也可能是信息缺失。`competitor_seats()` 排除预留 AI，`mode_original_row()` 返回已知的原版启动行。

多目标阶段用 `objective_kind_is(b"all")` 或 `objective_kind_is(b"any")` 判断组合方式。条件序号从 0 起，最多 8 项。例如 `goal_kind_is(0, b"score")` 和 `goal_points(0)` 读取第一项的分数要求。`goal_target_is(1, b"site1")` 可核对第二项是否指向已公开的同一站点。条件均描述防守队的任务。

`deploy_offered(actor)` 检查本步该对象的展开候选。RA Arena 支持此查询时，`deploy_mcv` 找不到候选会返回 false 并跳过提交。未提供候选查询的宿主返回 `None`，继续使用原有的展开请求。

### 已探索水域

`survey_water(x, y, width, height, ax, ay, bx, by)` 只查询本席已探索的静态地形。在以 (x, y) 为左上角的矩形内，检查两个绝对坐标间能否通过上下左右相邻的水格连通。面积上限为 4096 格。超限、端点在矩形外或缺少地形接口时不返回调查结果。

`sampled` 是已知格数，`water` 是已知水格数。`connected` 为真表示存在已确认的水路，为假表示即使把未知格当作水也无法在矩形内连通。其余情况返回未知。该结果不涉及动态障碍、矩形外路线或具体单位的通行能力。

### 公开类型规则

使用 `rule_build_frames(code)`、`rule_build_limit(code)` 和 `rule_tech_level(code)` 读取基础逻辑帧数、原始有符号建造上限和科技等级。对前置、生产类别和静态特性，分别使用 `rule_prerequisites_count`、`rule_factories_count`、`rule_capabilities_count` 查询条数，以对应的 `_at(code, index)` 从 0 开始读取。未知列表返回 `None`，已知空表返回 `Some(0)`。

例如 `same_bytes(rule_factories_at(b"E1", 0), b"infantry")` 判断生产类别。此函数逐字节比较，避免部分编译器为字节串相等比较生成不受支持的 SIMD 指令。生产类别不代表已拥有生产设施，静态特性也不代表本步可下令。

### 生产队列

用 `get(house, PROP_FACTORY_NAVAL_PROGRESS)` 读取本席船厂的生产进度。将 `NAVAL` 替换为 `BUILDING`、`DEFENSE`、`INFANTRY`、`VEHICLE` 或 `AIRCRAFT` 可查询其他类别。

- `TYPE` 是当前产品的类型引用，可与 `technology` 的结果比较。没有当前产品时为 0。
- `PROGRESS` 为 0 到 100 的整数百分比。暂停保留进度。`READY` 为 1 表示已完成。
- `QUEUED` 包含当前产品和排在后面的所有产品，按本席可见的队列统计。后续产品与当前产品的类型可以不同。

没有生产设施时以上结果为 0。接口不受支持时返回 `None`。Arena 自动领取步兵、车辆、舰船和飞机，针对这些类别的 `TakeProduct` 返回 `Unsupported`。

### 当前视野与地形样本

`cell_sample(x, y)` 读取本步公开的格子信息。没有探索记录也没有样本时返回 `None`。用 `visible` 区分可见、曾探索但已失视、没有视野标记三种情况。即使格子可见，也可能没有动态样本。

`live_kind` 是当前地形样本，`gems_marked` 只表示收到宝石标记。`object_name` 和 `overlay_name` 为本步公开的对象与覆盖物代码。失视后这些字段不保留。历史基础地形仍用 `PROP_LAND_TYPE` 查询。

### 模式与当前目标

用 `mode_domain_is(b"yr")`、`mode_id_is(b"navalwar")` 核对模式。模式类可能被多种玩法共用。用 `objective_state_is` 区分 `none`、`unknown`、`unpublished` 和 `available`。缺少能力时所有判断均为假。

`objective_id(i)`、`objective_kind(i)`、`objective_stage(i)`、`objective_status(i)`、`objective_source(i)`、`objective_public_target(i)` 和 `objective_deadline_frame(i)` 按公开目标列表读取，缺失时返回 `None`。第 0 项是当前主目标，后续 1 到 8 项是当前阶段条件。便捷函数 `goal_kind_is(0, ...)` 对应列表第 1 项。目标 ID 不能用作单位引用。

### 随机数

`random_between(lo, hi)` 返回包含两个端点的随机整数。下界大于上界时返回 `None`，不会消耗随机数。在 RA Arena 中，每席拥有独立的确定性随机流。原版宿主的随机序列可能不同。

## 对象生命值

`get(handle, PROP_HEALTH_PERCENT)` 读取本席已知的血量百分比。Arena 仅提供以 5% 为单位的公开数值，`Some(0L)` 也可能表示血量不足一档。缺少血条或句柄失效时返回 `None`。可用 `read_page(page, PROP_HEALTH_PERCENT)` 整页读取。原始 HP 和最大 HP 未开放。

## 查询与下单

`find(house, after)` 查询己方对象，`find_visible` 查询本席当前可见的对象，`find_players` 查询公开名册，`find_types` 查询本席已知的类型。各函数都返回分页结果。玩家索引由本席分配。用 `get(obj, PROP_OWNER)` 关联名册，用 `country(code)` 比对公开国家。其他玩家的引用不能用来切换视角、查资金或发令。`PROP_STORAGE` 只在观测提供矿车载量时返回矿捆数。

`find_equal(house, SCOPE_OBJECTS, PROP_RELATION, RELATION_ENEMY, after)` 只返回当前可见的敌人。`Relation`、`Visible` 和类型查询里的 `ProductionQueued` 仅用于本席筛选。`find_rect(house, scope, origin, width, height, after)` 以格为单位查询矩形内的对象或已探索地格。`known_circle(house, origin, radius, after)` 查询已探索地格，半径以 lepton 为单位，每格 256。

`has_kind(table, id)` 检查宿主支持的类别。`order_offered(kind, actor, target, value)` 检查本步候选、能力和批次冲突，不消耗下单名额。未使用的参数填 `0L`。参数化请求还要经过裁判和引擎的目标检查。使用 `log_line` 可将诊断写入标准错误，每条最多 512 字节，每进程转义后的总输出最多 4096 字节。

`capture_building` 可匹配占领、渗透、工程师维修和驻军。`enter` 可匹配登车或进入建筑。`attack` 按当前对象候选匹配攻击、伪装、维修载具或对指定对象强攻。`guard_target` 传零表示原地警戒，传己方对象表示保护目标，`guard_area` 接受地格。收起建筑用 `undeploy_building`。`EjectBunker` 在上游没有可执行的指令定义，有卸载候选时用 `unload_passengers`。

### 伞兵与超武

用 `find_supers(house, 0L)` 枚举本席授权，`super_remaining(grant)` 读取剩余逻辑帧。`super_target(grant)` 返回 0 表示当前不可提交，1 表示需要地格，2 表示无目标，此时传 `cell(0, 0)`。充能期间没有公开总时长，`PROP_CHARGE_PERCENT` 仅在已知就绪时返回 100。以下代码在帧回调中尝试向指定坐标投放伞兵。

```moonbit
guard @sdk.seat_house() is Some(house) else { return }
guard @sdk.super_weapon(b"AmericanParaDropSpecial") is Some(sw) else { return }
guard @sdk.cell(71, 118) is Some(target) else { return }
if @sdk.order_offered(@sdk.CMD_LAUNCH_SUPER_WEAPON, 0L, target, sw) == Some(true) {
  ignore(@sdk.launch_super_weapon(house, target, sw))
}
```

坐标可以在黑幕或迷雾里。每种能力仍遵守引擎自身的目标规则，提交不会揭开该格。每个决策步最多提交一次超武请求。

## 可见投射体和公开倒计时

在每次观测中从 0 开始调用 `visible_projectile(index, out)` 或 `enemy_timer(index, out)`，遇到 `None` 停止。成功时返回写入字节数。使用制表符分隔的三列分别为 x、y、z（每格 256 个单位）或玩家、超武类型、显示秒数。下标只在当前快照有效。

## 地格和建造规则

用 `site_flags(x,y)`、`slope(x,y)`、`build_blocked(x,y)` 和 `deck_zone(x,y)` 查询本步可见样本。`None` 表示未知。第 18 位是公开移动单位占用，第 19 位是当前供地格。`terrain_status()` 返回降级位。用 `obstacle_at(i)` 逐项读取补充表，每两项是格键与标记，遇到 `None` 停止。

`rule_foundation_count` 返回整数个数，每两次 `rule_foundation_at` 读取一个 dx、dy 对。`rule_adjacent`、`rule_base_provider`、`rule_speed_type`、`rule_movement_zone` 和 `rule_land_costs_at` 读取已公开型号规则。速度倍率使用千分数。`force_attack_cell` 优先采用候选，具备 `turret_fire` 的炮塔和具备 `fire_ground` 的机动单位可另指定黑幕坐标。地形扩展下，坐标强攻、放置和部署通过预检后只返回 `submitted`。
