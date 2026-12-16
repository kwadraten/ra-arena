# RA Arena · Ares 赛后分段复核与玩家策略对照

## 使用

从仓库根运行。只读已完成的 league 输出，不启动对局，不查回放、裁判内部状态、其他 bot 诊断或源码，不产生配置。不要让正式决策读取本工具的输出。

```powershell
$research = "sparring/rust/ares/research/human"
python -B "$research/review.py" runs/ares-calibrate-a
python -B "$research/review.py" runs/ares-forecast-a
python -B "$research/review.py" runs/ares-entrants-main-a
python -B -m unittest discover -s $research -p "test_review.py"
```

每个编号子目录仅读取 summary.json 的结果、帧数、地图、席位、国家和种子，以及 Ares 自己的 ares.tsv 和 ares.jsonl。无效局只计数。标准输出每局一条 JSON，末行给各结果数。非零退出时整批无效。支持每步 16 帧、首帧为 0 的完整数据，最多 65536 行，每行 1 MiB、每个诊断文件 256 MiB。缺帧、记录不齐、终局差超过一拍、余额自相矛盾均报错。不要将实局文件、分析结果或日志加到 Git。

| 输出 | 语义与不能推断的内容 |
| --- | --- |
| openings、first_target、last_attack | 开局前 5500 帧内各类型首次 produce，另含全局三种攻击超武。first_target 为战斗诊断首次提交 attack 指向指定型号，last_attack 只统计 TSV 里 attack- 形式。都不能证明造成伤害或击杀。 |
| stock_changes、peak_factories | 按帧给己方数量净变动。净减少时附该帧余额、队列进度和存量。收车、出售、失去控制、乘车、转换部署形态与被摧毁都可能改变数量。采矿代理量合并 HARV、CMIN、SMIN、YAREFN，不等于实际在采数量。基础坦克只计 HTNK、MTNK、LTNK。 |
| siege_order_windows | 指向 SREF、V3、ZEP 的 attack 间隔超过 256 帧才开新段。多段可能仍是同一目标，段数绝不能当作敌军波数。 |
| factory_low_hp_samples、factory_low_hp_windows、factory_wrench_orders | 仅有 ledger 时，按至少一座重工血量显示值 ≤80% 的采样计数，gt30 等为现金严格大于阈值的次数，缺键为 0。无 ledger 输出 null。repair 请求单独统计，缺少合法候选、已在修理等情况不能单凭余额判定。 |
| lab_yard_samples、lab_cash_ge_2000、lab_cash_peak、timer_peak | 同时有任意院和实验室的采样、其中余额 ≥2000 的采样及峰值。不保证同阵营、电力或科技合法。timer_peak 只统计本方视图可解析的敌方公开计时器，0 不能证明对方没有超武。 |
| check_search | 曾有可见敌人，连续至少 32 拍没有可见敌人，取末尾至多 150 拍，march 与 attack_march 合计 ≥64 且最高四个终点占 ≥75%。只标记重复目的地，无法观察移动是否执行、是否卡住、是否需要回防。保留不同终点数以识别分散搜索。 |

## 如何根据证据改决策

下列均为可证伪的实验提案，不按地图坐标、时间或对手身份硬编码。每项应独立配对切换，保持地图、经济、席位、种子、视野和行动预算一致，在未参与调参的场次验证。实局时序由上述命令现场生成，本文只定义对照方法。

1. **重工受击和续修。** 在 stock_changes 找第一次重工下降，向前看最近的低血量窗口、现金和造车进度。若持续低于旧的 300 门槛，改试按实际每步维修费预留 2～4 次，紧急期再留 30～60 现金。原版重工 Strength 1000、Cost 2000、RepairStep 8、RepairPercent 15%，每步约 2 元，RepairRate 对应 14 帧。仅见合法扳手操作才请求，不重复切换。修理先于新开非紧急队列。若下一轮仍有现金却不回血，记录候选缺失、忙碌和重发间隔，避免直接归因于资金。比较重工失联时长、血量回升、坦克完工、矿车净损及胜负。
2. **连续骚扰。** 若存量仍有两矿两油却先失重工，比较首重工背向主入口、保持出车通路的布局与旧布局。观察到远射单位接近后，将两辆可接敌主力留在重工与矿区之间，以视野、射程和可达性决定拦截。对方离开 6～9 拍且己方伤势稳定再释放。若 ZEP 已进入观察范围，地面主力不能替代对空单位，以电力、实际防空覆盖和移动防空补位为先。反例为只看到远方单位、家中无压力，此时不召回全军。
3. **重工和超武的支付顺序。** 先试验重工存活、补车与矿源回款。重工生产拥挤且现金流能支撑两线才考虑第二座，避免把重工已消失误认成扩产。原版 GAWEAT、NAMISL、YAPPET 均要求匹配的实验室和建造厂、TechLevel 10、5000 费用、200 电力。GACSPH、NAIRON、YAGNTC 费用 2500，同样消耗 200 电力。确认对局开启且有合法生产请求，按规则估计建造期和随后充能期间的生存、净收入及同时排队的支出。比较启动时要求全额现金与滚动预算两种方式。没有公开倒计时、建造、落地和生效证据时，不能判定超武胜负差。
4. **残局复搜。** check_search 命中后，若旧目标区域已复查、未发现敌人、家中无可见威胁，降低该区域优先级。分配少量不同侦察者分别复查未覆盖矿区、角落、扩张路径、可达水域，维持主力集结。每组保留目的地、可达性和上次进展，连续无进展换路。重新见敌立刻退出。用再次接敌帧、无效行军占比和超时率评估，不能只减少命令数量。

## 开局、箱子与混合科技

仅摘述公开玩家经验并保留出处，未获得转载许可，不收录原文、图片或视频。攻略和讨论可能混用 RA2、原版 YR、社区规则或自制图。案例可支持一项尝试，不代表普遍胜率。

| 编号及公开资料 | 玩家经验与可验证操作 | 失效条件与对照 |
| --- | --- | --- |
| R01 [原版 YR 对冷酷美国的中文玩家回答](https://zhidao.baidu.com/question/582194807.html?qbl=relate_question_6)、[对冷酷经济与耗尽矿源的实例](https://www.reddit.com/r/redalert2/comments/1s03fcn/how_to_beat_brutal_enemy/) | 前者谈伊拉克防空降与盟军混编推进，后者描述占多数矿点仍耗尽矿源，回帖建议贴矿布置并骚扰对方采矿。比较第一重工后先产矿车与先保主战车，同时记录每笔收入、可见剩余矿点和重工受压。 | 玩家推测 AI 资源特权不能直接代入引擎。实际有空降落区才安排对应防守，部署范围内有己军或回矿路线则放弃。多矿车缺少新矿时测试提前转场。 |
| R02 [CnCNet 苏军 YR 开局讨论](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/)、[XWIS 玩家指南](https://xwis.net/forums/index.php/topic/62084-yr-players-guide/) | 1v1 对照电、兵、矿、重工之后补矿车与先坦克两种路线。玩家提出安全局可先补 2～3 辆，短路径被压时先守。以敌首波可见兵力、地图瓶颈、彩矿回款和闲置生产帧切换。 | 只有目标能在援军抵达前拿下、失去重建能力的代价可接受时再评估卖院。多人可能遭第三方补刀，不能沿用单挑判断。 |
| R03 [XWIS 埃及之旅团队手册](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/)、[中文六人图资料](https://www.hongjing.cc/ra2-egypt-200.html) | 开局先确定队伍关系、坡口、共享矿区和路程。中路守侦察、预留支援通路，侧翼争有回款的矿区。社区韩国方案尝试贴近金字塔方向落矿、较早机场与黑鹰，拿标准先重工对比。 | 检查实际地图版本、禁令、是否组队、空军许可。六人图上的 1v1 不能假定有队友补位。手册涉及队友提示和社区房规，单人程序不虚构协作命令。 |
| R04 [XWIS 同图箱子经验](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/)、[CnCNet 玩家关于取箱后补箱的观察](https://forums.cncnet.org/topic/12504-a-trick-to-get-more-crates/)、[中文 IFV 图标辨析](https://www.hongjing.cc/ra2-ifv-crate-481.html) | 比较侦察者顺路立即取箱，和安全时等近处未升级主力 1～2 拍进入范围再取。视野内对手将先到、会干扰主线或可能共享升级时不等。IFV 载员切换、老兵星级、火力倍率分开记录。中文页面明确只给复核法。 | 不拿唯一矿车或工程师跨区追箱。没有当前可见 overlay 时不派人，移动命令和箱子消失都不能证明己方获奖。对照双方已知星级、余额与可见新单位，单列不可判定。 |
| R05 [三阵营建筑并存的自制图案例](https://www.reddit.com/r/redalert2/comments/1w0q3nz/ideas_for_things_to_do_with_all_the_construction/)、[工程师条目](https://cnc.fandom.com/wiki/Engineer_%28Red_Alert_2%29) | 玩家在预置三院的自制图讨论异阵营组合，包括让盟军载具和外方步兵配合。取到异阵营院、厂或基地车时重新枚举可生产候选，先选能补当前短板的廉价单位，再核算完整第二科技链。 | 自制图不能证明零售图稳定获得三院。不能凭捕获一个兵营推断全科技，也不能把多厂视作多个独立队列。对照当前合法菜单、实际落地型号、资金及捕获建筑丢失后菜单收缩。 |

## 本地证据与复核

- 公开协议见 docs/bot-api.md 的 terrain.overlay。原版 rulesmd.ini 的 CrateRules.CrateRadius 为 3，Powerups 给各效果权重。权重不是每局固定命中率。核对本局覆盖、箱子开关、地形与已获升级，避免把任务奖励套到多人。
- third_party/vera20k/src/sim/crates/effects.rs 的 ground_members_in_radius 按原生距离严格小于半径筛选地面成员，apply_veteran_crate 对可训练目标没有阵营过滤。靠近的敌人也可能升级。倍率叠加还受模式限制。粗格恰好 3 格不保证受益。
- 同目录 pickup.rs 的 mcv_preempt 在采用多人箱子分支、原版非 Phobos 条件下检查建筑跟踪数为 0、可用资金严格大于 1500、首个兼容基地车型的跟踪数为 0、允许基地。仍须通过后续适用性与落点检查。仅失去建造厂不能套用这一优先替换，也不能据此预测一般箱子的内容。
- sim/production/can_build.rs 分开处理技术先决条件与工厂类型匹配。占领异阵营生产建筑可能打开部分生产能力，但 RequiredHouses、前置、主要工厂、数量上限等仍要复查。下面的回归验证拾取效果与接管厂房的部分路径，未覆盖所有跨阵营组合或箱子时机带来的胜率变化。

在有独立 VERA20K 测试程序和零售资源时可选运行。传入现有测试二进制与素材目录，勿把路径或资产写入 Ares 运行时。确认确有 11 项执行、无跳过，构建过旧时须另行更新外部测试程序。

```powershell
$env:RA2_DIR = (Resolve-Path $retailDirectory).Path
$env:VERA20K_REQUIRE_RETAIL_ASSETS = '1'
$env:VERA20K_REQUIRE_RETAIL_INI = '1'
& $simTestExe --include-ignored --test-threads 1 veteran_crate_promotes_trainable_technos_within_the_radius armor_and_firepower_crates_multiply_once_and_announce random_unit_crate_allows_the_same_mcv_for_humans_and_brutal_vera mcv_preempt_grants_the_base_unit_with_bases_on multiplayer_pickup_places_one_replacement_crate a_moving_tank_picks_up_the_crate_on_its_path heal_base_crate_restores_the_owners_buildings captured_derelict_primary_barracks_delivers_infantry captured_derelict_primary_factory_builds_vehicles captured_derelict_battle_lab_comes_online captured_secret_lab_grants_before_normal_tech_admission_and_retracts_on_loss
```
