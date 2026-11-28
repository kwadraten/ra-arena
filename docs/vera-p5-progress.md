# VERA P5 验收记录

P5 把现有 Lua SDK 动作接入 VERA；额外人类动作和每步批量命令属于 P5b，本阶段协议仍每席每步一条回复。`nativeAiSide` 明确拒绝 VERA。补丁和路径见 [vendored 清单](vera-patches.md)。

## 零售 Lua 对局

以下为第 1 轮的本地结果。每个列出的回放均用主机 `verify` 重跑了全部哈希；文件在对应目录的 `replays/round-1.json`，统计在 `results.jsonl`。

| 配置 | 本地目录（`runs/` 下） | 结果 | 已验帧哈希 / 末态 |
| --- | --- | --- | --- |
| `live-contact` | `p5-final-contact` | `contact` 胜，第 647 帧；34 次直接攻击 | 648 / `f582aa9ff07d38d4` |
| `live-tech` | `p5-final-tech` | 11500 帧超时；实产 E1、MTNK、ORCA、DEST，六条队列均有产物；坦克暂停、恢复、取消各一次；额外的 DLPH 未出厂 | 11500 / `90967e4bfa25d6f9` |
| `live-special` | `p5-final-special` | 5000 帧超时；观察到本方 CAOILD，接纳对地强攻、伪装、渗透 | 5000 / `008e15c52cc0ba8d` |
| `live-transport` | `p5-final-ifv` | 第 5581 帧卖空基地；夹具先观察到工程师登乘、坦克 HP 回升、工程师卸载 | 5582 / `70648fd03a145b7e` |
| `live-transport-modes` | `p5-final-modes` | 第 4577 帧卖空基地；夹具先观察到 SHAD 和 LCRF 各自登乘及卸载 | 4578 / `039475a56b9d2323` |
| `lua-full` | `p5-final-lua-full` | 22000 帧超时；两席共 2198 次攻击移动、246 次采矿、42 次直接攻击 | 22000 / `004fcc0f638a901f` |
| `lua-arena` | `p5-final-lua-arena` | 4500 帧超时；两席各 282 次攻击移动，无其他下单 | 4500 / `e7f66312b2570d3e` |

运输夹具的对手获胜是夹具结束信号。常规对局未调 bot；行为数据表明双方频繁重发攻击移动，且直接接战有限，不足以判定还有哪些引擎差异影响胜负。

零售 Rust 回归另直接检查引擎状态：中立建筑换主、工程师乘员状态、受损坦克恢复 HP、卸载后乘员返回地图、已出售建筑移除；间谍基线触发停电，目标先被友方占领或变为中立时不消耗间谍、不触发停电。两席同构点击不会更改模拟哈希或 CellClass Dummy。可见性回归覆盖探测器揭示隐形、Spy/Mirage 伪装、近旁视野下仍有效的敌方 gap，以及只看见建筑地基边缘时不输出锚点。

Cargo Release 构建通过，13 个 host 单测、1 个 live-replay 单测及 10 个零售 Rust 测试全部通过；.NET Release 构建与 `self-test` 通过。core Release 专项测试确认：目标在飞行中换成己方时拒绝时空命中，之前的链接保持不变；同样输入在未启用 Arena 时仍沿用原行为。整个 Temporal 模块另运行 42 例：39 通过，3 个上游零售夹具因本机素材没有 `Hills.mmx` 未能运行到断言。

## 回放与观战

包含 `startup.arena_effect_rules=true` 的双席开局烟测由主机验证 240 帧；重建的 viewer 文件回放及增长流均到第 240 帧，末态 `f71a9dc63594e6e6`。手动关闭回放中的该字段会在开局哈希检查被拒绝。新版 viewer 也成功回放了一段没有该字段的旧回放（557 个 checkpoint，`5455e82e8301ffee`）。

viewer 另完整回放了含占领与间谍指令的 `live-special`：5000 个 checkpoint，末态 `008e15c52cc0ba8d`，与主机相同。

只读 gap 查询只改变 host 联系人投影，不写入模拟状态。最终源码构建通过了增长流烟测。P4 的文件回放及观战接口不依赖新动作类型。
