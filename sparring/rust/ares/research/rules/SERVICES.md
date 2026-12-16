# P2 资产时间、机动和经济服务

人类线索见 [战术来源](../human/PURCHASE.md)，运行方式见 [P1、P2 复现](TECHNIQUES.md)。所有数值为本机原版静态和条件分支。P2 的 559 项 profiles 包括 6 个没有段定义的标记。服务入口只表明潜在效应，不能说明已经拥有、可建或能获利。P2 不改变 P0 的空比值。

|线索|规则与可量化条件|证据等级|
|---|---|---|
|[幽浮一架吸电，余下拆厂](https://www.reddit.com/r/redalert2/comments/1hqdv1p)|敌方建筑 Drainable=yes 才走吸取槽，已在吸取时不按首次选槽重复下令。原版正输出电厂被吸住时全家供电归零，已吸建筑不能卖。离格后在 binaryFrame % 16 == 2 复查所在格是否还是原目标，失配解除并要求重算。已转为盟友或对象消失也会中止。|可证。credit_income.rs、power_system.rs:1110、production/production_sell.rs:763。其他防空和行动仍需观察。|
|幽浮吸钱|除可吸外还须 ResourceDestination=yes。每个全局帧 %30==0 转移 min(可用余额,30)。示例第16帧已连接、第90帧离格，98复查，余额75可转走75。离格检查与扣款同帧时给顺序上下界。YAREFN 只有资源终点，缺少可吸；GAREFN、NAREFN 满足两项。|“所有矿厂都能吸钱”存在反例。供电和余额不可从敌方隐藏信息补入。|
|[充电兵支援磁暴塔](https://gamefaqs.gamespot.com/pc/914165-command-and-conquer-red-alert-2/faqs/14539)|普通满电且在线时 1 名有效充电者即可强化；断电时 2 人越过可工作门槛、3 人才强化。需有效命中留在建筑列表并经建筑更新，改变攻击目标后会清理。|可证。tesla_charging.rs 及零售断电测试。充电不改变全局供电。|
|[前置回收厂与缴获车](https://www.reddit.com/r/redalert2/comments/1hqdv1p)|YAGRND 单有 YACNST 不够，已有全套前置才进入下一步，仍需实际地点和入厂合法候选。真人倍率 1 时按 Soylent 优先，HTNK 900，LTNK 700，实际归回收厂持有人。只对已交付对象结算，不能再计完整临时控制价值。|有限条件。building_entry.rs 和 production/production_sell.rs。短路线是否比保留该单位更好取决于可用火力和失控概率。|
|[基因突变后回收狂兽人](https://www.reddit.com/r/redalert2/comments/1j2kse1)|原版 BRUTE 的 Soylent=250，但 RA Arena 默认禁用该途径。宿主根对象或两层载荷含 BRUTE 时阻止回收，退款也守卫。|明确反例。[host launch](../../../../../engines/vera/host/src/launch.rs#L284) 和 [载荷检查](../../../../../third_party/vera20k/src/sim/building_entry.rs#L233)。|
|[生化反应炉和复制中心](https://cncnz.com/games/yuris-revenge/yuris-structures/)|YAPOWR 满血时 150 + 每名已装入步兵 100，5 名上限 650，再按健康状态折算。已受控步兵能进入的用例不等于释放控制后继续供电。NACLON 以已成功额外交付且实际有用的复制品替代价计，不能按排队开始发放收益。|有限条件。power_system.rs:1034、capture_manager::tests::a_captive_sent_to_a_bio_reactor_does_not_hunt。控制者死亡后货舱和归属变化待实测。|
|[间谍偷科技或兵营](https://gamepedia.cursecdn.com/cnc_gamepedia_en/8/8e/Red_Alert_2_-_Yuri%27s_Revenge_-_English.pdf#page=14)|原版先看 Spyable，再按雷达、正供电、科技、重置超武、正 Storage、重工/兵营依次分流。YATECH 优先科技，GAPOWR 停电 1000；YAREFN 不能工程师直占，却可进入现金分支。假定已入厂，花费 1000 的 SPY 对 999/1000/1002 余额净差 −2/0/+2。科技和升星只在后续实际生产时有边际效果。|分支可证，执行有限条件。spy_infiltration.rs、[经济原生验证](ECONOMY.md)。|
|[工程师先下车再占领](https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/18220)|默认工程师 500。原版中立油井持续 1980 帧且不跳事件，共收 1400，扣工程师剩 900；从敌方接手不自动重发中立初款。抢价值 2000 重工且保持到期时双边资产差为 3500，若中途被夺回而没有已确认的额外产出，期末 −500。累计占用帧另报，不当现金。|条件算例。入厂手段、任务冲突和可用出兵位置见 [异国兵营](FORWARD_BARRACKS.md)。|
|[拉中、迁矿和手动回矿](https://ramboplay.com/post/1214017053916491776)|CMIN、HARV、SLAV 满普通矿为 500、1000、100，宝石翻倍。原版 YAREFN 的 SLAV 名额 5，再生参数 500。迁矿按两路径的已回款次数乘载量分别封顶于剩余价值，减新增资金、停工和风险。首次回款、周期、耗尽和途中打断需显式输入。|有限条件。部署、可通过性、进厂等不能从地图名推断。详见 [迁移](YARD.md)、[时钟](TIMING.md)。|
|[工业工厂与矿石精炼器](https://forums.cncnet.org/topic/7500-red-alert-2-laboratory/page/3)|NAINDP 自价 2500、耗电 200；普通 HTNK 按每单省 225 至少 12 单才覆盖。GAOREP 自价 2500、耗电 200；每车纯普通矿 CMIN 多 125，须 20 车。不同收入与折扣机制分开，未计电厂、新增生产等待、供电中断及实际可利用的产线。|有限条件。生产与资金的分段时钟见 [生产模型](PRODUCTION.md)。|
|[相邻建筑共用强制护盾](https://www.logomoniclearning.com/general-strategies/2021/5/5/build-order-bo)|按引擎三维 lepton 距离严格小于 1024。1023 可入，1024 不入。全局保护 500 帧，使用方停电 1000 帧。假设避免损失 800，停电放弃 300，则边界两侧净值 +500/−300。12 种注册超武另列 RechargeTime×900 帧和供电要求，不假定可用。|可证。superweapon/force_shield.rs、rules/superweapon_type.rs:949。实际目标损失、分散和共同覆盖权衡待实测。|

### 计价与外推

* 载具占用先记录车价 × 任务时间 / 评估窗，仅作资源暴露指标。现金等价增量用提前到达帧 × 每帧服务价值，减替代任务每帧价值 × 载具占用，再减相对步行多损失的乘客和载具。不能把车价、资产占用和机会成本同时扣三次。
* 辅助建筑和超武需比较有无该服务的匹配经济轨迹。若没有可弃用的生产订单，节省产线帧不自动等于现金。超武菜单、供电、充能、目标在范围内和实际效果均须公开证据。未把游戏声音、玩家视角或隐蔽余额转为程序输入。
* [军犬反侦察](https://www.logomoniclearning.com/general-strategies/2021/5/5/scouting-and-antiscout)、多兵种前中后排、幽浮配合、偷科技后突袭、BORIS 引导与空中转火等依赖时空和对手行为，均列待实测。仅凭同类单位相似，不能给 YDOG、YADOG、运兵船或地图特定开局授予已证实收益。

### 对照记录与复现条件

本机使用 [CARRIER 中记录的既有测试程序和资源](CARRIER.md)，SHA-256 AC83274E4F8189E50E8D03690D10AC2C57F67464A2C594EB315BC847BCC72DD2。其版本只代表该二进制。不能冒充实时主线、最新裁判或实战胜率。两项 REQUIRE 同时开启，预先具备真实原版 INI、Hills 和 Dustbowl 资产。首轮 DISK、TELE 零售及组合通过 14/14，另 3 个混乱用例缺 INI 未进入断言，随后纳入完整 P0 复跑。独立 Stop 版本分支测试 1/1。P0 完整组 60/60 通过。P1 最初 67/70，3 个要塞用例因缺 Dustbowl.mmx 未进入断言。使用本机 multi.mix 的 Dustbowl.map 原字节按夹具名称提供后 70/70 通过，文件 125001 字节，SHA-256 3146e0a1ec1f7cb65b8cde29f6ec8871856815ee293ce16f180bafcf7d675d23。用例中含合成、扩展与原生预言机，不将其汇总为等量原版实局。测试原始日志仅在 runtime 下。

```powershell
$sim=(Get-Item runtime/ares/engine-check/debug/deps/vera20k_sim-*.exe).FullName
$env:VERA20K_REQUIRE_RETAIL_INI='1'
$env:VERA20K_REQUIRE_RETAIL_ASSETS='1'
$env:RA2_DIR=(Resolve-Path runtime/ares/rules/carrier-hills).Path
& $sim --include-ignored 'sim::scenario_tests::locomotor_lift_tests::retail_' 'sim::credit_income::tests::' 'fix_original_bugs_stop_releases_the_held_tank' --test-threads=1
& $sim --include-ignored 'retail_berserk_gi_' 'sim::tesla_charging::tests::' 'sim::capture_manager::tests::' 'sim::combat::parasite::tests::' 'sim::world::squid_grapple_tests::' 'bio_reactor' 'sim::locomotor_lift::native_tests::' --test-threads=1
& $sim --include-ignored 'sim::combat::gattling::tests::' 'sim::combat::shrapnel_chain_tests::' 'sim::combat::combat_tests::shrapnel_tests::' 'sim::temporal::tests::' 'sim::radiation::tests::' 'sim::spawn_manager::tests::' 'sim::superweapon::force_shield::tests::' 'sim::building_entry::grinder_tests::' 'sim::scenario_tests::combat::open_topped_fire_tests::retail_battle_fortress_' --test-threads=1
```
