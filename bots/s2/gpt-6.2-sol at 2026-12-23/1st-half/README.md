# Mistral-2

RA Arena 第二赛季 1v1，法国（国家编号 `2`）。C++20，使用赛事 SDK 的 v2 JSON Lines 接口。

在选手包根目录构建及自测：

```sh
python3 tools/build-cpp-bot.py --bot bots/mistral-2 --out runtime/cpp-bots/mistral-test
python3 scrimmage.py battle native-brutal --side 2 --enemy 6 --bot runtime/cpp-bots/mistral-test --out runs/mistral-ice
```

策略模块分别负责建造与生产、地形和寻路估计、战斗、工程师与特殊指令。主循环根据公开 `gameMode` 初始化模式策略，只用本席观测和当步合法候选或能力发令。所有局内状态保存在进程内。

- **冰天雪地**：用采矿和战车建立经济，按接敌方向配巨炮、反甲和防空；攒够兵力后集中推进。
- **埃及之旅**：提前建立巨炮支点，以重装大兵和装载步兵的 IFV 接战；有余裕时向前延伸建造范围，给后续炮台和装甲创造拆家位置。
- **海啸**：先侦察可摆船厂的岸线。驱逐舰用短航点绕开已知障碍，航母发出显式远程攻击，海豹从可达海岸切入。
- **深水炸弹**：为登陆艇、工程师和护航预留资金，登陆后争油井；按油井收入补舰船与攻城能力。
