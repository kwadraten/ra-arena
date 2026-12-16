# 冷酷 AI 与选手的差异

如下命令在仓库根目录运行。没有两份本机 Ares 对局时省略路径，只重算默认参数。分析仅扫描己方 config.json 和 diagnostics 中每 256 帧的 own、visible 字段。

~~~powershell
python -B sparring/rust/ares/research/rules/native_ai.py runs/ares-market-b runs/ares-skills-a
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_native_ai.py
~~~

## 先分清对手

[RA Arena 启动](../../../../../engines/vera/host/src/launch.rs#L194)将原生对手设为 previous_vera_slots。[加载](../../../../../third_party/vera20k/src/sim/scenario_bootstrap/launch_houses.rs#L1169)先应用 VERA 覆盖，再 keep_team_ai。默认 native-brutal 使用团队 AI。不要套用 Commander 的 30 帧观察、集结和撤退阈值。也要区别关掉 VeraAI 的原版电脑，它保留配置自己的 TeamDelays 等。人类席按 Normal，Hard 读第 0 行 [Easy]。

默认原版 Battle、两席、无初始额外单位、初始余额 10000。下表从 rulesmd.ini 和 [VERA 内置覆盖](../../../../../third_party/vera20k/src/rules/vera_ai.ini) 计算，非读取实局敌方经济。

|项|选手|冷酷|中等|简单|
|---|---:|---:|---:|---:|
|起始余额|10000|50000|10000|10000|
|基础矿款的名义倍数|1|2|1.5|1|
|普通 MTNK 轮末计时范围|60–62|48–50|60–62|72–74|
|1 号席首轮组队检查|自行决策|1075|1675|3175|
|后续基础间隔|自行决策|900|1500|3000|
|盟军防御计划量|自行决策|30|22|6|
|额外重工规划上限含首座|自行决策|3|1|1|
|守备步兵自动部署等待|自行决策|5|15|60|

开局补款取额外单位结余已入账的可用余额，另加 MultiplayerAICM 百分比。虚拟净化器数量乘 PurifierBonus，实际各批有取整。普通玩家卖回基础为一半，旧团队 AI 退款基准为全价，不保证受损、特殊对象也全价。[原生启动测试](../../../../../third_party/vera20k/src/sim/scenario_vera_ai_retail_tests.rs#L156)明确对照 Previous、Original、Commander 和人类。Commander 只取一个虚拟净化器且遵循玩家起始和退款规则。

House 存储 Armor=1.2、BuildTime=.8，并不证明减伤或工时按其变化。检查 [生产输入](../../../../../third_party/vera20k/src/sim/production/factory.rs#L810) 只找到按国家分类和物件乘数等计算，未发现上述标量接入。普通射击可核对 [house_rof](../../../../../third_party/vera20k/src/sim/combat/world_fire.rs#L2115)。AI 按建筑维护队列，选手原版由房屋所属方按类别排队。冷酷可用资金至少 5000、已有重工计划均落实且建造门满足时考虑加厂，缺场地会后移。[重工规划](../../../../../third_party/vera20k/src/sim/ai_base_building.rs#L1027)和 [逐厂执行](../../../../../third_party/vera20k/src/sim/production/factory_ai.rs)都不能证明始终满产。

## 目标与防御节奏

* [战略检查](../../../../../third_party/vera20k/src/sim/house_strategy.rs)在首轮后每 106–112 帧检查一次。冷酷的选敌等待为 30 帧，还要基地中心等条件。YR 初次候选距离计算重复读本方中心，不能设定必选最近席。1 对 1 正常局只有一个竞争者。实际编队还受 [AITrigger 与团队上限](../../../../../third_party/vera20k/src/sim/team_script_vm/ai_team_creation.rs#L128) 影响，时间到仅表示能检查。组队时点不能当进攻时点。
* [受击支援](../../../../../third_party/vera20k/src/sim/combat/base_defense_response.rs#L300)有六个候选槽，按威胁预算决定派遣。累计严格超过预算才给此次攻击者设 225 帧冷却，其他攻击者仍可能触发迎击。防御队强制区域守卫，其他候选抽 0–65 为救援，66–99 为区域守卫。不能据此假设全基地停防 225 帧。
* [计划补建限制](../../../../../third_party/vera20k/src/sim/ai_base_building.rs#L2440)只在相应重规划路径生效。最近建筑受击后 400 帧内，部分普通建筑暂不补建，正发电、主武器建筑、合适邻格的墙和资源特例另判。不等于暂停所有订单或禁止建造防御。
* 公开信号可用于切换计划。看到多重工或其出口连续出车，优先估算产能差。只有确认某方向防守者离位才调第二队，沿路再确认。只看到矿场受扰不足以判定冷酷经济崩溃。新增防御出现时重估可达路线和撤离成本。

## 己方实测与边界

两版 Ares、四个己方国家索引、双方换位共 16 局，均为 PCOFDUNE、种子 42、对手国家索引 0。GAPILL 均可见，首见中位 3840，最早 2816。NASAM 16 局首见中位 7936，最早 4608。ATESLA 仅 13 局，首见中位 13312，最早 12288。可同时看到 1、2、3 座 GAWEAP 的单局峰值分别 5、8、3 局。MTNK 首见中位 8704。预先列明的九类机动力量在本方初始基地切比雪夫 12 格内首次出现于 7424、8192、11264 帧，分别 4、10、2 局。侦察和战斗改变可见性。首见只表示至迟这时存在，对手可能早已建成。相同种子不支持总体频率推断。

复用 [CARRIER.md](CARRIER.md) 的双 REQUIRE 条件，runtime/ares/rules/native-engine-retail.log 中 44/45 通过。唯一失败 legacy_brutal_save_keeps_its_ore_bonus_and_finishes_its_factory_order 在 [存档迁移](../../../../../third_party/vera20k/src/sim/snapshot/migration.rs#L2715) 检查目标布局时即报 UnsupportedTarget(3380649589)，未运行旧档恢复支付逻辑。不能推断旧档兼容性，当前新局 Previous 的专项断言通过。

~~~powershell
& $sim --include-ignored scenario_vera_ai_retail_tests a_vera_ai_house 'sim::combat::base_defense_response::' post_map_ai_hate_delays set_difficulty_matches_the_original 'sim::production::factory_ai::tests::' --test-threads=1
~~~

## 版本边界

本页及 [PRODUCTION.md](PRODUCTION.md)、[GARRISON.md](GARRISON.md) 所列旧 sim 结果均由升级 main 之前的 vera20k_sim-89494a70a5d320b7.exe 取得，SHA-256 为 AC83274E4F8189E50E8D03690D10AC2C57F67464A2C594EB315BC847BCC72DD2。旧诊断的两批 16 局同样不计作新裁判实测。原生样本来自仓库的独立预言机，验证的是列明的局部数值，不证明任一新版裁判的端到端结果。

当前源码 HEAD、main 和 origin/main 的版本标识为 02864e88294c3370fb0de7aeb602d8118ed30168。新版 .NET 和 host 输出分别位于 runtime/ares/judge-main 与 runtime/ares/judge-rust/release，升级前日志只供原版本回归。

## main 02864e882 本席复查

运行 python -B sparring/rust/ares/research/rules/native_ai.py runs/ares-main-visible-a。4 局 PCOFDUNE.MAP 同图、同种子 42，YR Battle 开启超武和基地重展，no-shroud。冷酷盟军 AMCV 首见 0，GACNST 256，GAPOWR 768，GAPILE 1024，E1 1280，GGI 1792，GAREFN 和 CMIN 2304，GAWEAP 4352–4608。四局均见同时三重工。GAPILL 首见 2560–3072，MTNK 6144–8960。所选九类机动对象距我方出生点切比雪夫距离 ≤12 的首见帧为 7936、8704、7936、8192。抽样间隔 256 帧，以上是可见时刻，不是生产或首次攻击时刻。同种子缺乏独立性，也不能将这组时限视为黑幕局的无条件安全窗口。
