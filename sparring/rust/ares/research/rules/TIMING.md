# 帧级前向估算与可观测误差

从 RA Arena 根运行。输入上限每个 8 MiB。这里所有时间都用逻辑帧，[常用评测](../../../../../docs/evaluation.md#L33)每 16 帧决策一次，45 Hz 下约 0.356 秒。实际读取相邻观测帧号，不将 INI 的分钟系数 900 当作评测帧率。

~~~powershell
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_timing.py -v
python -B sparring/rust/ares/research/rules/timing.py ini/rulesmd.ini third_party/vera20k/tools/spatial_oracle > runtime/ares/rules/timing.json
~~~

## 射击事件

每个模拟对象分别保存目标、下一可用帧上下界、连发序号、位置和两组朝向估计。[初始冷却为零](../../../../../third_party/vera20k/src/sim/combat/rof.rs#L15)。[帧尾派发命令](../../../../../third_party/vera20k/src/sim/combat/combat_turret_facing_tests.rs#L77)后下次访问开始瞄准。若转向和接近并行，最早首发估算为 max(实际命令生效帧+1+转向时长, 冷却结束帧, 进入射程帧)。这是简化时序，已对准可提前通过角度门，目标移动、任务重排、视野消失或射线受阻会延后甚至失去开火机会。不能给它固定最晚帧。发射和扣血是两件事，代码不估算弹体飞行及命中率。

[FacingClass](../../../../../third_party/vera20k/src/sim/movement/facing_class.rs#L1) 的普通转动持续 floor(abs(signed16(目标方向−当前方向))/(ROT×256))。ROT=0 时立即转到。ROT=5 的 45°、90°、180° 约 6、12、25 帧。炮塔和车体分别计时，不能把车体换路径转弯直接视为炮塔旋转。实际移动还经过加减速和轨迹。角度容差和转向锁存见 [VARIANTS.md](VARIANTS.md)。

[GetROF](../../../../../third_party/vera20k/src/sim/combat/rof.rs#L167) 每次成功发射后按序号 i+1 判断。未到 Burst 时依次取有效的 BurstDelay0..3，否则随机 3 至 5 帧。最后一发取整(ROF×房屋倍率+随机 0..2)，有 ROF 能力才再乘 VeteranROF 并向零截断。进度按 Burst 取余。脚本只覆盖普通正 ROF、无驻军或地堡、常规发射，53 位中间计算向零截断。不能把单轮总伤害一次扣完。

| 车体 | 新兵两轮首发间隔 | 一星 | 三星 | 三星单轮发数 |
|---|---|---|---|---|
| MTNK | 60–62 | 60–62 | 32–36 | 2 |
| HTNK | 65–67 | 65–67 | 41–45 | 2 |
| APOC | 83–87 | 50–54 | 56–64 | 4 |
| 空 FV | 53–57 | 53–57 | 38–46 | 4 |
| HARV | 20–22 | 20–22 | 29–31 | 1 |

表为倍率 1、无动作打断且各次立即通过发射门的计时器预测，不是实局间隔。三星 APOC 第一轮四发分布在偏移 0、3–5、6–10、9–15 帧，单次决策可能跨完整一轮。0.6 的二进制值和向零截断可让 50×0.6 得 29。形态、国家修正或扩展开关变动时须重算。

[重派命令](../../../../../third_party/vera20k/src/sim/world/world_commands.rs#L3099)重走目标与目的地 setter。Attack 重发相同目标或切换另一非空目标均不直接重置连发索引，仍会重设导航，可能延误接近。Move、Stop 或 Guard 若确实把非空目标改为空，[原版连发进度](../../../../../third_party/vera20k/src/sim/combat/burst.rs#L6)清零，FixOriginalBugs、NPatch 等另算。目标变更不会消除已写入的冷却。普通原版坦克未见必须等满 ROF 才能移动的限制，开火后可把剩余冷却与移动并行估算。需要让连发完成时应留出最后一发窗口。公开状态没有逐发事件、炮塔朝向和精确冷却，不要把重复下令或看到血条变化当作首发确认。

## 攻击建筑

公开对象坐标取 rx、ry。假设为建筑西北格，普通格心以格边为原点，则[射程目标中心](../../../../../third_party/vera20k/src/sim/movement/ground_pose.rs#L691)约为 (256x+128w,256y+128h)。[射程判定](../../../../../third_party/vera20k/src/sim/combat/in_range.rs#L819)先测最小距离。非弧线最大射程加 64×(w+h) 内距，原版 MTNK、HTNK、APOC 主槽的 Cannon 是弧线，不加建筑补偿，另查水平距离、高差、墙崖。地形地层、桥面、发射点、格内偏移及近似开方都会影响边界。仅将移动对象投影到格心就可产生约 181 内距的单端几何误差。[特效瞄准](../../../../../third_party/vera20k/src/sim/combat/fire_coord.rs#L56)可能另加 TargetCoordOffset。几何中心不代表所有弹体的真实落点。

## 采矿和下令

[普通收割状态](../../../../../third_party/vera20k/src/sim/miner/miner_system.rs#L1127)在重新启动后每 9×HarvesterLoadRate+1 帧检查，原版缺省速率 2 对应 19 帧。HARV、CMIN 容量 40、20。满载后可能再等一次检查才返程，空矿格可无收益且邻格移动保留阶段。不能把容量乘 19 当完整往返时间。

[进站](../../../../../third_party/vera20k/src/sim/miner/refinery_dock.rs#L3)需联系和空位，原版停靠格为西北锚点+(3,1)，朝向 0x4000。CMIN 联系精炼厂后的 MOVE_HERE 可触发传送，普通移动不等价。卸载启动后 Stage 到 ceil(0.016×900)=15 才满足支付门，按最低资源槽一次清该槽，混矿分开结算。下表来自 refinery_dock.json 的原生受控历史，arrival 是夹具显式到位事件，不代表实测行驶速度。

| 历史 | 起始 | 到位 | 启动卸载 | 入账 | 卸载标志清除 |
|---|---|---|---|---|---|
| 普通 | 200 | 217 | 265 | 281 (+1000) | 297 |
| 先前繁忙 | 200 | 264 | 309 | 325 (+1000) | 341 |
| 卸载时矿厂失效 | 200 | 217 | 265 | 无 | 265 |

只观测到货量在 (p,t] 增加一次，若仍在同一矿格，则下一次检查估计为 [p+20,t+19]。每 16 帧采样时有 15 帧定位不确定性。比较手动提前回款与继续采矿时，逐项计返程、排队、朝向、卸载和资金缺口。协议需协商 harvestCargo 才能观察矿量，无法仅凭总量区分矿种。[harvest](../../../../../engines/vera/host/src/actions.rs#L1197)要近格和合法候选，回厂用己方建筑 enter 并检查真实许可。已处 Enter 且同建筑为第一联系人时[重复 Enter 可无操作](../../../../../third_party/vera20k/src/sim/world/world_commands.rs#L2819)，不满足该特例的重新派令可能断开停靠。HARV 手动改为 Attack 时不能假定同时采矿。以货量变动和资金流作后验校正，失去观测或矿厂消失要废弃原预测。

## 核验

独立模型核对原生 rearm_timer 的 89/89 次计时写入，techno_target_burst 的 108/108 次索引，turret_cadence 的 16/16 个初始转向，techno_rearm 的 208/208 个普通计时范围。后两者另有 51 项复杂历程和 327 项非普通参数或分支未纳入，区间验证不复现随机序列。使用 [CARRIER.md](CARRIER.md) 的同一引擎程序、Hills 资源和两个 REQUIRE，两个专项测试集分别通过 31/31、9/9，含原版 IFV 转向、攻击暂停采矿、混矿分期支付。日志为 runtime/ares/rules/timing-engine.log 和 timing-retail.log。没有对真实选手局拟合首发或命中时刻。

~~~powershell
& $sim --include-ignored 'sim::combat::rof::tests::' 'sim::combat::burst::tests::' 'turret_cadence_matches_the_original' 'building_aim_directions_match_the_original' 'war_miner_cuts_a_bale_per_gate_hops_without_waiting_and_returns_when_dry' 'a_busy_refinery_leaves_a_second_miners_click_on_select' 'a_guarding_miner_sent_to_a_free_refinery_queues_enter_without_a_destination' 'sim::world::harvest_attack_return_oracle_tests::' 'sim::world::harvest_field_oracle_tests::' 'sim::world::refinery_dock_oracle_tests::' 'sim::world::refinery_dock_continuation_tests::' --test-threads=1
& $sim --include-ignored 'retail_ifv_retargets_its_turret_during_an_unfinished_turn' 'unit_authoritative_fire_kills_target_via_advance_tick' 'gsi_08_03_homing_projectile_widens_the_fire_tolerance_to_0x1000' 'retained_cell_range_matches_original_geometry_and_query_order' 'bunker_range_matches_original_direct_arcing_and_class_controls' 'sim::world::refinery_dock_retail_tests::' 'retail_war_miner_area_guard_returns_to_harvesting' 'retail_war_miner_attacks_without_cutting_ore_and_resumes_its_idle_mission' --test-threads=1
~~~

## 手动回款的合法性和 16 帧风险

[host 观察](../../../../../engines/vera/host/src/view.rs#L134)按矿车公布 c 行能力，未枚举矿车和矿厂的 enter 配对。能力存在只说明可以提交这类目标命令。不能把握手成功、同厂竞争和到账三件事合并。

1. [动作层](../../../../../engines/vera/host/src/actions.rs#L505)要求本步己方可控矿车、仍有 enter 能力、目标和主体不同、arg2=0、目标仍为本方在场建筑、非隐藏、当前或排队任务均无卖出。锚点要在可见地面及高度修正的可玩区内。静态几何候选、曾探索和很早以前的地形缓存都不能证明此项。
2. [单位点击](../../../../../third_party/vera20k/src/sim/world/world_orders.rs#L1802)采用 Select，目标不能正在传送，必须返回 Enter。[CAN_LOAD](../../../../../third_party/vera20k/src/sim/radio/receive.rs#L625)默认检查联系槽。原版陆地矿车和矿厂的关键条件为非施工、非出售、在线且槽空或就是这辆矿车。电力余额不等价于在线锁存位。原版 HARV、CMIN 均 Harvester=yes、Dock=NAREFN,GAREFN，容量为 40、20，两厂均 DockUnload=yes、NumberOfDocks=1。YAREFN 不符合该组合。此分支不按剩余路程、载量或 Dock 名单直接拒绝，但后续自动选厂和真正入厂仍可能失败。模组还可能改变海陆、飞行、乘员名单、回收或吸收分支。
3. [整批校验](../../../../../engines/vera/host/src/lib.rs#L344)还限制批次上限和主体冲突。严格批次任一非法会撤销整批并 REJECT，[裁判后端](../../../../../dotnet/Arena/Backends/VeraBackend.cs#L560)记录 invalid_action。命令通过后在下一帧生效，资源变动、矿厂被夺或摧毁等后续失败应另记。

**不能保证零拒绝。** 设同一公开观察两辆车离矿厂相同距离，厂内没有车辆，隐含槽分别空闲和被另一车预订。stock_dock_click 输出分别为真和假。引擎测试 a_busy_refinery_leaves_a_second_miners_click_on_select 还验证忙厂拒第二车而允许已联络者，a_guarding_miner_sent_to_a_free_refinery_queues_enter_without_a_destination 验证未到达即可联系。两者均包含于上面的实跑集。

cashout_candidate 是保守试验门。必须已协商货量、单车、稳定可见同厂、已观察至少一轮回款、同一车连续两次相隔 16 帧且货量增长未满、无其他回厂承诺。再比较现金缺口和绕路代价。首次提交通知后锁定本轮，到账、转场、断帧、失去目标或控制权都结束原预测，下一轮须重建证据。刚消失第二辆车、同时生产新矿车、厂被争夺或局面不明时回退自动采矿。严格不容许拒绝的模式应让默认采矿逻辑回厂。合成测试验证筛选逻辑，尚无实局拒绝率估计。
