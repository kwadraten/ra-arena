# Versailles 自测摘要

## 构建与协议

- 提交国家仅为法国，`bot.json` 的 `sides` 为 `[2]`。
- 使用官方 C++20 SDK，协议为 v2，握手声明 `VIEW3`；stdin 正常 EOF 返回 0，stdout 仅写协议。
- 统一 `tools/build-cpp-bot.py` 构建通过，工具链为 `g++-14.2.0`；另以 `-Wall -Wextra -Wpedantic -fsyntax-only` 检查通过。
- 128 个作战单位同时推进的压力探针：128 条指令、128 个唯一执行者，回复 4025 字节，低于 16 KiB 上限；本机回复构造约 42.47 ms。
- 工程师限流探针：同一不可完成目标连续出现 361 tick，仅在 0、30、…、330 tick 尝试，合计 12 次后停止。

## 四图陪练

所有列出的对局均使用 `fogOfWar: false`、`rules: full`、`shortGame: true`、`mcvRedeploy: true`、16 帧决策间隔、600 ms CPU 限额和 6 游戏分钟上限。最终结果均为正常裁判平局，不是 bot 决策超时；本席 `faults` 均为 `null`，`platformStalls` 均为 `[0,0]`。

| 地图 | 对手与参数 | 结果与运营/交战证据 |
| --- | --- | --- |
| ice | themelios；10000 资金、0 初始部队、关超武 | maxFrames 平局；34 次生产、11 次放置、233 次直接攻击，建成重工、雷达和法国巨炮 |
| hail-mary | stardust；10000 资金、10 初始部队、开超武 | maxFrames 平局；29 次生产、9 次放置、737 次直接攻击，完成采矿、重工和装甲生产 |
| dune | turtle；5000 资金、10 初始部队、关超武，本席为 p2 / 出生点 1 | maxFrames 平局；7 次生产、4 次放置、341 次直接攻击；工程师占领尝试被限制在 12 次，不再出现此前 808 次重复下单 |
| egypt | iron；20000 资金、0 初始部队、开超武 | maxFrames 平局；57 次生产、16 次放置、484 次直接攻击；`ForceShieldSpecial` 向己方建造厂发射并被裁判 `admitted` |

最终源码的超武目标修正为：攻击性武器只打当前可见敌建筑，力场护盾打己方建造厂，跳过不适合单目标接口的超时空转换。ice、hail-mary、dune 的回归使用修正前一版产物，但这些对局未触发超武，非超武代码与最终版相同；egypt 对最终超武路径做了完整复测。egypt trace 中 `attack`、`produce`、`deploy`、`place`、`capture`、`guard`、`repair`、`set_rally` 和 `superweapon` 的 rejected 均为 0；9 次远程行军 `not_admitted` 未导致弃权或故障。

egypt 最终 trace 的本席计时：CPU p50 110 ms、p95 160 ms、p99 170 ms，墙钟 p99 约 228 ms，平台停顿为 0，低于 600 ms 每步预算。

## 范围

自测平台为 Linux x64 本机非沙箱开发模式，未关闭计时，未使用排名开关。未在 Windows x64 / MSVC 环境执行复测；正式性能与兼容性仍以主办方 Windows 复测为准。提交目录不包含二进制、脚本、模型数据、原始日志、回放或训练集。
