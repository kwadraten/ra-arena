# minimal-cpp-bot（最小 C++ 选手模板）

可运行的最小 C++20 模板，演示开基地、运营和交战的规则闭环。

先查[公开定义](../../cpp-sdk/arena.toml)里的 `observation`、`actions` 和 `messages`，再按 [SDK 说明](../../cpp-sdk/README.md)实现回调。需要读取本席规则时可参考[规则查询示例](../../cpp-sdk/rules.cpp)。独立选手包可以直接运行 `python selftest.py`。

## 文件

- `bot.json`：元数据。`language: "cpp"`，`sources` 列出参与编译的 `.cpp` 源
  文件，`sides` 声明支持的国家（`0..9`，本模板声明全部十个）。
- `main.cpp`：策略实现。决策回调签名见 `ra_arena_bot.hpp`。
- `ra_arena_bot.hpp`：中心 C++ SDK，位于 `examples/cpp-sdk/ra_arena_bot.hpp`
  （本目录不重复存放，构建时经 include path 注入）。提供
  `ra_arena::Value` + `ra_arena::run`，实现 Bot 进程协议 v2 的握手与
  决策循环；bot 不需要自己处理 JSON 线协议。

## 决策闭环

按 [C++ Bot 手册](../../../docs/bot-api.md) 从本席候选选择动作：

1. `deploy`：开局展开基地车；
2. `place`：放置生产完成的建筑；
3. `produce(building)`：低电补电厂，否则按 矿场→兵营→重工→雷达 序列，
   齐了之后补第二座矿场（阵营无关，按类型后缀匹配，三阵营通用）；
4. `produce(vehicle/infantry)`：矿车保底 1 台，之后持续出战斗单位，
   已排队/就绪的类型不重复下单；
5. `attack`：所有攻击候选直接下令，同一单位每步至多一令。

## 协议（由 ra_arena_bot.hpp 实现，docs/bot-protocol.md）

- stdin 收到 `BOOT\n` 后回复一行
  `{"type":"ready","protocolVersion":2,"name":"minimal-cpp-bot","version":"0.1.0"}`；
- 每收到一行 BotView JSON 观测回复一行 `{"type":"act","tick":N,"actionIds":[...]}`
  （无指令时 `"actionId":"wait"`）；
- stdin EOF 正常退出（退出码 0）；协议/运行错误先回
  `{"type":"error","category":...}` 行再以退出码 2 结束；
- stdout 只写协议行；stderr 会被丢弃。

## 本地构建（仅供调试；正式编译由评测流水线完成）

```bash
# Linux/macOS（-I 指向中心 SDK）
g++ -std=c++20 -O2 -I ../../cpp-sdk -o bot main.cpp
# Windows (MSVC)
cl /std:c++20 /O2 /EHsc /I ..\..\cpp-sdk main.cpp
```

## 自测配置

四张官方地图的配套 1v1 陪练模板（四支 C++ 陪练 bot，不使用内置 AI；本地开发调试也可自行使用内置 AI 对练）：

- [冰天雪地 `ice` vs Themelios](../sparring-cpp-1v1-ice.json)
- [万福玛利亚 `hail-mary` vs Stardust](../sparring-cpp-1v1-hail-mary.json)
- [埃及之旅 `egypt` vs Iron](../sparring-cpp-1v1-egypt.json)
- [沙丘一角 `dune` vs Turtle](../sparring-cpp-1v1-dune.json)

模板中 `contestant` 指向 `../../runtime/cpp-bots/contestant`（本地构建产物
目录，含 `bot.json` + `build.json` + 原生可执行文件），陪练指向
`../../runtime/cpp-sparring/` 下的四支暂存 C++ 陪练，**不开启 `trustedBots`**。
仅 Linux 可信本机自测需加 `--allow-unsandboxed-cpp`。
