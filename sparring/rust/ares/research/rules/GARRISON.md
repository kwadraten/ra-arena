# 驻军、战斗碉堡和坦克碉堡

[版本边界](NATIVE_AI.md#版本边界)。源码静态复核以 main 02864e88294c3370fb0de7aeb602d8118ed30168 为准。下面的原生核对与合成测试不需要新裁判。均从仓库根目录执行。

~~~powershell
python -B sparring/rust/ares/research/rules/garrison.py
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_garrison.py
~~~

## 步兵驻军

原版注册表中 164 种建筑设置 CanBeOccupied 和 CanOccupyFire，容量 1、3、4、5、6、8、10 的种类数分别为 1、3、3、15、7、9、126。该统计含自建 NABNKR，不能假定某地图存在全部对象。NABNKR 的基础为 2×2，容量 5。原版 Occupier 仅 E1、E2、INIT。GGI 不能进。

[协议实现](../../../../../engines/vera/host/src/actions.rs#L641)要求 garrison 能力、可见的己方或中立建筑、没有正在卖出，并通过 [CanDock](../../../../../third_party/vera20k/src/sim/passenger.rs#L1206)。双方存活，步兵未在运输中，建筑未建造或拆除、中心在可玩区、未传送，己方或被动阵营，人数低于容量，无心控，原版建筑血量严格高于红线 25%。NPatch 同己方例外及模组白名单另判。mapObjects 扩展给己方占用数和容量，非己方只凭可见容量不能保证有空位。要对正在前往的步兵预留名额，下一拍核对归属和人数变化。

[射程](../../../../../third_party/vera20k/src/sim/combat/combat_weapon.rs#L1781)为 5+floor(min(宽,高)/2)，NABNKR 取 6，自动搜索额外一圈不等价于可开火。常规和一星先查 OccupyWeapon，精英先查 EliteOccupyWeapon，缺失时退回本等级主武器，不能把普通驻军枪当精英缺省项。射击成功后先轮换再取[下一人冷却](../../../../../third_party/vera20k/src/sim/combat/world_fire.rs#L3132)，原版下一位还有获得击杀归属的情形，修复规则另判。单发正常条件下，建筑作为射手，伤害先乘 1.2，装甲与弹头仍需另算。重装计时先按下一把枪和建筑所属方修正，加抖动，再整除人数，然后除以单精度 1.2 并截断。半自动模型不代替索敌和开火门。

|人选|普通/精英驻军枪基础伤害|普通驻军初始伤害|同类 1/5/10 人计时范围|
|---|---|---:|---|
|E1|30/40|36|12–14 / 2 / 0|
|E2|20/30|24|16–18 / 3 / 1|
|INIT|63/73|75|12–14 / 2 / 0|

10 人只考虑允许容量 10 的建筑。计时 0 指该计时器不再限速，不能推出同一帧任意多次射击。混编 E1→E2 两人的第一枪伤害 36、冷却 8–9，第二枪 24、冷却 5–6。建筑枪耗弹走[当前射手的弹药](../../../../../third_party/vera20k/src/sim/combat/world_fire.rs#L3563)，上述 164 种建筑均未设置有限 Ammo，不按每位进驻者另加一份弹仓。

引擎有 [红血、卖出、摧毁和 Unload 任务的撤离路径](../../../../../third_party/vera20k/src/sim/passenger/garrison_eject.rs)，共用一个出口逆序撤离，生还无法保证。当前 host 的建筑 unload 仅处理坦克碉堡 occupant，未找到普通驻军同等的公开手动放行。因此不把普通进驻当作随时可逆的短时保护。

## 坦克碉堡

NATBNK 的 Bunker=yes、NumberOfDocks=1。使用 enter，非 garrison。[准入](../../../../../third_party/vera20k/src/sim/docking/bunker_link.rs#L139)要求 Bunkerable、炮塔、当前有武器、非 Hover、无寄生，再查己方在线、可见、无施工或出售、无线槽、不可已占同一建筑等。MTNK、HTNK、APOC 可作为静态候选，MGTK 缺炮塔，TELE 禁入。入驻单位保留自身武器和弹药，普通射程加 2，伤害乘 1.3，计时除以单精度 1.3。特殊武器、射程覆写、弹道与武器选择另判。普通攻击可能转给碉堡承受，但穿透溅射反例能摧毁内部车辆。[建筑 unload](../../../../../engines/vera/host/src/actions.rs#L475)要求占用者归本方，正常离开分配目的地，不能把已下令记作已经离场。

短时避险估值 V×(露天损失概率−入驻损失概率)−错过的输出价值−进出与滞留成本。合成例 V=1000、损失概率 .5 降到 .1、撤离成本 100，少打 50 时净 +250，少打 350 时净 −50。概率是场景假设，不能从本页外推实局保命率。不可确认退出时把滞留视为持续到规划期末。

原生 weapon_range 的 52 个案例逐项比对是否驻军、基础半径、搜索圈和当前武器，52/52 相符。team_recruit_oracle 坦克准入 130/130 行一致，去重只有六组输入。伤害及冷却表来自模型。升级前 sim 34/34 通过，含击杀归属、坦克释放与穿透反例，日志在 runtime/ares/rules/garrison-engine-retail.log。命令筛选如下。

~~~powershell
& $sim --include-ignored 'sim::combat::garrison_oracle_tests::' 'sim::docking::bunker_link::' a_mixed_garrison a_garrison_kill_pays occupants_are_admitted retail_occupier_capture 'sim::passenger::garrison_eject::' --test-threads=1
~~~
