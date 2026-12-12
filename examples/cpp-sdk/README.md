# examples/cpp-sdk —— RA Arena C++ bot SDK（JSON Lines v2）

字段、能力、消息和二进制布局见 [arena.toml](arena.toml)。[规则示例](rules.cpp) 演示如何分别查询科技限制、前置条件、余额和当前阶段目标。独立包内运行 `python selftest.py` 即可检查示例，详见[选手包说明](../../protocol/profiles/cpp.md)。

单头文件 [`ra_arena_bot.hpp`](ra_arena_bot.hpp)，C++20、仅依赖标准库，实现
[docs/bot-protocol.md](../../docs/bot-protocol.md) 的外部 bot 协议。统一构建工具会自动加入 SDK 头文件搜索路径。选手只提交源码和元数据，不提交可执行文件。

## 地形和视野

用 `explored_cell_at(view, x, y)` 读取已探索的基础地形。`cell_sample(view, x, y)` 返回本步可用的可见性和动态采样，两者都缺失时返回 `std::nullopt`。判断视野时用 `sample.visible == true`，未提供探索底图时此字段可能为空。已知失视时不返回动态物件。物件与覆盖物名称借用本步观测，跨步保存时需自行复制。

## 参数化动作

已确认本步能力后，可用 `ra_arena::request::stop(tick, "u1")`、`ra_arena::request::move(tick, "u1", 30, 31)` 或 `ra_arena::request::guard_target(tick, "u1", "u2")` 构造请求串。实际别名取自本次观测。构造器只拼接字符串，调用方仍须检查能力、目标和同批互斥。超武用 `ra_arena::request::superweapon(tick, type)` 或带坐标的重载。已有候选 ID 和手写请求串继续可用。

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

## SDK 已处理的协议细节

`decide(const Value&, const TerrainGrid&)` 也可作为回调。用 `grid.kind_at(x, y)` 读取本步格子，返回 `-1` 表示没有样本。普通 `view["terrain"]` 数组仍然可用。该接口同样可读 JSON 观测，格网对象只在当前回调内有效。

- **握手**：先读 stdin 的 `BOOT` 行，再写 `{"type":"ready","protocolVersion":2}`；
- **帧格式**：UTF-8 无 BOM、LF 行结束；Windows 下自动把 stdin/stdout 切二进制模式；
- **上限**：观测行 ≤ **1 MiB**；回复 ≤ **16 KiB**；JSON 嵌套深度 ≤ **64**；
- **观测校验**：`tick` 必须是 JSON 非负整数、`maxOrdersPerStep` 必须在 **1–128**；
  观测 JSON 非法 / 超深 / 超 1 MiB / 不完整尾行 → `protocol_error`；
- **回调校验（不静默掩盖业务错误）**：以下都回 `runtime_error` 并以 2 退出——
  `orders` 条数 > `maxOrdersPerStep`；元素为空串；元素是 `"wait"`（`wait` 只能由
  空向量产生，混进数组属于非法）；序列化后回复 > 16 KiB；回调抛异常；
- **act 生成**：`tick` 自动回显输入观测；`orders` 为空输出 `actionId:"wait"`，
  否则**全量**输出 `actionIds:[...]`，不截断；
- **转义/UTF-8**：解析支持全部 JSON 转义与 `\uXXXX` 代理项对（孤立代理项替换
  U+FFFD）；序列化转义所有控制字符，0x20 以上 UTF-8 字节原样透传；
- **EOF 语义（明确）**：**行边界** EOF（无未完成数据）= 正常结束，`run` 返回
  `0`——BOOT 前与决策循环中一致；EOF 落在行内（不完整尾行）= `protocol_error`；
- **stdio**：Windows 下 stdin/stdout 在任何读写前置为二进制模式（`_setmode`），
  与 `read_line` 的 LF/CRLF 处理一致，防止 `\n`→`\r\n` 转换与计数偏差。

## 注意事项

- stdout **只能写协议行**（run 已负责）；stderr 会被流式丢弃。
- `string()` 返回的 `string_view` 和 `view` 本身只在回调内有效；跨步保存请复制为
  `std::string`——别名/action id 本身也不允许跨步复用。
- v2 的 `actionIds` 条目数不得超过观测的 `maxOrdersPerStep`；同一本方对象、同一
  生产类别每步最多一条命令，超出判 `invalid_action`。
- 响应里不要使用 `actionId`+`actionIds` 混合、不要给 `error` 加额外字段。
- 时间预算：决策含解析序列化共享 CPU/墙钟预算（默认 CPU 600 ms、软墙钟 2000 ms、
  硬墙钟 10000 ms），`decide` 内避免 O(n²) 全量枚举。
