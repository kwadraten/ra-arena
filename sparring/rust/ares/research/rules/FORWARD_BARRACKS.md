# 前沿兵营与工程运输

结论适用于本机 RA Arena 02864e88294c、VERA20K 原版共享生产队列。状态与资格按本席当步公开数据。这里只核对引擎、接口、规则与既有样本，尚未实测新策略在 PCOFDUNE 的胜率。

## 可以偷兵营后原地出工程师吗

可以。普通地图的 GAPILE、NAHAND、YABRCK 均可占领，Factory 为 InfantryType，Owner 覆盖十国。原版 ENGINEER、SENGINEER、YENGINEER 各花 500，前置都是通用 Barracks。三者的 ForbiddenHouses 限定了允许下单的席位原国。按 [crate_rewards.py](crate_rewards.py) 的普通前置与工厂掩码切片，十国分别仅持一种兵营的 30 组都只通过一个型号。盟系 15 组 ENGINEER，苏系 12 组 SENGINEER，尤里 3 组 YENGINEER。没有本系基地不影响这项普通前置。变体、禁用及上限留给当步 produce 校验。

应当分别看四个环节。

1. **占领成功**。使用本步 capture 候选，等同格同类型建筑出现在己方清单。目标可能撤卖、失去资格或被别人抢先。原版 MultiplayerDefaults.MultiEngineer=no。若实际启用 MultiEngineer，非战役高于 ConditionRed 的目标可能先只受损并消耗工程师，见 [world_orders.rs](../../../../../third_party/vera20k/src/sim/world/world_orders.rs#L3593)。不能将一个命令记作一次接管。
2. **前沿出兵位置**。[ChangeOwner 的主厂初始化](../../../../../third_party/vera20k/src/sim/production/can_build.rs#L1800) 会保留同 Factory 原始类型、同 Naval 标志的现存非 limbo 主厂。后方已有主兵营时，前方新占兵营通常需要显式设为主要。已有生产进度也能受益。玩家在[实际交付](../../../../../third_party/vera20k/src/sim/production/production_placement.rs#L469)时才查 object_find_factory(false,true)。它要求在线并按类别、所属掩码、海陆等筛选，排除已收起或正在出售的建筑，不重新运行完整 CanBuild。原版优先第一个合格主厂，无主则取房屋列表最后一个合格厂，不按距目标远近排序。工厂 AI 内 commander_order 路径与玩家交付调用点不同。
3. **付款与交付**。满电 1、2、3 座兵营时三型号周期依次是 5、4、3 帧，54 阶段最短工期 270、216、162 帧。已有队首要先完成，缺钱、停电、出口受阻和决策间隔都会延迟。没有合格生产者时，本次交付调用保留队首。找到生产者但移动产品出口终止失败时走取消与退款分支，匹配已付完的对象可能整单退还并继续后继。普通缺钱自动重试，只有手动暂停且明确出现 resume 才能发恢复指令。
4. **实际落点**。[building_dock.rs](../../../../../third_party/vera20k/src/sim/docking/building_dock.rs#L1033) 按类型标志尝试 GAPILE 西北锚点加 (1,2)、NAHAND 加 (2,2)、YABRCK 加 (2,1)，不通就查基础占地出口表。[生成坐标](../../../../../third_party/vera20k/src/sim/production/production_spawn.rs#L151) 会向占地内缩并视首选格叠加 ExitCoord。车体堵门与密集障碍是失败因素。应记录新单位实际坐标、到前后方兵营的距离、队首消失和同型数量增加，允许在下一次观测前走出数格。设置集结点只改变后续移动，不改变出兵厂。

## RA Arena 操作边界

| 动作 | 选择方法 | 风险及恢复 |
|---|---|---|
| primary_factory | 建筑 capabilities 提供时按 r:{tick}:primary_factory:{建筑别名} | [host](../../../../../engines/vera/host/src/actions.rs#L345) 排除施工态，另要求非隐形、有生产能力且当前非主厂。底层是切换，已排队重复事件可能清主。每步重读能力，消失本身不能证明已出兵 |
| set_rally | 建筑能力提供时按 r:{tick}:set_rally:{建筑别名}:{x}:{y} | 同建筑下一决策再设置。不能用于基地。需通过 playfield、地形和可达区查询，目标格可能被修正或拒绝。尽量用近处已知可达的空地 |
| produce | 用本步公开动作 ID | 兵种按本席允许的型号。与主厂选择不同通道，队列仍需空位。持续看队首而非只看请求 |
| board | 用本步动作 ID，unit 为工程师，target 为己方载具 | [host](../../../../../engines/vera/host/src/actions.rs#L675) 检查己方、载客能力和原生 Board 判定。候选可能被预算截断。不能拿 enter 或移动代替登车 |
| unload | 用本步载具动作 ID | [host](../../../../../engines/vera/host/src/actions.rs#L1115) 需有乘客、当前和队列任务均非卸载、格子有效且可展开或卸载。下车后按新观测重取工程师身份与 capture 候选 |

协议示例见 [wasm-worker 测试](../../../../../engines/vera/wasm-worker/src/tests.rs#L566)。[原生 primary 样本](../../../../../third_party/vera20k/tools/spatial_oracle/building_manual_primary.json) 六组覆盖切换、残留、组别、存活、隐藏与基地。普通双重工样本中，主标志第 4 帧为 [0,1]、第 6 帧 [1,0]、第 7 帧 [0,0]。现有 host 零售测试 primary_factory_exit_and_rally_destination 验证的是双重工，capture_board_ifv_repair_unload_and_sale_take_effect 使用中立油井、工程师和 IFV。两者都不能单独证明异国兵营实局连占。

## 步行、乘车与前沿继续生产

此前技能流程将工程师主要认作维修乘员，缺少维修需要时不登车，普通非 Gunner 运输也没有分配工程师接管任务。这是策略覆盖缺口。FV 可载 1 名，HTK、BFRT、SHAD 可载 5 名，工程师 Size=1。IFV 登车后转换维修模式，真正占领仍须先卸载。载具和乘员应共同保留到上车或失败释放，途中不能又把同一工程师派去步行。

以本地样本中的 (55,80) 到 (81,53) 直线距离约 37.48 格为量级估计。[理想速度](MOBILITY.md)工程师、FV、HTK、BFRT 分别约为 10、25、20、10 内部距离单位每帧，直线匀速下界约 960、384、480、960 帧。FV 与 HTK 已就绪时，额外集合、登卸和绕行合计应分别小于约 576、480 帧才有纯速度收益。若需要新造，应按两条队列可并行的最早会合时刻估计，另考虑工厂建成、单厂工期 324 或 270 帧及其他生产机会。BFRT 理想平地无速度优势。真实地图还会受到地形、拥挤、转弯与战况影响。

若另一名工程师已经在前线，优先比较其直接占领和从前沿兵营重新出兵的时间。以剩余三处目标为例，首名抢兵营后双兵营仍共用一条队列，三名后继至少需要 648 帧并支出 1500，再计最后一段步行。若当地兵营周边出口拥堵、守不住一轮生产、抢先接管基地有更短决胜时间或现金不足，不应把先占兵营设为绝对优先。
