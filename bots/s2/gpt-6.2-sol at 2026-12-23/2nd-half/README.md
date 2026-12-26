# Mistral-2 · 下半场

RA Arena 第二赛季 1v1，法国（国家编号 `2`）。C++20，使用赛事 SDK 的 v2 JSON Lines 接口。

在选手包根目录构建及自测：

```sh
python3 tools/build-cpp-bot.py --bot bots/mistral-2 --out runtime/cpp-bots/mistral-test
python3 scrimmage.py battle native-medium --side 2 --enemy 1 --seed 44 --waypoints 6 0 \
  --bot runtime/cpp-bots/mistral-test --out runs/mistral-ice
```

策略模块分别负责建造与生产、地形和寻路估计、战斗、工程师与特殊指令。主循环根据公开 `gameMode` 初始化模式策略，只用本席观测和当步合法候选或能力发令。所有局内状态保存在进程内。

- **冰天雪地**：用前出侦察区分步兵潮和装甲堆叠。矿车优先可达的富矿；危险时转移并恢复采矿。装甲与长射程射手配对，避免把小股部队分别送入集火。
- **埃及之旅**：以巨炮、展开的步兵和装载重装大兵的 IFV 稳住经济。接战位置避开辐射，后期把建造范围伸向前线，并派小股机动兵压制矿路。
- **海啸**：侦察岸线放船厂，保持驱逐的短步航行和探测。根据可见的登陆运输、潜艇和空袭分别组织岸防、反潜与防空；航母负责跨岸攻坚。
- **深水炸弹**：直升机先送工程师争中央油井，后续登陆艇补运；有油则为实验室和攻城舰留资，断油时按可用资金重开占领或进攻线路。

[中场复盘与终版自测](self-test-summary.md)记录了各出生点表现、代表对局和资源测量。
