# 双蜘蛛转犀牛（苏军内战）

[CnCNet 玩家 FAQ](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) 的 “Double Drone Rush” 建议工厂出双蜘蛛、补矿车，随后接犀牛，抓武装矿车卸矿的窗口。`drone-rush.lua` 借鉴这套时序；攻击需要本席当步的合法目标，不读取敌方采矿任务，也不把下达攻击等同于寄生成功。

在 B2 运行 `python tools/iron-benchmark.py runs/drone-eval --cases drone-rush --trace own --observe opponent`，可用 `tools/iron-sparring-report.py` 检查蜘蛛是否出场、是否实际下达了对矿车的攻击以及目标此后是否掉血。目标消失也可能是丢失视野。
