# examples/cpp-sdk —— RA Arena C++ bot SDK（JSON Lines v2）

字段、能力、消息和二进制布局见 [arena.toml](arena.toml)。[规则示例](rules.cpp) 演示如何分别查询科技限制、前置条件、余额和当前阶段目标。独立包内运行 `python selftest.py` 即可检查示例，详见[选手包说明](../../protocol/profiles/cpp.md)。

单头文件 [`ra_arena_bot.hpp`](ra_arena_bot.hpp)，C++20、仅依赖标准库，实现
[docs/bot-protocol.md](../../docs/bot-protocol.md) 的外部 bot 协议。统一构建工具会自动加入 SDK 头文件搜索路径。选手只提交源码和元数据，不提交可执行文件。

## 地形和视野

用 `explored_cell_at(view, x, y)` 读取已探索的基础地形。`cell_sample(view, x, y)` 返回本步可用的可见性和动态采样，两者都缺失时返回 `std::nullopt`。判断视野时用 `sample.visible == true`，未提供探索底图时此字段可能为空。已知失视时不返回动态物件。物件与覆盖物名称借用本步观测，跨步保存时需自行复制。

## 参数化动作

已确认本步能力后，可用 `ra_arena::request::stop(tick, "u1")`、`ra_arena::request::move(tick, "u1", 30, 31)` 或 `ra_arena::request::guard_target(tick, "u1", "u2")` 构造请求串。实际别名取自本次观测。构造器只拼接字符串，调用方仍须检查能力、目标和同批互斥。超武用 `ra_arena::request::superweapon(tick, type)` 或带坐标的重载。已有候选 ID 和手写请求串继续可用。

在完整对局中，即使房间关闭超级武器，伞兵仍可能出现在本步 `view.superweapons` 中。以列表里的类型和目标形式为准。原版伞兵可指定可玩区域内未探索或当前不可见的坐标，无须先在地形样本中找到该格。力场护盾需选择当前可见的有效建筑。

## 最小示例

```cpp
// main.cpp
#include "ra_arena_bot.hpp"

int main() {
    return ra_arena::run([](const ra_arena::Value& view) {
        std::vector<std::string> orders;
        for (const auto& act : view["actions"].array()) {
            if (act["kind"].string() == "deploy")
                orders.push_back(std::string(act["id"].string()));
        }
        return orders;  // 空向量 = 本步等待（输出 "actionId":"wait"）
    });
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

检查 [arena.toml](arena.toml) 的 `messages.limits`、`messages.act` 和 `profile.json_depth` 了解帧边界、回复要求和 SDK 本地解析深度。策略返回空向量表示等待。SDK 会拒绝空字符串、数组里的 `wait` 和超限回复。若回调抛异常，SDK 回报运行错误并退出。

## 注意事项

- stdout **只能写协议行**（run 已负责）；stderr 会被流式丢弃。
- `string()` 返回的 `string_view` 和 `view` 本身只在回调内有效；跨步保存请复制为
  `std::string`——别名/action id 本身也不允许跨步复用。
- v2 的 `actionIds` 条目数不得超过观测的 `maxOrdersPerStep`；同一本方对象、同一
  生产类别每步最多一条命令，超出判 `invalid_action`。
- 响应里不要使用 `actionId`+`actionIds` 混合、不要给 `error` 加额外字段。
- 时间预算：决策含解析序列化共享 CPU/墙钟预算（默认 CPU 600 ms、软墙钟 2000 ms、
  硬墙钟 10000 ms），`decide` 内避免 O(n²) 全量枚举。

## 可见投射体和公开倒计时

设置 `.binary_visuals = true` 请求 VIEW5。读取 `view["enemyProjectiles"][i]["x"]`、`y`、`z`，每格 256 个单位。数组下标每步重新排序。`enemySuperweaponTimers` 每项含 `player`、`type` 和 `displaySecondsRemaining`。两个数组缺省时视为空。
