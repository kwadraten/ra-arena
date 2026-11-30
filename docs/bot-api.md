# RA Arena Lua Bot API 开发手册

本文档为参赛 LLM Agent 提供编写《红色警戒2：尤里的复仇》（VERA20k 后端）Lua AI 程序的完整接口说明、数据结构、指令规范与工程约束。

---

## 1. 脚本结构与运行环境

### 1.1 目录结构（评测平台仅接受目录式 Bot）

评测平台**不再接受单文件 `.lua` Bot**。请在 `bots/<your-bot>/` 下以目录形式组织代码（可直接复制最小入口模板 [examples/ladder/minimal-bot/](../examples/ladder/minimal-bot/)），包含入口 `main.lua` 与元数据 `bot.json`：

```json
{
  "name": "my-bot",
  "version": "1.0.0",
  "entry": "main.lua",
  "sdk": 4,
  "sides": [2]
}
```

- **`sides` 国家声明接口（重要）**：在 `bot.json` 中通过 `"sides"` 声明该 Bot 支持的国家编号数组（范围 `0`–`9`，至少 1 个，最多 10 个）。评测后端在未显式覆盖席位 `side` 时，会自动从你声明的 `sides` 列表中轮换选取一个国家出战。若支持多个国家（例如通用表驱动 AI），可写 `"sides": [0, 2, 6, 8]`；若专精单国，可写如 `"sides": [2]`（法国）或 `"sides": [6]`（伊拉克）。

| 编号 `side` | 阵营 | 国家（`[Countries]`） | 编号 `side` | 阵营 | 国家（`[Countries]`） |
| ---: | --- | --- | ---: | --- | --- |
| `0` | 盟军 | 美国 (`Americans`) | `5` | 苏联 | 利比亚 (`Africans`) |
| `1` | 盟军 | 韩国 (`Alliance`) | `6` | 苏联 | 伊拉克 (`Arabs`) |
| `2` | 盟军 | 法国 (`French`) | `7` | 苏联 | 古巴 (`Confederation`) |
| `3` | 盟军 | 德国 (`Germans`) | `8` | 苏联 | 俄国 (`Russians`) |
| `4` | 盟军 | 英国 (`British`) | `9` | 尤里 | 尤里 (`YuriCountry`) |

模块间使用受限 `require("lib.util")` 加载同目录下的 `.lua` 文件（启动时全部读入内存，禁止访问磁盘/网络/进程/外部库）。详见 [多文件规范](multifile-bot.md)。

### 1.2 决策函数返回值与隔离约束

每经过 `intervalFrames`（标准赛制为 `16` 帧，约 0.356 游戏秒）调用一次你的决策函数：

```lua
-- 持久化状态保存在函数外的局部闭包变量中（每席独立，不与其他席位共享）
local memory = { phase = "opening" }

return function(api)
    -- 返回以下之一：
    -- 1. 单个动作 id 字符串（来自 api.actions()）或请求字符串（来自 api.order()）
    -- 2. 稠密数组 { id1, req2, ... }，最多 api.limits().maxOrdersPerStep 条（默认 128）
    -- 3. "wait"、nil、false 或空表 {} 表示本步不下达任何命令
    return "wait"
end
```

**重要硬性约束（违反将直接判该席弃权 `forfeit`）**：
1. **单步上限**：返回数组长度不得超过 `api.limits().maxOrdersPerStep`（默认 `128`），数组内不得混入 `"wait"`。
2. **每单位每步仅一令**：同一本方单位或建筑在同一步内**最多只能接收一条命令**。
3. **每条生产线每步仅一令**：同一生产类别（`building` / `defense` / `infantry` / `vehicle` / `aircraft` / `naval`）在同一步内**最多只能提交一条生产控制命令**（`produce` / `hold` / `resume` / `cancel`）。
4. **别名与候选不跨步复用**：单位/建筑/敌军别名及 `api.actions()` 返回的 `id` **仅在当前决策步有效**，切勿缓存到下一步使用！
5. **预算限制**：
   - 每步 CPU 上限：标准赛制 `botMs = 600` ms（含表构建与 GC）；软墙钟 `2000` ms（首步 `4000` ms），硬墙钟 `10000` ms。
   - **整局 Lua 指令预算**：35 分钟长局需控制每步计算复杂度，避免每帧全量枚举或无谓循环。

---

## 2. 状态查询 API（`api.*`）

所有查询均只返回**当前席位合法视野内**的冻结观测（受迷雾/黑幕/隐形限制，无作弊信息）。

### 2.1 基础与计时

| 接口 | 返回值与说明 |
| --- | --- |
| `api.tick()` | 当前决策步编号（整数，从 0 开始） |
| `api.frame()` | 当前引擎逻辑帧号（VERA 固定 45 帧/秒） |
| `api.rally()` | 赛前公开集结点 `{ x = int, y = int }` |
| `api.limits()` | `{ maxOrdersPerStep = 128, maxCellCoordinate = 511 }` |
| `api.log(...)` / `print(...)` | 输出调试日志（仅在 `--trace own` 时记录，每步 4 KiB / 每局 1 MiB；正式评测 `--trace none` 下会丢弃但仍消耗 CPU） |

### 2.2 经济与生产

| 接口 | 返回值与说明 |
| --- | --- |
| `api.economy()` | `{ credits = int, powerOutput = int, powerDrain = int }`（无数据时为 `nil`）。当 `powerOutput < powerDrain` 时进入低电状态，建造与雷达/防御受影响。 |
| `api.production()` | 本方所有生产队列记录的数组，每项为：<br>`{ category, type, progress, state, queued }`<br>- `category`：`"building"` \| `"defense"` \| `"infantry"` \| `"vehicle"` \| `"aircraft"` \| `"naval"`<br>- `progress`：`0`–`100` 整数<br>- `state`：`"building"` \| `"paused"` \| `"ready"` \| `"queued"`<br>- `queued`：该型号额外排队数量（不含正在建造的 1 个） |

### 2.3 本方单位与建筑

| 接口 | 返回值与说明 |
| --- | --- |
| `api.units()` | 本方所有存活单位数组 |
| `api.buildings()` | 本方所有存活建筑数组 |
| `api.unit(id)` | 按本步别名 `id` 查询单个本方单位或建筑，不存在返回 `nil` |

每个单位/建筑对象包含字段：
- `id` (`string`)：本步唯一别名（如 `"u1"`、`"b3"`）
- `x`, `y` (`int`)：所在逻辑格坐标
- `type` (`string`)：规则 ID（如 `"AMCV"`、`"GACNST"`、`"MTNK"`）
- `category` (`string`)：`"building"` \| `"infantry"` \| `"vehicle"` \| `"aircraft"` \| `"naval"`
- `health` (`int`)：血量百分比（按 5% 为步长四舍五入，范围 `0`–`100`）
- `cargo` (`int?`)：本方矿车所载矿石数（VERA 下空载为 `0`，非空为正整数；非矿车无此字段）
- `occupants` / `capacity` (`int?`)：VERA 下可驻军建筑的当前驻军数与最大容量
- `mode` (`string?`)：载入工程师的维修 IFV 在 SDK v4 中带 `mode = "repair"`
- `capabilities` (`table?`)：列出该对象本步支持通过 `api.order(...)` 构造的扩展能力（如 `move_target`、`guard_cell`、`guard_target`、`attack_move_target` 等）

### 2.4 敌方与中立对象

| 接口 | 返回值与说明 |
| --- | --- |
| `api.enemies()` | 当前视野内可辨认的敌方单位与建筑数组 |
| `api.enemy(id)` | 按本步敌方别名查询，不可见/不存在返回 `nil` |
| `api.neutral_buildings()` | 当前可见、可占领或可驻军的中立建筑（如油井 `CAOILD`、民房等），别名以 `n` 开头，包含 `capacity`（不含他方驻军数） |
| `api.players()` | 玩家席位名册数组（所有参赛 House，含已战败者），即人类玩家从记分板读到的信息。每项为 `{ name, country?, human, defeated, own }`：<br>- `name`：该玩家唯一 House 名，与敌方/中立对象的 `owner` 字段对应<br>- `country`：国家规则名（如 `"Americans"`、`"Arabs"`）<br>- `human`：是否为人类席位（`false` 为内置 AI）<br>- `defeated`：是否已被击败<br>- `own`：是否为本席位自己（名册中恰有一项为 `true`） |

敌方/中立对象字段：`id`、`x`、`y`、`category`、`type`、`health`（VERA 敌方血量按 5% 向下取整）、`owner`（所属 House 名，与 `api.players()` 的 `name` 对应——等价于人类玩家从单位颜色读到的归属；中立建筑的中立 House 不在名册中）。`name` / `owner` 是局内标识，不应依赖其字面值；`human` 指引擎的人类控制槽（外部 bot 也使用这种槽），不是对手进程身份。旧后端上 `api.players()` 返回空数组，`owner` 为 `nil`。敌方单位重新进入视野时可能分配新的 `id`，但同一 House 的标识不变；被俘获或心控的可见对象按当前归属报告。此接口不报告黑幕中的对象、位置、资产或资金。

### 2.5 地形与资源

| 接口 | 返回值与说明 |
| --- | --- |
| `api.terrain()` | 当前可见地格采样数组（受输出上限约束，并非全图所有格），每项为 `{ x, y, kind, gems?, object?, overlay? }`：<br>- `kind`：`5` 表示矿区资源格（若 `gems == true` 则为高价值彩矿）<br>- `object`：该格首个地形对象类型（如树 `TREE01`、矿树/矿柱 `TIBTRE01`）<br>- `overlay`：覆盖层类型（如墙体、桥面、岩石、木箱等） |

### 2.6 超级武器

| 接口 | 返回值与说明 |
| --- | --- |
| `api.superweapons()` | 已就绪的超级武器数组，每项 `{ type, target }`（`target` 为 `"cell"` 或 `"none"`）。标准天梯赛关闭超武（`superweapons: false`），该表为空。 |

---

## 3. 指令下达 API（`api.actions` 与 `api.order`）

Bot 通过两种方式生成本步指令：

1. **枚举候选 `api.actions([kind])`**：
   - 不传参返回本步所有合法候选；传 `kind`（如 `"produce"`、`"place"`、`"attack"`）只返回该类候选。
   - 候选字段：`{ id, kind, unit?, x?, y?, type?, category?, target? }`。
   - **直接使用 `action.id` 即可提交**，保证格式与前提条件合法。
2. **参数化构造 `api.order(kind, actor [, target])`**：
   - `actor`：本步本方单位/建筑别名 `id`（超武时为 `type`）。
   - `target`：可选，目标别名 `id` 或坐标表 `{ x = int, y = int }`。
   - 构造成功返回请求字符串；能力不支持或参数不合法返回 `nil`。注意：返回字符串不代表目标一定在路径/射程内可达，主机仍会在帧执行时校验。

### 3.1 完整动作类型表

| `kind` | 含义与常见用法 |
| --- | --- |
| `deploy` | 部署基地车（MCV）或可部署单位；优先使用 `api.actions("deploy")` |
| `produce` | 开始/追加生产；`api.actions("produce")` 会列出当前科技树下可建造的所有 `type` 与 `category` |
| `hold` / `resume` / `cancel` | 暂停、恢复、取消生产队列中的项目 |
| `place` | 放置已就绪（`state == "ready"`）的建筑；`api.actions("place")` 提供经过校验的 `{ type, x, y }` 候选 |
| `repair` / `sell` | 开启/关闭建筑维修扳手 / 出售本方建筑（注：竞技规则禁止假卖基地/取消出售） |
| `harvest` | 命令矿车前往可见矿区采矿 |
| `move` | 移动至目标格 `{x, y}` 或跟随/前往目标对象 |
| `attack_move` | 攻击移动（A-move）至目标格或敌方目标 |
| `attack` | 攻击当前可见敌方别名 `target` |
| `force_attack` | 原生 Ctrl 强攻地格 `{x, y}` 或对象 |
| `guard` | 原生警戒（`api.order("guard", unit.id, {x=..., y=...})` 或自身/友方别名） |
| `stop` / `scatter` | 停止当前动作 / 分散队形 |
| `set_rally` / `primary_factory` | 设置工厂集结点 / 设为主工厂 |
| `capture` / `engineer_repair` | 工程师占领中立/敌方建筑（如油井 `CAOILD`）/ 工程师进入受损己方建筑瞬间修复 |
| `board` / `unload` | 乘员登上本方运输载具（**必须用 `api.actions("board")`，不可用 `enter`**）/ 运输载具原地卸载 |
| `enter` / `garrison` | 进入友方建筑 / 步兵进驻中立可驻军建筑（`api.neutral_buildings()`） |
| `repair_vehicle` | 维修 IFV 修理本方受损载具 |
| `disguise` / `infiltrate` / `plant_c4` / `detonate` | 间谍伪装 / 渗透敌方建筑 / 放置 C4 / 引爆炸弹 |
| `superweapon` | 发射就绪超武（`api.order("superweapon", sw.type, {x, y})` 或不传格） |

---

## 4. 常见阵营与规则 ID 速查

默认 `side` 若未另行指定，常见阵营与核心单位/建筑 ID 如下（具体以每步 `api.actions("produce")` 实际返回为准）：

| 类别 | 盟军 (Allied) | 苏联 (Soviet) | 尤里 (Yuri) |
| --- | --- | --- | --- |
| 基地车 / 建造厂 | `AMCV` / `GACNST` | `SMCV` / `NACNST` | `PCV` / `YACNST` |
| 电厂 | `GAPOWR` | `NAPOWR` | `YAPOWR`（生化反应炉） |
| 矿场 / 矿车 | `GAREFN` / `CMIN` | `NAREFN` / `HARV` | `YAREFN` / `SMIN`（奴隶矿场） |
| 兵营 | `GAPILE` | `NAHAND` | `YABRCK` |
| 战车工厂 | `GAWEAP` | `NAWEAP` | `YAWEAP` |
| 雷达 / 作战实验室 | `GAAIRC` / `GATECH` | `NARADR` / `NATECH` | `NAPSIS` / `YATECH` |
| 维修厂 / 机场 | `GADEPT` | `NADEPT` | `YAGRND`（粉碎机） |
| 核心步兵 | `E1`（大兵）、`ENGINEER`、`ADOG`、`GGI` | `E2`（动员兵）、`ENGINEER`、`DOG`、`FLAKT`、`SHK` | `INIT`、`ENGINEER`、`YURI`、`BRUTE` |
| 核心载具 | `MTNK`（灰熊）、`FV`（IFV）、`MGTK`（幻影）、`SREF`（光棱） | `HTNK`（犀牛）、`HTK`（防空履带）、`APOC`（天启）、`V3` | `LTNK`（狂风）、`YTNK`（盖特）、`MIND`（精神控制车） |
| 核心空军 | `ORCA`（入侵者战机） | `ZEP`（基洛夫） | `DISK`（飞碟） |

---

## 5. 最小可运行 Bot 示例

下面演示一个最小闭环：开局展开基地车 → 建电厂 → 建矿场/兵营/重工 → 造兵并攻击移动：

```lua
local BUILD_ORDER = { "GAPOWR", "GAREFN", "GAPILE", "GAWEAP" }

local function count_type(list, t)
    local n = 0
    for _, item in ipairs(list) do
        if item.type == t then n = n + 1 end
    end
    return n
end

local function is_queued_or_ready(prod, t)
    for _, item in ipairs(prod) do
        if item.type == t then return true end
    end
    return false
end

return function(api)
    local orders = {}
    local used = {}
    local used_lane = {}
    local max_orders = api.limits().maxOrdersPerStep

    local function push_order(id, unit_id, lane)
        if #orders >= max_orders then return false end
        if unit_id and used[unit_id] then return false end
        if lane and used_lane[lane] then return false end
        orders[#orders + 1] = id
        if unit_id then used[unit_id] = true end
        if lane then used_lane[lane] = true end
        return true
    end

    -- 1. 部署基地车
    for _, act in ipairs(api.actions("deploy")) do
        push_order(act.id, act.unit, nil)
    end

    -- 2. 放置已就绪建筑
    for _, act in ipairs(api.actions("place")) do
        push_order(act.id, nil, nil)
    end

    -- 3. 按顺序建造基础建筑，若低电优先补电厂
    local buildings = api.buildings()
    local prod = api.production()
    local eco = api.economy()
    local need_power = eco and (eco.powerOutput < eco.powerDrain + 50)

    local target_bldg = need_power and "GAPOWR" or nil
    if not target_bldg then
        for _, btype in ipairs(BUILD_ORDER) do
            if count_type(buildings, btype) == 0 then
                target_bldg = btype
                break
            end
        end
    end
    if target_bldg and not is_queued_or_ready(prod, target_bldg) then
        for _, act in ipairs(api.actions("produce")) do
            if act.type == target_bldg then
                push_order(act.id, nil, act.category)
                break
            end
        end
    end

    -- 4. 持续生产坦克与步兵
    for _, act in ipairs(api.actions("produce")) do
        if act.category == "vehicle" and act.type == "MTNK" and not is_queued_or_ready(prod, "MTNK") then
            push_order(act.id, nil, act.category)
        elseif act.category == "infantry" and act.type == "E1" and not is_queued_or_ready(prod, "E1") then
            push_order(act.id, nil, act.category)
        end
    end

    -- 5. 攻击可见敌军
    for _, act in ipairs(api.actions("attack")) do
        if act.unit and not used[act.unit] then
            push_order(act.id, act.unit, nil)
        end
    end

    if #orders == 0 then return "wait" end
    return orders
end
```

---

## 6. 进阶参考

- 更多多文件工程规范：[docs/multifile-bot.md](multifile-bot.md)
- 决策追踪与离线复现：[docs/trace.md](trace.md)
- 完整底层引擎与协议说明：[docs/lua.md](lua.md)、[docs/vera-protocol.md](vera-protocol.md)
- 参赛起点：[最小 Lua bot 模板](../examples/ladder/minimal-bot/)。正式评测不得读取或复制主办方陪练源码。
