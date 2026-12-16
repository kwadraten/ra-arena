# 寄生、运输与经验的原版判定

适用 RA Arena 的 YR 原版规则。这里的 Ares 工程与引擎中的 Ares 扩展开关相互独立。表内数值均来自本机 rulesmd.ini，SHA-256 为 3d341ef8a13a4b5ab24af2eef48ac94931ac2bb87d950fe3330a07e2d25672ef，与引擎从 expandmd01.mix 选择的规则一致。地图、模式、扩展或对象状态改变时，需要重新判定。工具输出候选和条件结果，未执行实局指令。

从仓库根运行，Python 只依赖标准库。单文件上限 8 MiB。原版、参考样本及日志都不进源码。

~~~powershell
python -B -m unittest discover -s sparring/rust/ares/research/rules -v
New-Item -ItemType Directory -Force runtime/ares/rules | Out-Null
python -B sparring/rust/ares/research/rules/carrier.py ini/rulesmd.ini third_party/vera20k/tools/spatial_oracle > runtime/ares/rules/carrier.json
~~~

## 蜘蛛清除和强制攻击

判定来自 [伤害入口](../../../../../third_party/vera20k/src/sim/combat/world_receiver.rs#L1472)、[寄生前置处理](../../../../../third_party/vera20k/src/sim/combat/parasite.rs#L1891)、[强制退出](../../../../../third_party/vera20k/src/sim/combat/parasite.rs#L922)和[宿主失效](../../../../../third_party/vera20k/src/sim/combat/parasite.rs#L1187)。下表只描述已经附着的非海军 DRON。抑制计时的已证作用是影响退出和宿主失效时的存活判定，没有据此推断停止啃咬。

| 事件 | 宿主和蜘蛛的结果 |
|---|---|
| 非 Sonic 第三方原始伤害 d 大于 SuppressionThreshold=5 | 计时覆盖为 2d−5 帧，仍附着。d=6 得 7 帧，d=5 和蜘蛛自己的啃咬都不刷新。取事件进入 Foot 的数值，不能拿护甲扣血替代 |
| 正常宿主死亡或失效回调 | 计时未结束且蜘蛛不受无敌保护时移除蜘蛛。其他情况进入重新放置流程。因此强打有时能同归于尽，保住宿主的一次普通正伤害不保证清除 |
| 非 Sonic 负伤害 | 设 50 帧再强制退出，非海军蜘蛛当场移除。三国工程师的 IFVMode=1 都选择 FV 第二槽 RepairBullet，Damage=−50，ROF=80。必须命中并进入该回调 |
| 成功执行一次维修站修理 | 同样设 50 帧再退出。满血和资金不足先返回。到站、排队、派发命令均不能证明修理生效 |
| 铁幕成功进入保护分支、回收厂接收车辆 | 同样移除。后者还消耗车辆，代码另调用蜘蛛回收计价，不能当成免费保车 |
| Sonic 命中，或宿主自身传送到 warp 步 | 强制退出但不新增计时。已有计时则移除，否则尝试放回地图，放置仍可能失败。Sonic 还清射手目标。原版 DLPH 具有 SonicZap，不能由此推断任意陆地目标可达 |
| SelfHealing 或全局恢复脉冲 | 没有在这些直接加血的路径找到寄生退出。不能把天启自愈、占领科技维修设施等同于负伤害或修理站服务 |

[维修站回调](../../../../../third_party/vera20k/src/sim/radio/receive.rs#L3466)在费用检查之后产生退出事件。General.RepairBay 列 GADEPT、NADEPT、CAOUTP。[电脑自动寻修和 Repair 任务](../../../../../third_party/vera20k/src/sim/world/unit_repair_seek.rs#L1)的搜索范围不同。UnitRepair=yes 还包括 GAYARD、NAYARD、YAYARD、YADEPT，后者 TechLevel=15。船厂靠泊类别、建筑能否生产、双方归属、空位和实际 CAN_LOAD 必须另查。电脑守卫自动寻修不能外推给人类席位。

其他入口见[铁幕](../../../../../third_party/vera20k/src/sim/superweapon/iron_curtain.rs#L714)、[回收](../../../../../third_party/vera20k/src/sim/building_entry.rs#L403)、[传送](../../../../../third_party/vera20k/src/sim/world/object_turn.rs#L757)。[超时空转换前的 500 帧](../../../../../third_party/vera20k/src/sim/superweapon/chronosphere.rs#L506)和[磁力抬升](../../../../../third_party/vera20k/src/sim/locomotor_lift.rs#L441)仅对海军寄生者直接触发。不要移植到 DRON。原版隐形触发的 Detach_All(false) 若进入 [PointerExpired](../../../../../third_party/vera20k/src/sim/combat/parasite.rs#L1823)，会沿宿主失效处理。扩展 Ares 会保留寄生关系。未验证原版具体宿主能否在附着期间成功隐形。

## 装载资格与游戏效果

[点击层](../../../../../third_party/vera20k/src/sim/world/world_orders.rs#L1970)检查可控、目标非自身、移动、传送、队伍、步兵 BalloonHover 等条件。[接收层](../../../../../third_party/vera20k/src/sim/radio/receive.rs#L1905)检查运输方看到的同盟关系、所在格建筑、乘客被控制、寄生、正在控制其他单位等。[容量](../../../../../third_party/vera20k/src/sim/passenger.rs#L232)用已载乘客逐项累加后向零截断的整数总量 T 判定。新乘客 Size=s 要求 s ≤ SizeLimit 且 T+s ≤ Passengers，不提前取整 s。空载、静止、双方自有、可达、可控且无特殊状态时的原版候选如下。

| 运输类型 | 容量 / 单体上限 | IVAN、TERROR、三国工程师 | DTRUCK | JUMPJET |
|---|---|---|---|---|
| FV | 1 / 1 | 可候选 | 超限 | BalloonHover 拒绝 |
| HTK、SHAD、BUS、PROPA、BFRT、DDBX | 5 / 2 | 可候选 | 超限 | 同上 |
| HIND | 10 / 2 | 可候选 | 超限 | 同上 |
| LCRF、SAPC、YHVR | 12 / 6 | 可候选 | Size=3，空载理论上限 4 辆 | 同上 |

表不保证所有类型可生产或现场有路径。载具自身尺寸也适用于嵌套候选，例如 FV 为 3，先有乘员不自动把乘员尺寸另加到外层。未实测具体组合连续入舱和出舱。BFRT 的 OpenTopped 仍受武器 FireInTransport 限制，IvanBomber、TerrorBomb 均为 no。FV 则由乘员 IFVMode 选择车体槽位。

[常规致死分支](../../../../../third_party/vera20k/src/sim/combat/techno_death.rs#L200)要求 Explodes、当前等级对应能力或当前编号槽 Suicide。通过后以 DeathWeapon 优先，再找当前槽，最后才是全局回退。模型只覆盖表内普通新兵致死，未覆盖出售、坠毁、低空落水、特殊致死标记及扩展。

* 空 FV、工程师 FV 不因写了 DeathWeapon 就触发死亡效果。IVAN 的模式 7 选第 8 槽 CRNuke，TERROR 的模式 11 选第 12 槽 CRTerrorBomb。两者都通过 Suicide 门，死亡效果均优先用 FV 的 CRNuke，原始值 200。不能把 CRTerrorBomb 的 250 叠加。普通 Suicide 发射测试覆盖的是 TERROR，具体两种 FV 组合仍属源码推演。
* [KillPassengers](../../../../../third_party/vera20k/src/sim/world/crash.rs#L1095)递归处理后走 RecordKill 和 UnInit，拒绝逃生也使用该清理路径。它没有给每个乘客依次调用常规致死分支。普通 HTK 等还可能走逃生流程。逃生后独立受伤、成功卸载后死亡、运输车本身附着伊文效果都要单独记事件。不能按货物数量乘以死亡效果。
* 独立对象 DTRUCK 常规死亡选 Demobomb 300，TERROR 选 TerrorBomb 225。[IVAN 独立死亡](../../../../../third_party/vera20k/src/sim/bomb.rs#L9)选 IvanBomber，标称 400 是附着入口，结算读取 CombatDamage.IvanDamage=450 和 IvanWarhead=IvanWH。普通附着本身无直接伤害，发起者必须是步兵，目标还没有该附着。计时结束点为附着帧 + 450，严格晚于结束点且非 limbo 的更新才触发。载入 limbo 不延长倒计时。正常死亡在自身死亡效果之后检查附着，UnInit 或解除路径可静默清除。这些原始值都不能直接等同扣血、范围损失或经济收益。

## 乘员与飞行兵升级

[经验归属](../../../../../third_party/vera20k/src/sim/combat/record_kill.rs#L10)按击杀者判断。stock 下 FV 的击杀给可训练车体，满级也不转给乘员。OpenTopped 乘客击杀优先给可训练运输车，否则回到可训练击杀者。建筑驻军另走开火索引，不适用 FV 模型。Ares 扩展的 elite_ifv_kill_promotes_its_gunner_immediately 只验证扩展分支。JUMPJET 是可训练步兵，空中状态没有从这条经验路径中排除它。原版 Cost=600，Primary=20mm，ElitePrimary=20mmE，飞行中实际击杀尚无专门录像验证。

[经验累加](../../../../../third_party/vera20k/src/sim/combat/veterancy.rs#L844)按受害者等级 0、1、3 分别取计价的 1、2、3 倍积分，友方或非正计价给 0。原版两边计价都应用受害方的 Cost_Of 修正。经验增加量为积分除以接收者计价与 VeteranRatio=3 的乘积，封顶 VeteranCap=2。逐步按 x87 有效位 53 向零截断，写入单精度再截断。等价新兵连续击杀第三次是 0.99999994，第六次是 1.99999976，第四次才一星，第七次才三星。单次正好 1800 积分则可让计价 600 的新兵直接一星。模型支持有限正常浮点范围，不推演异常配置的 NaN、溢出和计时回绕。

## 接入和证据范围

* [动作契约](../../../../../protocol/actions.toml)及[宿主检查](../../../../../engines/vera/host/src/actions.rs#L610)区分请求和候选。board 要求己方可控运输目标及实际 Board，unload 由运输方提交。repair_vehicle 仅限首乘员为同主工程师的 FV、可见自有受损 Unit 和实际 RepairVehicle。维修设施用 enter 请求，要求己方非出售建筑且真实 Enter，回收另走 recycle 和 Grind。repair、engineer_repair 是建筑修理。对己方单位的对象 force_attack 还要求可见、切比雪夫距离不超过 5、合法战斗角色、可控目标、非时空攻击和引擎实际返回 Attack。格点强攻与对象强攻不等价。
* [公开视图](../../../../../engines/vera/host/src/view.rs#L329)可显示 repair 模式，协商 own_veterancy 后己方非建筑给等级 0、1、3。cargo 是采矿单位的矿物量，occupants 是可驻守建筑人数。未见移动运输乘员名单、精确经验、寄生关联、抑制结束帧或伊文计时公开字段。计划层可维护待确认关联、可见性和超时，按当前合法候选复查。不能把乘员消失当作入舱成功，也不能从恢复血量断言已清除蜘蛛。目标与运输预算均可能截断候选。
* 独立模型复算原生 unit_transport_can_enter 23/23，veterancy_add 219/219。对 VERA 策略保留第 198 行反例（从零编号）。裸函数接受 −700 积分，VERA 保留 0.5 原值。真实击杀调用不产生负分，217 个正积分全部吻合。比较输出带失败输入，常规合成单测 9 项。
* VERA20K 测试程序 SHA-256 为 AC83274E4F8189E50E8D03690D10AC2C57F67464A2C594EB315BC847BCC72DD2。两个 REQUIRE 同时启用，起初 38/59 通过，另 21 项缺 Hills.mmx，未进入断言。用第三方原有 tools/mix_reader.py 在本机 multi.mix 取 Hills.map 的同一份 144458 字节，SHA-256 为 780d5d6e6d3c81ac0d510a5df326848dd426b3d840ac290114f44faf8eab9e9e，在独立资源目录按夹具名称提供，不改引擎。原 59 项连同间谍规则测试 60/60 通过。另跑附着计时、原生事件、修理站进场服务和电脑寻修 17/17 通过。测试含扩展分支和不同场景，不能当成 77 次原版实战。临时合成地图的排障试跑未计入。
* 到目前为止，原版逐案直接覆盖的行为包括感染车辆移动与开火、蜘蛛自身啃死宿主后存活、Sonic 退出、传送退出、普通乘员进出和状态恢复等。第三方正伤害再致死、各维修站对真实 DRON、各种装载组合的死亡结算、FV 与飞行兵实战得分仍需端到端场景。不要把源码推演升级为实局保证。

以下命令复用已编译引擎及本机已有授权资源，依赖测试程序需要的零售 INI 夹具。缺失时保留失败，不能关闭 require 计通过。

~~~powershell
$sim=(Get-Item runtime/ares/engine-check/debug/deps/vera20k_sim-*.exe).FullName
$env:VERA20K_REQUIRE_RETAIL_INI='1'
$env:VERA20K_REQUIRE_RETAIL_ASSETS='1'
$env:RA2_DIR=(Resolve-Path runtime/ares/rules/carrier-hills).Path
& $sim --include-ignored 'sim::combat::parasite::tests::' 'sim::world::drone_rocking_tests::' 'sim::passenger::gunner_tests::' 'sim::passenger::tests::' 'sim::combat::veterancy::tests::' 'sim::world::suicide_fire_tests::' 'sim::combat::combat_tests::death_effects_tests::' 'unit_transport_can_enter_matches_original_radio_controls' 'elite_ifv_kill_promotes_its_gunner_immediately' 'retail_fire_once_ivan_releases_target_on_attach' 'vehicle_passenger_escape_matches_native_caller_scatter' 'a_moving_carrier_turns_passengers_away' 'lifecycle_authority_transport_uninits_passengers_in_cargo_order_before_carrier_notify' 'retail_rules_name_the_spy_and_what_it_enters' --test-threads=1
& $sim --include-ignored 'sim::bomb::tests::native_' 'a_limbo_carrier_does_not_expire_its_bomb' 'a_bomb_survives_a_snapshot' 'sim::world::unit_repair_seek::tests::' 'constructed_depot_waiters_take_the_freed_slot_in_live_logic_order' 'shared_enter_radio_and_depot_arrival_match_original_controls' --test-threads=1
~~~
