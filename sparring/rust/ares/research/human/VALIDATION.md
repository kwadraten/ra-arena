# RA Arena · 玩家经验与可复验边界

承接[初始目录](README.md)。H01–H09 是专项复核，不计入原目录的 78 个编号。适用对象为《尤里的复仇》零售规则和 RA Arena 主机。中文资料中未明确标注资料片的攻略只用于提出假设。全部资料仅做链接和研究性归纳，原文、截图和视频版权归原作者，未取得再分发许可。没有把任何网页内容作为可执行策略导入。

**证据标志**。玩家说法只提供实验方向。配置值来自本地原版 INI，不能覆盖当前对局的地图和模式修订。源码核读只证明存在代码路径。模型只在列出的约束下成立。引擎测试指实际执行 VERA20K 模拟层的指定测试，覆盖范围见下表。没有对 Ares 的实战胜率或人类操作复现作结论。

## 玩家建议怎样被证伪

每项都需要保存玩家方国家、地图和规则哈希、初始资金、事件帧、指令受理情况及局末资产。使用等资金、同种子成对比较，正面分组和反例都必须保留。观察缺失时记录 unknown。方向相反的观测结果不允许从统计中剔除。

| ID 与公开证据 | 玩家说法与版本 | 正例、反例及判据 |
|---|---|---|
| H01 · [兰博电竞送矿](https://ra2.com/information/1239758723013574656)、[苏联玩家手册](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) | RA2 与 YR 玩家用“手牛”指手动采矿和送矿。可尝试自动选择近矿、富矿、提前卸矿与错峰返场。 | 关键生产即将断钱时比较等待满载与主动回款。若赶不上、矿场忙、载量不足或长期周转损失更大则拒绝。记录交矿到账帧、暂停帧、两轮净收入与被拒点击。 |
| H02 · [兰博电竞坦克操作](https://ra2.com/information/980308964988170240)、[CnCNet 分队争论](https://forums.cncnet.org/topic/4344-as-soviets-how-do-you-defeat-a-few-battle-fortresses/) | RA2/YR 玩家依据队形和局势临时分队。 | 正例是同时存在两个能兑现的地图任务。若一侧失效、共享成员或主线损失超过收益则合流。检查执行者不重复、合流延时、双方净资产差。面对不会分心的程序要单列数据。 |
| H03 · [兰博电竞碉堡格挡](https://ra2.com/information/985756281000816640)、[CnCNet 单位控制](https://forums.cncnet.org/topic/4449-unit-control-in-battles) | RA2 玩家将地堡抗伤、自动选中辅助对象和几何格挡混称。 | 三组分别为无地堡、地堡位于两格点连线、等距偏置。再交叉固定对象与自由选择。统计游戏事件的原目标、实际承伤对象、地堡损失和保护对象损失。仅改变自动选中不能证明格挡。 |
| H04 · [盟军停电经验](https://www.uc129.com/zhanshu/1.006/29924.html)、[苏联与盟军发展讨论](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/) | 断电影响发展，但损失不必然等于全部停电帧。 | 测电力不足与刚好够用、队列已付款与没有开工、停电前后资金充足与短缺，检查实际交付帧和供电恢复，不能把本来就在等钱的时间重复计损。 |
| H05 · [编队与节奏](https://xcxzq.com/ra2tool/blog/red-alert-2-micro-waypoints)、[CnCNet 的控制讨论](https://forums.cncnet.org/topic/4449-unit-control-in-battles) | 玩家拉扯与“卡攻速”可先解释为利用游戏冷却空窗。未找到可靠证据表明反复发令能缩短原生冷却。 | 固定双方单位、星级和位置，对比单次持续指令、每步重发、空窗位移后恢复。检查有效事件帧间隔、丢失周期和位移。如果只改善位置，应标为位置收益。 |
| H06 · [抢矿与开图](https://forums.cncnet.org/topic/8992-give-a-tip-to-a-new-player-on-cncnet/)、[中立经济说明](https://game.xiaomi.com/viewpoint/1127866428_1599469275481_16) | 控图可能带来收入和更早的信息。 | 将油井、矿区、通行与探索分别计分。短持有、不可达、离场后被反占为负例。信息按改变计划的实际时间差记，已知静态地图不得重复记发现收益。 |
| H07 · [工程师运送与占领](https://www.gamersky.com/handbook/200803/99732.shtml)、[油井资料](https://cncnz.com/games/red-alert-2/tech-buildings/) | 工程师抢中立油井和夺取已占油井的经济结果不同。 | 首占、反占、运送中断三组，观察旧所有者类别、工程师消耗、首次到账与后续实际到账数。原版网站的“每秒”描述不能直接换算成评测帧。 |
| H08 · [红警之家尤里攻略](https://www.uc129.com/zhanshu/yuri/5938.html)、[回收站争论](https://forums.cncnet.org/topic/10935-what-makes-yuri-overpowered/)、[1.001 补丁记录](https://cncnz.com/features/technical-support-help-guides/red-alert-2-yuris-revenge-patch-version-1001/) | “车辆全额、步兵减半”只当作经验近似。 | 比较已控对象保留、回收、途中失控、带乘员四组。计入回款时点、控制名额、原主损失与替代用途。未回收不得按到账计，禁用的单位不产生候选。 |
| H09 · [间谍专题](https://www.bilibili.com/opus/365703185223563254)、[Steam 玩家对偷钱额度的疑问](https://steamcommunity.com/app/2229850/discussions/0/508454775456618214/) | 玩家感到偷钱少可能是对方可用余额变化。 | 固定地图与建筑，按进入时余额、派出时余额、途中支出分层，核对敌我双方现金流水。零余额、无效目标和任务中断必须保留。资金、停电与偷星分别归因。 |

## 能独立计算的部分

以下均以没有额外倍率、运输费和其他支出的名义值演示。以实际生产价格和实际余额重算。脚本没有把访问不到的对方资金写入普通席位。

- **H01 自动手牛**。CMIN、HARV 的 Storage 分别为 20、40，Riparius、Cruentus 单位 Value 分别为 25、50。合成样例假设每单位可立即兑现 25。距资金截止还有 24 帧、缺口 150 时，6 单位恰好赶到可填平，5 单位或第 25 帧才到账均不能。未验证真实卸货分段、精炼倍率和多车争用下的最优解。[矿场对接测试](../../../../../third_party/vera20k/src/sim/world/refinery_dock_cycle_tests.rs)和[主机 Enter 条件](../../../../../engines/vera/host/src/actions.rs)表明返场应先核对空闲与本步动作资格。
- **H02 动态多线**。对比同一时间窗的增量价值，严格要求两条额外任务的去重收益和大于主线损失加调度成本。合成样例中 300 + 200 大于 350 + 50，300 + 100 仅持平。这个门槛能拒绝无收益分队，不能预测真实的收益输入。建议加入连续两次确认的改派门槛，再单测紧急中断。
- **H03 地堡**。GAPILL 和 NALASR 均为 Cost 500、Strength 400、Power 0，折算满价为每 HP 1.25。若新建后整座损失且无其他未来用途，至少要保住等值 500 的资产才打平。若已建成，只计增量损耗或实际修理费，二者不能累加。NABNKR 的驻军测试不能当作前两者的格挡测试。
- **H04 电力**。按[电力比值](../../../../../third_party/vera20k/src/sim/power_system.rs)和[生产速度](../../../../../third_party/vera20k/src/sim/production/factory.rs)计算名义速度。供需比为 0、0.5、0.75、0.99、1 时，分别为 0.5、0.5、0.75、0.8、1。零耗电按满速。原版 SpyPowerBlackout 为 1000 帧。精确生产还含分步计时与舍入，不能用比例替代整个队列。
- **H05 游戏节奏**。对 MTNK、HTNK，配置基础 ROF 为 60、65。仅在从帧零起算、每 16 帧才重新作决定、无额外修正的采样模型中，首次可见冷却完成帧分别为 64、80。[引擎冷却计算](../../../../../third_party/vera20k/src/sim/combat/world_fire.rs)与 Bot 采样不同，持续命令允许引擎在中间帧自行行动。没有证据支持写死重发节奏。
- **H06–07 工程师**。三阵营工程师均花费 500。CAOILD 在原所有者是被动方时给 1000，扣掉工程师首占净增 500，直接从玩家手里反占初始净额为 −500。每笔 20，反占后需实际收到 25 笔才回本。[原版资金逻辑](../../../../../third_party/vera20k/src/sim/credit_income.rs)在计时器剩余 1 帧时结算，配置延迟 100 对应连续正常更新时重置后每 99 帧一次。反占沿用原计时相位，不能断言固定回本帧。中断或禁用还可能漏收。
- **H08 尤里**。[回收记账](../../../../../third_party/vera20k/src/sim/building_entry.rs)调用[退款规则](../../../../../third_party/vera20k/src/sim/production/production_sell.rs)。中性倍率下非零 Soylent 优先于统一退款比例。HTNK、MTNK、SPY、ENGINEER 各为 900、700、500、250。若专门新增 YURI 和 YAGRND，名义投入 800 + 600，先后回收两辆 HTNK 后净现金依次为 −500、+400。仍持有设施和人员，净现金不能等同净资产。**RA Arena 主机[强制开启禁止回收 BRUTE](../../../../../engines/vera/host/src/launch.rs)**，[Recycle 入口](../../../../../engines/vera/host/src/actions.rs)还检查两层乘员，故目录 Y09 的玩家组合在当前主机不能照搬。
- **H09 间谍**。按[渗透分支](../../../../../third_party/vera20k/src/sim/spy_infiltration.rs)选中现金效果后，非负余额 B 下转移额 T = floor(B / 2)。SPY 价格 1000，成功且无额外成本时己方现金净额为 T − 1000，双方现金差改善为 2T − 1000。余额 1999、2000、2001、2002 各对应己方净额 −1、0、0、1。风险调整时用成功概率乘成功时的条件期望转移额，再扣全程预期成本。令成功率为一半、成功余额固定 4000，恰好收支平衡。仅凭对方开局资金不足以判断当前回报。

## 可重复检查

在 RA Arena 根目录运行。默认仅运行八组小型合成测试，显式传入文件后再校验这批固定参考值。只读，Python 3.11+，无外部依赖。它只读少数字段，不处理规则合并，重复冲突或缺字段会拒绝。

```powershell
python -B sparring/rust/ares/research/human/check_hypotheses.py
python -B sparring/rust/ares/research/human/check_hypotheses.py --rules ini/rulesmd.ini --oracle third_party/vera20k/tools/spy_infiltration_oracle.json
```

本机八组合成测试通过，原版 INI 参考值通过。在 77 条原生渗透参考记录中，按名称为现金分支、比例等于 0.5 且余额非负筛出 9 行，逐条核对双方资金变化一致。其余 68 行不适用此窄模型。INI SHA-256 为 `3d341ef8a13a4b5ab24af2eef48ac94931ac2bb87d950fe3330a07e2d25672ef`。

## 已执行的模拟层测试及限制

用本机现有**旧版** VERA20K 模拟测试程序，SHA-256 为 `70e218124d7d987145c10f255ee90c0e72a590006c4e8f8a3a220ac9fa9ec118`。无法由该产物确认源码提交，不能代表当前主机。下列复验需指定本机可信且来源已核实的测试可执行程序、正版资源与所需测试夹具。在独立 PowerShell 会话运行。若本机没有旧包，改用已构建的当前测试程序并另记版本。缺失时报告跳过，不能把未设置 RA2_DIR 的提前返回当作通过。

```powershell
$sim = 'runtime/vera-upgrade/integration/target/fast/deps/vera20k_sim-45927c01012a7dae.exe'
Get-FileHash $sim
$env:RA2_DIR = (Resolve-Path runtime/yr).Path
$env:VERA20K_REQUIRE_RETAIL_ASSETS = '1'
$env:VERA20K_REQUIRE_RETAIL_INI = '1'
& $sim --include-ignored --nocapture --test-threads 2 refinery_dock_cycle_tests spy_infiltration_tests stock_spy_blackout_preserves a_retail_battle_bunker_admits retail_planned_capture_consumes gsi_08_05_rearm_frames_match charged_super_held_by_low_power low_power_speed_floor_and_overrides captured_building_sale_matches_original_tail ra2_cloning_vat_refuses_a_vehicle cash_uses_shared_powered
& $sim --include-ignored --nocapture --test-threads 2 time_to_build_matches_the_native_oracle a_teleport_unit_retarget_releases_or_rearms_its_prior_marked
```

第一组 25 项中 22 项通过，第二组 2 项均通过。通过项覆盖空闲与忙碌矿场接入差异、售出或失去矿场时的状态变化、工程师占领后消耗、间谍原生参考对照、后续单位星级、充能完成但缺电、原版生产和冷却参考向量等。没有验证完整手牛策略收益、地堡格挡、重置冷却、动态多线决策或整局获胜。回收夹具只验证了可进入性等局部行为，未实跑上文的两车收益。

| 未通过的测试 | 已观察到的问题 | 结论 |
|---|---|---|
| retail_rules_name_the_spy_and_what_it_enters | 旧包默认需要 Hills.mmx，本机资源缺少该地图 | 夹具阻塞 |
| retail_ore_deposit_funds_the_retained_cash_stalled_build | 旧包要求 third_party/vera20k/ini/rulesmd.ini，仓库根的 ini 不会自动替代 | 夹具阻塞 |
| stock_spy_blackout_preserves_paid_building_timers_through_recovery | 单独重跑仍在 spy_infiltration_retail_tests.rs 第 199 行断言失败，恢复时旧生产计时器剩余帧未满足大于零 | 旧版兼容性疑点，尚不能推断当前引擎有缺陷，也不能由此宣称恢复完全正常 |

以上证据仅适用于所列程序与夹具。若后续更新源码或实测结果，保留版本和条件，优先用当前版本重新验证。
