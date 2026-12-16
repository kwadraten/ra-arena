# 工程师接管后的出售、生产和短局存活

限定 RA Arena 本机 VERA20K 的原版 YR 路径。下文原版金额假定本席使用玩家规则、国家与工厂折扣系数均为 1。地图叠层、触发器、扩展规则和不同席位会改变结果。

## 接管与兑现

1. [工程师进入](../../../../../third_party/vera20k/src/sim/world/world_orders.rs#L3751)成功走所有权转移。[转移实现](../../../../../third_party/vera20k/src/sim/world/sim_house_ownership.rs#L1504)给易手建筑设置 HasBeenCaptured，关掉原维修。原主再夺回同一对象也不会洗掉标志。新造异国建筑、新展开的异国基地车不能单凭型号判为已占领。载具收起或重展应按新对象重新核对。只下达进入命令并不能证明易手。
2. [接管后自动出售](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L399)受初始主人、局制和玩家规则约束。选手接管成功后须另发合法出售动作。[宿主](../../../../../engines/vera/host/src/actions.rs#L494)与[模拟器](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L760)仍检查所有权、禁止出售、施工/出售状态、吸取和建造动画等条件。对局可收起基地时要区分普通出售和收起，不能给收起计退款。
3. [出售流程](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L9)第 0 阶段可先卸升级并退其款，第 1 阶段等泊位解除等条件满足后疏散驻军与乘员，随后逆播建造动画。普通出售第 2 阶段到末帧先执行回调，再给届时的所有者退款。不存在通用的点击后固定 16 帧到账保证。先把预计退款作为或有收入，收到下一步现金后再规划可支付额。提前被拆不能保证完成出售。
4. [退款](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L128)若 Soylent 非零取截断(Soylent × 国家系数)，否则先截断(规则成本 × 工厂系数 × 国家系数)，玩家再乘 RefundPercent 并截断，原版为 50%。普通电脑走非玩家规则时后一层取全额。原版公式中没有剩余生命比例、原主实付金额和缴获惩罚。残血加大来不及结算的风险。
5. [工厂候选](../../../../../third_party/vera20k/src/sim/production/can_build.rs#L1483)排除有效或排队中的 Selling。生产与交付是分开的检查，卖掉主厂后可能转到另一合格厂。[交付](../../../../../third_party/vera20k/src/sim/production/production_placement.rs#L469)找不到厂时本次返回 CannotPlace，保留队头。不可据此推断后续一定保留、取消或退款。旧主的生产队列没有成为新主可领取的资产。前线连续出工程师需要先确认实际出厂，再卖兵营。见 [前沿兵营](FORWARD_BARRACKS.md)。

## 原版乘员

| 建筑 | 玩家普通出售 | 已接管后创建尝试，按现主盟军 / 苏军 / 尤里 |
| --- | ---: | --- |
| 三系建筑厂 | 1500 | 1 / 3 / 1 |
| 三系战车厂 | 1000 | 1 / 2 / 1 |
| 三系兵营 | 250 | 1 / 1 / 1 |
| GAREFN、NAREFN | 300 | 1 / 1 / 1 |
| YAREFN | 禁售，不能普通接管 | 不适用 |
| CAOILD、CAAIRP | 可占但禁售 | 不适用 |

[次数](../../../../../third_party/vera20k/src/sim/crew_survival.rs#L355)受 Crewed、NoSurvivor、阵营与有效除数约束。满足时为 clamp(退款整除除数, 1, 5)，三系除数分别 500、250、750，已易手翻倍一次。[类型](../../../../../third_party/vera20k/src/sim/crew_survival.rs#L329)在普通建筑厂且未易手时，每次随机 0..99 小于 25 才可抽到全局 ENGINEER，至多一名，重复会重选。独立抽取近似下 n 次至少抽到一名的概率是 1 − 0.75ⁿ。未占领建筑厂对应 3、5、2 次，约 57.81%、76.27%、43.75%。已易手建筑厂工程师概率为零。其余乘员按现主 E1、E2、INIT，[武装对象](../../../../../third_party/vera20k/src/sim/crew_survival.rs#L1737)还有 15% Technician 抽取。创建尝试、实际落地、存活与后续成功占领是四个不同事件。不能把下一栋工程师收益记到本栋出售上。

## 基地车与短局

- 原版移动 AMCV、SMCV、PCV 都是 heavy，未标心灵免疫。YURI、MIND、YURIPR 的对应控制效果对 heavy 系数为 100%，仅说明类型可成为候选，仍受在场、射程、控制容量等约束。[部署检查](../../../../../third_party/vera20k/src/sim/deploy.rs#L478)拒绝心控中和被寄生的车，[收车检查](../../../../../third_party/vera20k/src/sim/world/world_spawn.rs#L4781)拒绝受控建筑厂。原版[接触偷车](../../../../../third_party/vera20k/src/sim/world/world_orders.rs#L615)检查 Thief，扩展路径才是 VehicleThief 或 CanDrive。本机 rulesmd.ini 没有启用三者。工程师普通接管针对已展开建筑。
- [原主查询](../../../../../third_party/vera20k/src/sim/world/house_defeat.rs#L1736)在没有控制状态时返回当前 Owner。因此普通接管后旧主出局清理不会仅凭建筑原属旧主而移除它。心控单位与地图触发转移另读控制关系，不能套用这一结论。
- [开局设置](../../../../../engines/vera/host/src/launch.rs#L200)按显式 short_game 或 cfg.full() 默认值判断。常规短局[存活门](../../../../../third_party/vera20k/src/sim/house_tracking.rs#L1141)为跟踪建筑数大于零，或前三种 BaseUnit 在册数总和大于零。原版前三种正是上述三系车。普通步兵、工程师、赠兵不能单独保命。长局还读活跃单位和特殊矿厂计数。特殊模式、被动阵营、同盟和最终裁决仍由[出局流程](../../../../../third_party/vera20k/src/sim/world/house_defeat.rs#L686)决定。
- [跟踪](../../../../../third_party/vera20k/src/sim/house_tracking.rs#L11)排除 Insignificant、DontScore。1×1 可收起物、收起为 ResourceGatherer 的建筑按车辆记，YAREFN 不能充当保底。CAOILD、CAAIRP 为 Insignificant。跟踪时点包含构造、所有权变化、延迟释放，limbo 不自动移出。生产开始即可能[构造对象](../../../../../third_party/vera20k/src/sim/production/factory_lifecycle.rs#L476)。即使关雾，全图暂时看不到其他建筑和 MCV 也不足以证明跟踪计数归零。局部规划应分开处理最后看见的产线与确证终局。

## 证据和复核

本轮直接检查源码与仓内原生参考记录，没有启动新对局。按 [YARD.md](YARD.md) 可复核普通退款和创建次数。下列行来自 third_party/vera20k/tools/spatial_oracle，字段数值为夹具设定，不是每种建筑都退款 300 或 400。

- captured_building_sale.json 的 joined_cases 共 6 条，接管瞬间现金变化全为 0。仅 ai_capture、third_owner_capture 进入任务 19，human_capture、campaign_capture、initial_owner_recapture、passive_initial_owner 保持任务 5。
- building_sale.json 的 c_captured 是成本 4000 的合成已占盟军建筑，两次 construct 均为 E1。未占 c_yard_seed_2 首人 ENGINEER，c_yard_seed_3 第二人为 ENGINEER。没有用有限种子样本拟合上述概率，也未将非建筑厂样本当作已占建筑厂抽取证明。
- building_sale_triggers.json 的 callback_changes_owner 给 NEW 增加 300，OLD 增加 0。callback_destroys_attached 在最终回调内生命降至零仍给 OLD 增加 400。此例已运行到最终回调，与途中被打断的时序不同。
