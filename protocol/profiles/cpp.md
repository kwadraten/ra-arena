# RA Arena C++20 最小程序

先在导出包目录用 Python 3.11 或更新版本运行 `python selftest.py`。脚本调用 PATH 中的 clang++，也可以用 `--compiler g++`。它在临时目录编译原始示例和独立的 `rules.cpp`，逐步比较实际回复。修改策略后可用 `python selftest.py --rules-only` 单独检查规则查询。

`selftest.py` 只用合成观测检查程序。若另有配套的 RaArena 和 VERA 对局环境，开发者可在自测配置中分别设置双方的 `lineup[].waypoint`。公开非排名自测对战内置 AI 或可信二进制时可在 `RaArena run` 加 `--review`，赛后用 `RaArena review --run 输出目录 --round 1 --stats` 查询统计。对 `exe` 陪练另加 `--allow-exe-bots`。用 `--time end` 可查看终局全图。比赛中的 bot 无法调用这些工具。

运行 `python review.py --run 输出目录 --player p2` 可在赛后查看第二席的生产时间线（默认第 1 局）。省略 `--player` 查看双方。`produced` 和 `lost` 为相邻采样间的新增生产与损失，`queue` 为采样时的生产队列计数。内置 AI 也能查询。不要把此工具编入 bot。

`rules.cpp` 用展开动作表示读到了合成样例预期的规则。它逐局检查 `modes.json`，再在同一进程中读取 `defense.json` 的两步。脚本还会在内存中改变科技限制和目标截止帧，确认示例会等待。请从 `main.cpp` 开发自己的策略，提交时只带自己的源文件、必要头文件和 `bot.json`。

用 `arena.toml` 查询观测字段、命令和回复规则。程序只处理本席观测，逐步从 `actions` 选择本步 ID，或根据己方对象的 `capabilities` 和当前别名构造请求。

在当前目录编译并用合成观测检查一次握手和决策。

```sh
clang++ -std=c++20 main.cpp -o bot
(printf 'BOOT\n'; cat observation.json) | ./bot
```

Windows PowerShell 可用以下命令。

```powershell
clang++ -std=c++20 main.cpp -o bot.exe
@("BOOT", (Get-Content -Raw observation.json).Trim()) | ./bot.exe
```

第一行应为 `ready`，第二行应与 `expected.json` 的内容一致。运行期间 stdout 只写协议。使用 `ra_arena::run` 时，返回空向量表示等待。只提交自己的 C++ 源码、必要头文件与 `bot.json`。

## 按席公开规则

在回调外创建 `ra_arena::MatchCache cache;`，向 `run` 的选项传入 `{.cache=&cache}`，即可协商 `match-info-v1`。回调开始前缓存已更新。`cache.revision()` 在首份快照到达前返回 0，之后返回本席的当前修订号。`info()` 中的 `typeRules` 仅包含本次更新的类型，跨帧查询使用 `cache.type(code)`。用 `cache.info()["mode"]["id"]` 读取模式，用 `cache.info()["map"]` 读取公开地图元数据（`name` 为不含路径的地图文件名或逻辑名，另有 `width`、`height`、`coordinates`、`theater`），用 `cache.options()` 和 `cache.objectives()` 读取当前选项和目标。没有开局信息时保持未知。

`cache.type("GAPOWR")` 返回已公开规则的指针，未公开时返回空指针。只在当前回调内使用该指针。`price` 是基础价格，`buildFrames` 是基础逻辑帧数，`power` 是带符号的电力值。首帧提供公开清单中的类型，此后追加新生产候选。规则表为 partial 时仍有未公开的类型。未出现的类型可能尚未满足前置条件。是否能立即生产以本步候选为准。

直接处理 JSON 时，缺少 `matchInfo` 表示沿用缓存。有更新且缺少 `baseRevision` 时替换全部缓存。增量只追加新类型，基准版本须等于当前版本，新版本须加一。SDK 检出断档会终止本次读取。

`access` 只比较基础 `techLevel` 与房间科技上限。`startingUnit` 表示开局配兵资格。两者都不保证本步能生产。用 `modes.json` 中的四份独立首帧测试同一合成地图上的三种模式及未知目标。每次试验重新初始化缓存。

`cache.tech_allowed("E1")` 查询科技规则是否允许该类型。未公开类型或无法识别的准入值返回 `std::nullopt`。`cache.prerequisites_met("E1")` 和 `cache.covers_base_price(view, "E1")` 分别检查本席建筑能否满足公开清单中的前置条件，以及当前余额能否覆盖基础价格。前置条件会随建筑变化。余额检查不计折扣。缺少数据时返回 `std::nullopt`。本步能否下单以引擎为准。

`defense.json` 展示同一局中的两次目标更新。按顺序将两帧交给同一个缓存。检查 `cache.objectives().array()` 中的 `kind`、`stage` 和 `deadlineFrame`。第一阶段为 `phase_transition`，到时只切换阶段。第二阶段为 `hold`。当 `objectiveState` 为 `unknown` 时，不应推断已经成功或失败。

### 已探索水域

`survey_water(view, x, y, width, height, ax, ay, bx, by)` 只查询本席已探索的静态地形。在以 (x, y) 为左上角的矩形内，检查两个绝对坐标间能否通过上下左右相邻的水格连通。面积上限为 4096 格。超限、端点在矩形外或缺少地形接口时不返回调查结果。

`sampled` 是已知格数，`water` 是已知水格数。`connected` 为真表示存在已确认的水路，为假表示即使把未知格当作水也无法在矩形内连通。其余情况返回未知。该结果不涉及动态障碍、矩形外路线或具体单位的通行能力。

对已获知的类型，`MatchCache::type(code)` 返回当前缓存的规则行。`buildFrames` 为基础逻辑帧数，`buildLimit` 保留有符号上限，`techLevel` 为科技等级。`factories` 列出原版生产类别，`prerequisites` 仅在各项均可公开时提供，`capabilities` 是静态类型特性。数组缺省表示未知，空数组表示已知为空。实际生产和当前动作以本席本步观测为准。

使用 `{.cache=&cache, .match_chunks=true}` 可协商分块传输。SDK 在回调前检查完整性并更新缓存。每个决策仍只触发一次回调。只给出 `.cache` 时保持原有单行 JSON 规则更新。

## 可放置地格与命令事件

新模板用 `ra_arena::Options::all(cache)` 同时开启 VIEW6、分块对局信息与规则缓存、放置查询和命令事件。旧代码省略选项时保留原行为。使用 `ra_arena::run(callback, {.placeable = true, .command_events = true})` 同时启用。查询合并 `actions` 中的 `place` 候选和补充地格，已有候选沿用原 ID。预览格的 ID 为空。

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

`page.indexed` 为假时仅有旧版动作候选，空页不能证明整个范围都无法放置。坐标表示地基左上角。每次决策重新查询，提交时引擎再次校验。

查看 `view["orderResults"].array()`，用 `tick` 和 `index` 关联原请求。`status` 和 `reason` 记录提交和入队，另读可选的 `event` 与 `eventReason`。`Commanded` 表示引擎对执行者应用了命令，后续移动、装载或攻击仍须用观测确认。`OrderRefused` 表示处理时被拒绝，原因可为 `Other`、`Gone`、`IllegalTarget`、`Prerequisite`、`QueueFull`、`CannotPlace`、`NotReady`、`Vetoed`。没有事件时不要推断结果。上游不为没有执行者的成功生产或放置命令产生 `Commanded`。
