# 移动攻击与规则变体审计

从 RA Arena 根目录运行，依赖本机可信样本和 Python 标准库。每个输入最多 8 MiB。先根规则，后模式和地图的纯文本规则片段，合计不超过九层。工具只分析给定层，调用者须确认本局选中了它们。

~~~powershell
python -B sparring/rust/ares/research/rules/variants.py third_party/vera20k/tools/spatial_oracle ini/rulesmd.ini > runtime/ares/rules/variants.json
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_variants.py -v
~~~

## 三个不同问题

1. [取得新目标](../../../../../third_party/vera20k/src/sim/world/techno_ai/target_scan.rs#L682)。普通人类席位先检查 CanPassiveAquire（原拼写）、武装、时空状态、奴隶归属、控制容量、工程师、驻军等。Move 任务中 BalloonHover 或 Unit 的 IsSimpleDeployer 已停在自身导航格且没有后续计划节点时有独立通路。其他情况下 OpportunityFire 允许通过该层，缺省 false。Guard 另有 AreaFire 限制。非人类 aggressive 且非 suicide 的团队有更早的无目标 Move 特例。通过扫描资格仍需扫描时机、合法对象和命中条件。
2. [已有目标的开火检查](../../../../../third_party/vera20k/src/sim/combat/fire_error.rs#L816)。Unit 先过通用及 U1–6。U7 在 NavCom 存在且 MobileFire=no 时拒绝。U8 在当前武器 FireWhileMoving=no 时检查 NavCom，BalloonHover 改查移动器。U9 对有 NavCom 的火焰或火花粒子拒绝。U10 原版检查对象是否持有 Temporal 实例，连空闲实例也算，扩展 Ares 才去检查当前选中的时空槽。U11 对炮塔转动锁存、未进入发射序列且弹体 ROT=0 返回 Rotating。U12 的 Turret 选择副朝向或车体主朝向。除 OmniFire 和粘液怪外，16 位环形角差绝对值须不大于 2048，弹体 ROT 非零则放宽到 4096。OmniFire 不跳过 U11。U13 还有移动器许可。另有 [MobileFire 关闭时正弹药补给时钟重置](../../../../../third_party/vera20k/src/sim/game_entity.rs#L1625)，不能把弹药补给和 ROF 当成同一时钟。
3. [玩家指定目标](../../../../../third_party/vera20k/src/sim/world/world_commands.rs#L1163)。Attack 提交目标并清原 MegaMission 状态，不附加玩家原移动目的地。[AttackMove](../../../../../third_party/vera20k/src/sim/mission/mega_mission.rs#L217)根据目的地或目标转为 Move 或 Attack，保留继续任务所需字段，另受 PreventAttackMove、类别和首槽限制。[Attack 的 Approach](../../../../../third_party/vera20k/src/sim/world/techno_ai/mission_handlers.rs#L619)接受的新目的地可以在开火时保留。三个问题不能压成一个 moving 布尔值。公开命令收到回执也不能证明保留旧航点或实际已开火。

步兵另走 [I4–I7](../../../../../third_party/vera20k/src/sim/combat/fire_error.rs#L902)。速度比例严格大于 0.1、有导航且动画不可打断、具备 JumpjetTurn 的跳跃移动器正在移动、导航中火焰粒子均可能阻止开火。火花粒子不触发 I7。JUMPJET 未开启 JumpjetTurn，LUNR 开启。脚本仅列举原生样本中的不可打断序列，不把它当成完整动画表。建筑和 Aircraft 有独立朝向及行为规则。

| 原版对象与槽位 | 普通 Move 主动导航扫描门 | 已有目标局部 U7–12，假设已对准、无 Temporal、移动器在动 |
|---|---|---|
| APOC 的 120mmx、120mmxE、MammothTusk | 拒绝 | 通过 |
| MTNK 的 105mm、105mmE | 通过 | 通过 |
| 工程师 FV 的 RepairBullet | 拒绝 | 火花粒子阻止 |
| DISK 的 DiskDrain | 通过 | FireWhileMoving=no 阻止 |

天启的 MobileFire 缺省 true，OpportunityFire 缺省 false。MPNavalMD、MPMeatMD 的 APOC 段仅改 TechLevel 或 CrateGoodie。天启接近指定对象时存在移动开火窗口，表格不证明移动途中必开火。合成变体分别覆盖开关、错误大小写、停驻令牌、边界角差、精英回退和清槽。

## 读取器核查与 Rust 接入边界

* [INI 物理读取](../../../../../third_party/vera20k/src/rules/ini_parser.rs#L13)的 section 和 key 均区分大小写，空项忽略，重复键受原生 CRC 索引影响。不能把所有 key 转小写后无条件覆盖。例如 mobilefire 不会命中 MobileFire。VIRUS 与 Virus 需要保留。另有[同一注册族的 ID 匹配](../../../../../third_party/vera20k/src/rules/native_processing/processed_type.rs#L1211)忽略 ASCII 大小写，接着按保存的 ID 精确取段。这两个阶段必须分离。[布尔读取](../../../../../third_party/vera20k/src/rules/ini_value.rs#L1832)取首字节，不区分大小写的 1/T/Y 与 0/F/N，其他保留默认。
* [加载顺序](../../../../../third_party/vera20k/src/rules/process_owner.rs#L1388)从启动层开始，非战役合格模式层在地图前，特定 TMCJ4F 层可在地图后。LANGRULE 摘要拒绝或无法确定会跳过模式层。地图须进入 Scenario 处理且命中相应族当前已登记成员及精确段名。仅有未引用的同名段不保证分配新对象。武器引用可能在处理中登记新 ID。地图缺字段的行为依赖具体读取器，简单字典覆盖不能表示全部状态。脚本仅处理预先指定且物理拼写已知的对象及槽位，未重现 CRC 冲突、重复键、注册时序、媒体选择、损坏输入的恢复和跨局缓存。
* [槽位读取](../../../../../third_party/vera20k/src/rules/native_processing/pass_techno.rs#L934)按当前层更新 TurretCount、WeaponCount、ClearAllWeapons。TurretCount 大于零时只读编号槽；否则读 Primary、Secondary 及精英对应字段。缺失保留，none 或 <none> 置空，ClearAllWeapons 清两组槽 0、1。原版仅 18 格。Turret=yes 与 TurretCount>0 含义不同。非 Gattling 当前编号由 IFVMode 等驱动，不能用首个正伤害槽替代。[GetWeapon](../../../../../third_party/vera20k/src/sim/combat/combat_weapon.rs#L449)在精英槽确有武器时才替换。普通老兵仍取基础槽。[能力](../../../../../third_party/vera20k/src/sim/combat/veterancy.rs#L501)的 HasWeaponAbility 路径在精英时取两层并集，例如继承 FASTER。
* [对象默认](../../../../../third_party/vera20k/src/rules/object_type/reader.rs#L179)包括 Cost=0、Trainable 默认除建筑外为真，Parasiteable 默认步兵、载具、飞机为真，建筑为假。ImmuneToPsionics 与 ImmuneToPsionicWeapons 独立且都默认仅建筑为真，ImmuneToRadiation、ImmuneToPoison 默认为假。未知 [Armor](../../../../../third_party/vera20k/src/rules/armor.rs#L42) 映射 none 索引 0，地形对象构造默认 wood。缺失 [Verses](../../../../../third_party/vera20k/src/rules/warhead_type.rs#L831) 全 1，短表 VERA 尾部补 1，原生短表可能异常，需标记。百分数按整数前缀，其他取浮点前缀。
* [武器](../../../../../third_party/vera20k/src/rules/weapon_type.rs#L527)初值 Damage、Range、ROF 均为 0，Burst=1，OmniFire=false，FireWhileMoving 和 FireInTransport 为真。[弹体](../../../../../third_party/vera20k/src/rules/projectile_type.rs#L465)默认 AA=false、AG=true、ROT=0。缺失弹体或弹头应报告未知引用。初始规则价格不含本局价格修正，缺失 cost 与明确零价宜分开存储。

## 验证

独立模型逐行复算原生 fire_error.json 孤立 U7–12、I4–7 共 59/59，一般目标扫描资格 passive_acquire_gate.json 51/51。并非覆盖全部 1191 个开火案例。VERA20K 的 5 组引擎测试共 24/24 通过，见本机 runtime/ares/rules/variant-engine.log。使用 [CARRIER.md](CARRIER.md) 的相同测试程序、两个 require 和 Hills 资源。测试组含扩展对照。VERA 自己的扫描夹具跳过部分未构造状态，不能把 Python 覆盖数直接归给引擎。合成变体只在离线模型复算。

~~~powershell
& $sim --include-ignored 'sim::combat::fire_error::tests::' 'sim::world::techno_ai::target_scan::tests::' 'sim::mission::mega_mission::tests::' 'sim::combat::combat_weapon::tests::' 'sim::movement::turret::tests::' --test-threads=1
~~~
