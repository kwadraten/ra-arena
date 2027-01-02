# examples/cpp-sdk —— RA Arena C++ bot SDK（JSON Lines v2）

字段、能力、消息和二进制布局见 [arena.toml](arena.toml)。[规则示例](rules.cpp) 演示如何分别查询科技限制、前置条件、余额和当前阶段目标。仅在包含 `selftest.py` 的独立 SDK 包内运行 `python selftest.py` 检查示例，详见[选手包说明](../../protocol/profiles/cpp.md)。

单头文件 [`ra_arena_bot.hpp`](ra_arena_bot.hpp)，C++20、仅依赖标准库，实现
[docs/bot-protocol.md](../../docs/bot-protocol.md) 的外部 bot 协议。统一构建工具会自动加入 SDK 头文件搜索路径。选手只提交源码和元数据，不提交可执行文件。

## 自测配置与赛后工具

开发者可在[对局配置](../../docs/matches.md#1v1-自测如何固定出生点)中修改双方的 `lineup[].waypoint`。对局中的 bot 只能使用裁判下发的本席观测，不能通过 SDK 选出生点或读取复盘。使用与裁判、引擎配套的 SDK，旧版环境可能缺少下文的观测字段。

- `RaArena run` 加 `--trace own --trace-bot contestant` 可记录本席决策，名称与配置一致。
- 公开非排名 VERA 自测对战内置 AI、Buro、NexGen、Vanguard 或其他选手的可信二进制时，可加 `--review`。赛后运行 `RaArena review --run 输出目录 --round 1 --stats`，或用 `--time end` 查看终局全图。内置 AI 没有逐条指令记录。使用 `exe` 陪练时另加 `--allow-exe-bots`。用 `--orders --from 00:00 --to 02:00 --player p2` 查询第二席前两分钟已接纳的指令。详见[赛后复盘](../../docs/agent-review.md)。

快速查看对手开局可运行 `python examples/cpp-sdk/review.py --run runs/test1 --round 1 --player p2`。省略 `--player` 对照双方。工具仅在赛后读取并校验复盘快照，输出开局、生产或损失变化、队列变化和终局的 JSON 时间线。详见[采样含义](../../docs/agent-review.md#生产时间线)。

## 读取本方运输载具

对 `units` 中的运输车、运输船或直升机，`occupants` 是乘员数，`capacity` 是总舱位。车辆可能占多个舱位。用以下方式区分空载和缺少信息。

```cpp
const auto count = ship["occupants"].integer(-1);
const auto capacity = ship["capacity"].integer(-1);
const auto used = ship["passengerSizeUsed"].integer(count);
const auto freeSlots = used >= 0 && capacity >= 0 ? capacity - used : -1;
```

`count > 0` 表示已载人，`count == 0` 表示空载，`-1` 表示未知。以 `board`、`unload` 候选决定本步能否下令，以下一步及后续观测确认是否完成。`cargo` 表示矿车载矿量。

当乘员的 `capabilities` 含 `board`，可调用 `ra_arena::request::board(tick, passengerId, shipId)`，无需等待特定候选出现。用 `ship["passengers"]` 中的本方别名确认谁上了船。单位上船后暂时不能单独下令。

`ra_arena::run(callback)` 和 `Options::all(cache)` 默认请求 VIEW7 和 `identity-v1`，支持 JSON 回退。显式传入自定义选项时，用 `.binary_identity = true` 请求两项，或用 `.identity = true` 仅开启数据扩展。传入 `Options{}` 可使用原始 JSON 握手。读取 `identityEvents`、`productionJobs` 和己方建筑的 `passengers` 前检查缺项。

`MoveProgress::stalled(unit, gx, gy, receipt)` 按执行者分别保存，传入对应移动指令的回执。连续多次已接纳、未被接收器拒绝、仍以同一格为目的地且停在原格才会提示停滞。改令或观测不连续时清零。`GroundSample::land_site(view, x, y, in_range)` 用当前样本初筛普通陆地地基。无法核实建筑范围时省略最后一项。`NoKnownBlock` 仍需查本步放置候选。

本方单位另可读取 `mission`、`moving`、地格目的地 `destinationX` 和 `destinationY`，以及有限弹药单位的 `ammo`、`maxAmmo`、`reloading`。可选字段缺省时状态未知。用 `.binary_unit_state = true` 协商 VIEW6，全量 JSON 也保留这些字段。

## 模式说明

RA Arena 的 `gameMode` 对应 VERA20K 从原版 `MPModesMD.ini` 读取的多人模式。VERA20K 将模式覆盖 INI 作为 `RulesLayerKind::GameMode` 规则层，加载在基础 `RULESMD.INI` 之后、地图 `Scenario` 规则之前；因此不要假设基础 `rulesmd.ini` 的科技等级、前置建筑或单位可用性在所有模式下都成立。模式由对局配置的 `gameMode` 决定，不由地图名推断。

### 读取当前模式

- 使用 `MatchCache`（`run(..., {.cache=&cache})`）协商 `match-info-v1` 后，`cache.info()["mode"]`（`GameModeInfo`）提供 `domain`、`id`、`modeClass`、`originalRow`。
- `domain` 为 `"yr"`；`id` 为下表的小写名称；`originalRow` 为原版 `MPModesMD.ini` 的启动行号（未知时为 null）。
- `modeClass` 可能是 `Battle`、`FreeForAll`、`Cooperative` 或 `ManBattle`。其中 `ManBattle` 被 `megawealth`、`duel`、`meatgrind`、`navalwar` 共用，**不能只凭 `modeClass` 判断具体玩法**，应优先检查 `mode.id`（或 `originalRow`）。
- 未协商 `match-info-v1` 或对局未显式指定模式时没有 `matchInfo`（例如 `cache.revision() == 0`、`mode.id` 为空），此时保持未知，只依据本步 `actions` 和已经公开的规则决策。
- 模式的最终影响以 `matchInfo.typeRules`、`MatchCache::type()`、`tech_allowed()`、`starting_unit()`、`prerequisites_met()` 和本步候选为准。

| `mode.id` | 配置值 | `originalRow` | `modeClass` | 覆盖文件与主要规则影响（VERA20K 源码） |
| --- | --- | --- | --- | --- |
| `battle` | `yr:battle` | 1 | `Battle` | `MPBattleMD.ini`：标准多人对战，仅设置 `AlliesAllowed=yes`，无额外科技限制 |
| `freeforall` | `yr:freeforall` | 2 | `FreeForAll` | `MPFreeForAllMD.ini`：`AlliesAllowed=no`，禁止结盟的自由混战 |
| `cooperative` | `yr:cooperative` | 3 | `Cooperative` | `MPCoopMD.ini`：合作任务模式；RA Arena 使用 2 名外部控制者与 2 个固定 AI 的队伍配置 |
| `megawealth` | `yr:megawealth` | 5 | `ManBattle` | `MPMWMD.ini`：`Riparius`/`Cruentus`/`Vinifera`/`Aboreus` 的 `GrowthPercentage`、`SpreadPercentage` 设为 0（矿石不生长、不蔓延）；`HARV`/`CMIN`/`SMIN`、各矿场和矿石精炼器设为 `TechLevel=11`；工程师可作为起始单位，部分工厂、雷达、船厂前置改为兵营/电厂加建造厂等 |
| `duel` | `yr:duel` | 6 | `ManBattle` | `MPDuelMD.ini`：将 `DOG`/`ADOG` 设为允许作为起始单位，`MTNK`/`E1`/`GGI`/`HTNK`/`E2`/`INIT`/`LTNK` 设为不允许作为起始单位；其余规则沿用基础规则 |
| `meatgrind` | `yr:meatgrind` | 7 | `ManBattle` | `MPMeatMD.ini`：纯地面战斗，多个海军/空军/高级单位、超武、高科技建筑与船厂设为 `TechLevel=11`，保留基础地面战与基础防御 |
| `navalwar` | `yr:navalwar` | 8 | `ManBattle` | `MPNavalMD.ini`：海战模式，禁用主战坦克、高级地面单位、多类空军/特殊单位和超武（`TechLevel=11`），海军与部分基础单位仍可用 |
| `teamgame` | `yr:teamgame` | 9 | `Battle` | `MPTeamMD.ini`：`MustAlly=yes`、`AllyChangeAllowed=no`，要求预先组队并锁定同盟 |

以上 `TechLevel=11` 表示被模式覆盖到正常多人科技上限之外，从而阻止该类型在正常生产链中建造；开局已配置的单位仍可能存在。不同地图、房间选项和后续规则层仍可能改变最终可用性，因此规则查询应始终以本席 `matchInfo` 与本步 `actions` 为准。自定义或未知模式 ID（如合成样例中的 `custom`）应保留未知并按公开规则处理。显式模式的配置与主机要求见 [docs/matches.md](../../docs/matches.md#实验模式与固定-ai)，`match-info-v1` 的更新与协商见 [docs/bot-protocol.md](../../docs/bot-protocol.md)。

## 地形和视野

协商 `match-info-v1` 并使用 `MatchCache` 后，`cache.info()["map"]`（`MapInfo`）提供当前地图的公开元数据：`name` 为地图文件名或逻辑名（不含路径，例如 `XMP32S8.MAP`、`PCOFDUNE.MAP`、`YiKuaiDi.yrm`），以及 `width`、`height`、`coordinates`、`theater`。地图名只在显式模式的首份 `matchInfo` 中下发。

用 `explored_cell_at(view, x, y)` 读取已探索的基础地形。`cell_sample(view, x, y)` 返回本步可用的可见性和动态采样，两者都缺失时返回 `std::nullopt`。判断视野时用 `sample.visible == true`，未提供探索底图时此字段可能为空。已知失视时不返回动态物件。物件与覆盖物名称借用本步观测，跨步保存时需自行复制。

## 参数化动作

已确认本步能力后，可用 `ra_arena::request::stop(tick, "u1")`、`ra_arena::request::move(tick, "u1", 30, 31)` 或 `ra_arena::request::guard_target(tick, "u1", "u2")` 构造请求串。实际别名取自本次观测。构造器只拼接字符串，调用方仍须检查能力、目标和同批互斥。超武用 `ra_arena::request::superweapon(tick, type)` 或带坐标的重载。已有候选 ID 和手写请求串继续可用。

在完整对局中，即使房间关闭超级武器，伞兵仍可能出现在本步 `view.superweapons` 中。以列表里的类型和目标形式为准。原版伞兵可指定可玩区域内未探索或当前不可见的坐标，无须先在地形样本中找到该格。力场护盾需选择当前可见的有效建筑。

## 最小示例

```cpp
// main.cpp
#include "ra_arena_bot.hpp"

int main() {
    ra_arena::MatchCache cache;
    return ra_arena::run([](const ra_arena::Value& view) {
        std::vector<std::string> orders;
        for (const auto& act : view["actions"].array()) {
            if (act["kind"].string() == "deploy")
                orders.push_back(std::string(act["id"].string()));
        }
        return orders;  // 空向量 = 本步等待（输出 "actionId":"wait"）
    }, ra_arena::Options::all(cache));
}
```

编译（任选其一）：

```
g++ -std=c++20 -O2 -o bot main.cpp
cl /std:c++20 /O2 /EHsc main.cpp /Fe:bot.exe
```

## 锁定 API

`namespace ra_arena`：

- `class Value` —— 只读 JSON 值树；所有访问器带兜底值、绝不抛异常：
  - `const Value& operator[](std::string_view key) const` —— 对象成员，缺失/非对象返回共享空值（Null）；
  - `const Value& operator[](std::size_t index) const` —— 数组下标，越界返回空值；
  - `std::string_view string(std::string_view fallback = {}) const` —— 视图指向 `view` 内部存储，**仅在回调作用域内有效**；
  - `std::int64_t integer(std::int64_t fallback = 0) const`（实数截断）；
  - `bool boolean(bool fallback = false) const`；
  - `double number(double fallback = 0.0) const`；
  - `const std::vector<Value>& array() const`（非数组返回共享空数组）；
  - 另有 `size()`、`kind()`、`is_*()` 辅助谓词。
- `int run(F&& decide, Options options = {})`
  - `decide(const Value& view) -> std::vector<std::string>`：元素是 `actions[].id`
    或 `r:<tick>:<kind>:<actor>[:x:y|:target]` 请求串；**仅空向量才表示等待**；
  - `Options{name, version}`：可选写入 ready 握手字段。显式设置 `.binary_view = true` 可使用完整二进制观测，`.binary_grid = true` 仅使用二进制地形位图。两种格式都要求对应版本的 Arena；
  - 返回值即进程退出码：`0` = 正常（含 EOF），`2` = 已回 `{"type":"error",...}`。

## 回调与错误排查

`run` 负责握手和决策循环。用 `decide(const Value&, const TerrainGrid&)` 同时读取地形，`grid.kind_at(x, y)` 在没有样本时返回 `-1`。格网只在当前回调内有效。

检查 [arena.toml](arena.toml) 的 `messages.limits`、`messages.act` 和 `profile.json_depth` 了解帧边界、回复要求和 SDK 本地解析深度。策略返回空向量表示等待。空字符串、数组里的 `wait` 和超过条数上限的指令会在下一步 `orderResults` 返回拒绝原因。单条回复仍有字节上限。若回调抛异常，SDK 回报运行错误并退出。

## 注意事项

- stdout **只能写协议行**（run 已负责）；stderr 会被流式丢弃。
- `string()` 返回的 `string_view` 和 `view` 本身只在回调内有效；跨步保存请复制为
  `std::string`——别名/action id 本身也不允许跨步复用。
- v2 的 `actionIds` 条目数不得超过观测的 `maxOrdersPerStep`；同一本方对象、同一
  生产类别每步最多一条命令，冲突时保留首条有效命令。
- 响应里不要使用 `actionId`+`actionIds` 混合、不要给 `error` 加额外字段。
- 每席每步常规额度 800 ms CPU，包含解析、决策、序列化。超出部分累计达到每局 30 秒或单步超过 4000 ms CPU 即判负。锁步软墙钟为 8000 ms，
  首步为 16000 ms，硬墙钟为 32000 ms。在 `decide` 内避免 O(n²) 全量枚举。

## 可见投射体和公开倒计时

设置 `.binary_visuals = true` 请求 VIEW5。读取 `view["enemyProjectiles"][i]["x"]`、`y`、`z`，每格 256 个单位。数组下标每步重新排序。`enemySuperweaponTimers` 每项含 `player`、`type` 和 `displaySecondsRemaining`。两个数组缺省时视为空。

## 可放置地格与命令事件

新模板用 `ra_arena::Options::all(cache)` 同时开启 VIEW7、本席身份与生产实例、分块对局信息与规则缓存、放置查询和命令事件。使用 `ra_arena::run(callback, {.placeable = true, .command_events = true})` 同时启用。查询合并 `actions` 中的 `place` 候选和补充地格，已有候选沿用原 ID。预览格的 ID 为空。

`ra_arena::find_placeable(view, type, x, y, radius, after, limit)` 查询本席建筑类型在指定圆内的可放置地格。圆心用逻辑格，半径用 lepton（每格 256）。首次传 0，随后传同一步、同一查询的 `page.next`，返回 0 时结束。默认每页 64 格。可查询本步可生产或正在生产的建筑与防御设施。仅就绪产品的格子带有可下单的 `id`。

```cpp
int after = 0;
do {
    auto page = ra_arena::find_placeable(view, "GAPOWR", x, y, 12 * 256, after, 64);
    for (const auto& cell : page.cells) {
        if (!cell.id.empty()) return std::vector<std::string>{cell.id};
    }
    after = page.next;
} while (after != 0);
```

`page.indexed` 为假时仅有旧版动作候选，空页不能证明整个范围都无法放置。坐标表示地基左上角。每次决策重新查询，提交时引擎再次校验。候选仅按本席可见占用预检。地形扩展下，放置、部署与坐标强攻成功提交后只返回 `submitted`，不报告接收器事件。

查看 `view["orderResults"].array()`，用 `tick` 和 `index` 关联原请求。`status` 和 `reason` 记录提交和入队，另读可选的 `event` 与 `eventReason`。`Commanded` 表示引擎对执行者应用了命令，后续移动、装载或攻击仍须用观测确认。`OrderRefused` 表示处理时被拒绝，原因可为 `Other`、`Gone`、`IllegalTarget`、`Prerequisite`、`QueueFull`、`CannotPlace`、`NotReady`、`Vetoed`。没有事件时不要推断结果。上游不为没有执行者的成功生产或放置命令产生 `Commanded`。

## 选址与桥面

双参数回调用 `grid.ground_at(x,y)` 取得本步地格扩展，缺失返回空指针。单参数回调用 `cell_sample(view,x,y)` 的 `ground`。先检查可选值是否存在，再读取布尔结果。

```cpp
const auto* g = grid.ground_at(x, y);
if (g && g->build_blocked() == false && g->occupied() == false) {
    auto page = ra_arena::find_placeable(view, "GAPOWR", x, y, 0);
    // page.indexed 表示本型号有索引，只有非空 id 可以直接提交。
}
```

`height`、`bridge_deck`、`deck_zone`、`passable`、`zones`、`ore`、`obstructed` 和 `site_flags` 均可直接读取。用 `slope()`、`water_set()`、`object_blocks_build()`、`base_provider()`、`wall_owned()` 和 `wall_damaged()` 解释标记。地基偏移对、扩展距离、移动类型及速度倍率分别取自型号规则 `foundation`、`adjacent`、`movementZone`、`speedType`、`landCosts`。检查 `view["terrainStatus"]`，`view["obstacles"]` 每两个整数为采样外可见障碍格键与标志。不要沿用旧帧数据。

拥有 `turret_fire` 能力时用 `ra_arena::request::turret_fire(tick, building, x, y)` 请求向射程内的地格开火，可指定黑幕坐标。拥有 `fire_ground` 能力的 V3 等机动单位可用 `ra_arena::request::fire_ground(tick, unit, x, y)`。请求不返回目标格信息，沿途视野以之后各步的观测为准。
