# 换家、存活与多人胜负

[离线模型](survival.py) 只读本机原版文件与已公布的引擎参考样本。适用于普通对战，防守模式、脚本任务、超时裁定和非标准计分应单独判断。在 RA Arena 仓库根目录复跑。

```powershell
python -B sparring/rust/ares/research/rules/survival.py
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_survival.py
```

## 先问本席是否存活

[判败入口](../../../../../third_party/vera20k/src/sim/world/house_defeat.rs#L685)按房屋顺序检查非战役、帧零以后、尚未败北且非 MultiplayPassive 的席位。失败后会清除其残余资产并记录败北。控制、旧归属和清算顺序各有例外。双方在同一观测步失去基地，不能直接推断同归于尽。

[原版计数](../../../../../third_party/vera20k/src/sim/house_tracking.rs#L1117)分两支。以房间公开 shortGame 为准。host 在[未显式配置时](../../../../../engines/vera/host/src/launch.rs#L200)取 cfg.full()，不能一律当短局。

* 短局存活要求跟踪建筑数 B > 0，或按类型跟踪的 General.BaseUnit 前三项之和 > 0。原版为 AMCV、SMCV、PCV，均不要求与本国一致。建筑计数排除 Insignificant、DontScore、占地 1×1 的可收起建筑，以及能收成 ResourceGatherer 车辆的建筑。后两类计为车辆，但建筑本体不因此变成基地车。[跟踪时点](../../../../../third_party/vera20k/src/sim/house_tracking.rs#L5)是对象构造、析构、移交时刻，与出现在视野中的时间不完全一致。
* 长局存活要求 B + 活跃车辆总数 + 活跃步兵总数 + 活跃飞行器总数 + 活跃的 AI.BuildRefinery 第三项数量 **不等于零**。原版第三项为 YAREFN。活跃计数随入场、离场与转手更新。Nominal 标记的幸存技术员可能未加而离场时又扣除，车辆 DontScore 的加入与移除也不完全对称。负数和正负抵消均有反例，不可简单按眼前对象数重建。离线模型复现有符号 32 位求和。
* 引擎扩展 Ares 的 [ares_form](../../../../../third_party/vera20k/src/rules/ruleset/lookup.rs#L1538) 与本陪练同名但相互独立。仅当规则按这一扩展方式加载时，先检查 KeepAlive 总计非零，短局遍历整张 BaseUnit 表、任一非零即保留。长局要求某类活动总计非零且确有本方对象在场或为寄生例外。不要用单独的 Ares 键或陪练名称断言加载方式。

## 原版实物与观测

单层 rulesmd.ini 和 artmd.ini 的 SHA-256 前缀分别为 3d341ef8a13a、e1f037839431。402 个去重建筑登记中 398 个有配置，61 个通过普通短局建筑门。该数是类型筛选，包含任务对象，不表示人类或程序可建造这 61 种。

| 对象 | 普通短局 | 适用边界 |
|---|---|---|
| GACNST、NACNST、YACNST | 计建筑 | 图像占地均为 4×4，可收起不等于 1×1 |
| YAREFN | 不计建筑 | 2×2，但收成 SMIN 且其 ResourceGatherer=yes。长局在场时可计入第三矿厂 |
| SMIN | 不计基地车 | 长局作为活跃车辆判断 |
| NABNKR、NATBNK、YAGGUN、YAPSYT、普通兵营、重工和船厂 | 计建筑 | 驻军数、供电或能否开火不改变这个静态门 |
| CAOILD、CAAIRP、CAHOSP、CATHOSP、CAMACH、CAOUTP、CASLAB、CAPOWR | 不计 | 均 Insignificant=yes。油井收入不代表短局保命 |
| CAEAST01 | 计建筑 | Capturable=true 且 Insignificant=no。实际能否接管另查当前命令 |
| CAEAST02、CAMEX01、CAPARS01 | 本方拥有时可计 | 不从类型名推断能够占领 |
| CANEWY01、GAWALL、NAWALL | 不计 | 驻军或防御功能不会改变建筑类型计分 |

Rust 的 Stats::counts_as_building 用于普通短局计数筛选，Book::base_unit 只检查前三个名单槽。没有 art 时不能把占地兜底值 1×1 当作实证，未确认尺寸的改版可收起建筑仍可能高估存活。BaseUnit 名单只判断类型，未检查具体对象是否已构造、被没收或已析构。无规则时三个原版名称仅供保守兜底。

[公开名单](../../../../../engines/vera/host/src/view.rs#L278)仅在玩家名单扩展开启时给出非被动席位的 alive 或 defeated。不可把敌方视野消失、同型建筑残骸、地图无迷雾、最后一次攻击提交，或只看到敌方一座厂，转成敌方确已清零。己方也要给正在进入队列、收车或变更归属的对象留不确定窗口。跨步策略宜先检查名单，再分别记录已知可存活对象、可疑未确认对象和明确的死亡信号。

## 卖掉或收起最后一座基地

1. 先按出售后仍被本席跟踪的对象估算下限。普通短局只剩部队、油田、YAREFN 或可能赠兵时，出售最后计分建筑可能立即出局。长局普通步兵成功入场后可延续，赠兵未落地、技术员或未知是否计数的对象均不应预支。退款、出兵尝试、工业与重造前置见[出售模型](YARD.md)。按正常前置，盟苏需相应车厂和维修厂，尤里需车厂和回收厂，不能仅凭 1500 退款假设能重造 3000 的基地车。
2. [收车](../../../../../third_party/vera20k/src/sim/world/world_spawn.rs#L4715)需有效目标车型、建筑未建造或拆除，基地另查房间允许重展、授权和未遭心控。Arena 还要开放对应动作，不能从移动目的地或收车命令推断实际部署。顺利收车时改由基地车保短局，再展开后由新基地接续。出售和收车的会计效果不同。
3. [零售水面拒放反例](../../../../../third_party/vera20k/src/sim/world/failed_yard_repack_tests.rs#L195)在合成地图上使用真实规则，收车失败只退一次 1500，原版保留一个跟踪中的构造对象，可保短局但长局活动计数为空。NPatch 或 FixOriginalBugs 的[配对测试](../../../../../third_party/vera20k/src/sim/world/failed_undeploy_defeat_tests.rs#L117)会清理该对象。这个反例说明可见信息的限制，不能把异常状态作为可依赖的策略。
4. 进入换家分支时，对比本席保底对象最早丢失、增援到达和敌人可见资产被清除的时间区间。若另有敌方或联盟未决，击败一个对手仍需为余下席位保留产能与行动力。地图实战收益另测。

## 引擎胜负和 RA Arena 裁定

[引擎决定](../../../../../third_party/vera20k/src/sim/world/house_defeat.rs#L1050)会排除被动与已败席位，检查每一对存活者是否彼此双向结盟。单向边、甲乙同盟且乙丙同盟都不能保证结束。普通有人参与的局面可能在所有人类失去席位后结束，纯 AI 观察局则可继续。合作模式有独立共享胜利路径。

[普通 host](../../../../../engines/vera/host/src/lib.rs#L704)的提前消灭条件按 is_defeated 过滤。至少一席已被淘汰后，若只剩一席或存活者全属同一非空 team，可以提前结束。多个无 team 的存活者不能当成一队。最终得分再排除 has_lost 或已败席位，若只剩明确一方则判给该方存活席位，否则参考引擎 has_won，全部被判赢或无胜者时为空。结束状态的空胜者表和超时不同。该模型不覆盖独立防守裁定、无验证目标、强制退赛或平台附加计分。

## 验证分层

* Python 独立回放仓库的 house_defeat_gate 21 例、ares_house_survival 19 例、house_tracking 建筑增减 12 例，52/52 匹配。6 个合成测试覆盖误判、保底、计数极值、联盟和超时。联盟与 host 的结果由源代码和合成例核验，无额外多人实战声明。
* 本机模拟测试二进制 SHA-256 前缀 AC83274E4F81，开启两项原版资源强制要求，使用真实规则和所需资产。43/43 通过，含 4 项同期自毁检验。这里报告已有测试二进制的结果，不宣称新赛局裁判版本号。可用已准备相同资源的模拟测试程序按以下过滤器复查。

```powershell
$env:VERA20K_REQUIRE_RETAIL_INI = "1"
$env:VERA20K_REQUIRE_RETAIL_ASSETS = "1"
& $sim --include-ignored 'sim::house_tracking::' 'sim::world::tests::house_outcomes_tests::' 'failed_undeploy_defeat_tests::' 'failed_yard_repack_tests::' 'sim::world::house_defeat::tests::' 'sim::world::suicide_fire_tests::' --test-threads=1
```
