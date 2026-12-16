# 对象移动、防偷与伪装

源码核对以 RA Arena main 02864e882 为准。独立验证命令如下。

~~~powershell
python -B sparring/rust/ares/research/rules/perception.py
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_perception.py
~~~

## Alt 的哪一部分已有实现

[协议](../../../../../protocol/generated/vr1.md#L76)有 move_target。[host](../../../../../engines/vera/host/src/actions.rs#L548) 验证本席可控对象、非自身的当前可见目标、参数和许可格，向 object_move_click_with 传入 MoveAction::Move 和 false。玩家已经指定移动意图，跳过了鼠标正常点敌人优先攻击的选择。仍须通过对象类别和点击检查。可以拒绝，也可以返回对象导航或坐标导航。[对象点击](../../../../../third_party/vera20k/src/sim/world/move_cell_input.rs#L2915) 对场内普通地面车辆，目标已探索、可达且非 NoMove 时保留对象。这里的 force_move_key 仅在步兵分支改变选择。不可达、未探索等情况搜索附近格，失败或哨兵结果还须看上层处理。[MoveToObject](../../../../../third_party/vera20k/src/sim/world/world_commands.rs#L904) 写入移动任务及对象导航目标。

因此坦克指定移动到敌方对象有入口。协议缺少独立 Alt 位，不能表达全部 UI 修饰组合。也没有保证碾压、锁定脚下子格或回报实际路径的指令。实用比较是同一辆车分别试 move_target、move 至目标后一格、原地继续攻击三种候选，用 [接触与机会成本](INTERCEPT.md) 判分。接触时同层、同格、平面距离平方 ≤16383 等条件仍独立存在。移动成功而未压到、普通车遇到已部署 GGI 都是反例。升级前 sim 的 approach_crush_tests 与 paratrooper_crush_tests 合计 8/8，仅覆盖引擎分支。这里的点击测试为合成逻辑，尚无新版两席端到端碾压实测。

## 树、间谍与幻影的可见性

[contacts.rs](../../../../../engines/vera/host/src/contacts.rs#L54) 先检查对象类别、可玩区域、地面视野、敌方裂缝及对象迷雾，再要求（未完全隐形或被感知）且（未伪装或该席位已探测伪装）且 visual < 5。关闭黑幕只放宽其中一部分。[view.rs](../../../../../engines/vera/host/src/view.rs#L169) 输出的 mapObjects 包括真实地形 object 及非资源 overlay，未把伪装车辆增补成树。未过门的敌方记录完全消失。即使已导入开局树表，也不能靠找新增树木来识别。原版 DefaultMirageDisguises 是 TREE01 到 TREE04。通过可见检查时能得到真正类型。

[局部自动索敌](../../../../../third_party/vera20k/src/sim/cloak_disguise.rs#L884) 与 [全席位探测计数](../../../../../third_party/vera20k/src/sim/sensor_lifecycle.rs#L410) 分开。DOG、ADOG 的 DetectDisguise=yes 可供人类侧被动索敌使用，仍依赖射程、目标和任务。未配置的 DetectDisguiseRange 为零，普通狗不会把全队视野打通。原版只有 NAPSIS 配置 15 格，且建筑传感器登记受建设阶段与 [修复开关](../../../../../third_party/vera20k/src/rules/ruleset/lookup.rs#L1215) 约束。SPY 的 PermaDisguise 不能套下面幻影的受伤和相邻逻辑。建议在矿厂、科技、兵营和重工入口按路径布狗，留出自动索敌窗口。对已见工程师优先估算入楼和拦截的时间差。近期丢失目标位置只做巡逻候选，不能继续使用已不可见的敌方 ID。

## 识破窗口的独立验证

重新计算原生 spatial_oracle/mirage_disguise.json 的指定字段。静止获取或移动解除伪装 10/10，相邻检查、桥层与重新伪装计时 30/30，按实测 HP 差计算揭露时长 8/8，合计 48/48。样本只证明这些分支和输出，未还原伤害本身、树的随机选择或裁判投影。

[逻辑](../../../../../third_party/vera20k/src/sim/cloak_disguise.rs#L1310) 中静止幻影在游戏活动且帧数非 8 的倍数时检查八邻对应层，每格看第一名步兵。自己脚下、相邻仅有车辆、同格友军步兵排在敌兵之前均不满足。侦察步兵连续占据合适相邻位置两个模拟帧可跨过跳检帧，触发原版 InfantryBlinkDisguiseTime=20。若其它可见条件全程成立，遍历观测相位得到 16/16 至少采一次。幸存、非永久且具备伪装能力的车辆，实际扣 3 HP 的样例揭露 6 帧，仅 6/16 相位能看到。死亡、回血都未触发对应计时。纯视觉闪烁或 AI 选择目标不能保证协议出现记录。建议在近期消失格外圈走一圈，更新真实可见目标后才点选。这里未验证实际生存率、判定顺序或成功拦截率。
