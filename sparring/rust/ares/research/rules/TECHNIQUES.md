# 人类技巧在 YR 原版与 RA Arena 的适用边界

玩家线索和出处见 [人类战术索引](../human/PURCHASE.md)。该文的线索编号用于追溯，未参与 `rules_model.py` 的数值生成。下列“可证”只表示对应谓词或一次机制转移可由规则、代码或定向回归复现。“有限条件”还需位置、目标、时间、能力和订单前提。“反例”指出原说法至少有一处不成立。“待实测”不提供胜率或奖励。仅针对游戏内虚构对象。

从仓库根目录执行。P1、P2 均拒绝覆盖已有文件。原始数据、生成矩阵、裁判记录和 INI 全部留在本机。本文所引引擎路径以 [VERA20K 仿真源码](../../../../../third_party/vera20k/src/sim/) 为起点。

```
python -B sparring/rust/ares/research/rules/technique_checks.py ini/rulesmd.ini
python -B sparring/rust/ares/research/rules/audit_effects.py third_party/vera20k/tools/spatial_oracle
python -B sparring/rust/ares/research/rules/phase_effects.py --ini ini/rulesmd.ini --out runtime/ares/rules/p1-repeat.json
python -B sparring/rust/ares/research/rules/service_economy.py --ini ini/rulesmd.ini --out runtime/ares/rules/p2-repeat.json
python -B -m unittest discover -s sparring/rust/ares/research/rules
```

经济、间谍和辅助建筑的核验及两组引擎测试的完整复现见 [P2 服务收益](SERVICES.md)。

### 控制、占位和转移

|线索|判定与反例|证据|
|---|---|---|
|[先抓能反打的单位并留撤路](https://oglink.cn/play/red-alert-2-yuris-revenge-mind-control-multi-target-guide)|有限条件。到达射程才能首次控制。原版没有正数 MindControlRangeLimit，退到 25 格不会仅因距离丢失。控制者死亡或注销、心灵控制塔掉电、单链接置换会释放。能否躲开已发出的弹体仍待实测。|capture_manager.rs、world/gap_generator.rs 及 [控制原生样本](INTERACTIONS.md)|
|单槽已有 HTNK 再抓 E1|反例。两者名义差为 200−900=−700，每方一半时间窗折算 −350，原主恢复旧车，自家没有现金补偿。抓取决定需同时审视旧链接和新目标的即时能力。|matrix_p0.control_ledger|
|MIND 与 YAPSYT|可证。前者无硬上限但到 4、7、11 链进入 50、100、500 原始 C4 伤害档，后者限 3。首次检测取决于控制器创建相位，没有第 4 链开始后专属的 30 帧免费期。原版 YAPSYT 默认 BaseNormal 为真，能提供邻接，YAGGUN、NABNKR、NATBNK 均不能。|capture_manager.rs、production/production_placement.rs 和原版控制表|
|[心灵突击队乘 FV 后仍能心控](https://ra2.com/information/1076619670479851520)|反例。YR 的 PTROOP 要求偷第三方科技，C4=yes，非部署波。精英 MindControlE 射程 14，但容量从初始普通首槽创建，仍只有 1。乘 FV 后 IFVMode=4，Weapon5=CRMP5。YURI 乘 FV 的 CRMindControl 实际引用 PsiPulse。普通与加强波均 AffectsAllies=no，有明确同盟攻击源时接收门会排除友军。|capture_manager.rs:984、combat/damage/gates.rs、[槽表](MATRIX.md)|
|[控制防御后切炮或出售](https://cnc.fandom.com/wiki/Yuri_Prime_%28Yuri%27s_Revenge%29)|有限条件。YURIPR 对 YAGGUN、TESLA、GAPILL 有条件，对 YAPSYT 被免疫挡住。还需供电且本席有可行动对象。出售另需当前所有权、buildup、非建造/出售、可售、未被吸取及裁判实际候选。占领后是否有出售价款待实测。|production/production_sell.rs:763 和 [出售边界](CAPTURE_SALE.md)|

### 移动与索敌

[主脑移动心控](https://ra2.com/information/1226282128176914432) 有规则支持。MIND 的 OpportunityFire=yes、MultipleMindControlTank 的 OmniFire=yes，且无限管理器不以三链为满。按 [移动门槛](VARIANTS.md) 分离模拟，三个链接后移动中仍有自动索敌资格，朝向差 90° 也能通过局部角度门。要规避第四个低价值目标，退路还应考虑其他可控诱饵的距离。[识破伪装的说法](https://forums.cncnet.org/topic/13092-seggestion-psychic-sensordiscussion-yuris-revenge/) 需要修正。MIND 没有 DetectDisguise；YURI 和 PTROOP 有本地能力。NAPSIS 的 15 格不等于该席位一定收到记录，详见 [观测门](PERCEPTION.md)。

[宽正面移动](https://www.reddit.com/r/redalert2/comments/11xgdac)、[伤车后撤](https://ra2.com/information/1244405165805649920) 和 [按剩余血量分配](https://ra2.com/information/1244047378080710656) 属于条件线索。真人移动命令下的 HTNK 和 MTNK 在模型中仍可扫描，APOC 默认不开放同一项扫描；三者显式目标已对准时都能通过本段判定，转头 90° 仍会碰到角度门。对 ROT=5 的代表性转向，单独瞄准耗时 12 帧。假定下一射击还需 60 帧，40 帧内回到射程且瞄准已完成可免额外等待，80 帧才回射程则至少晚 20 帧。见 [第一次射击与冷却](TIMING.md)。这没有证明敌方必追、实际自动重锁时刻或任一阵型的交换收益。未把共和国之辉的改版炮数合并。

[伞兵空中预部署](https://gamefaqs.gamespot.com/pc/914165-command-and-conquer-red-alert-2/faqs/10486) 尚待 RA Arena 实局。host 的 actions.rs:833 要求本席可用且当前或排队任务没有 Unload，can_deploy_slash_unload 通过且步兵类型具有 DeployFire。deploy.rs:523 的步兵分支检查 Deployer、受网、动作与重装，不能把车辆分支拒绝 falling 的代码当成步兵禁令。这个局部许可没有证明下落中实际可见的部署候选，更没有证明在触地前生效。需对照下落、着陆、已部署三次连续观测。

[复制人与要塞](https://cnc.fandom.com/wiki/Yuri_clone) 和单人 FV 不同。零售用例 retail_battle_fortress_permitted_stock_riders_emit_their_weapons 证实 BFRT 中 YURI 和 PTROOP 发出 MindControl 并建立控制关系，YURIPR 用 SuperPsiWave，GGI 用 MissileLauncher。不能据此推出回收整车后受控者仍归本席。

### P1 时间、协同与反制

原生独立复算使用 spatial_oracle 的 gattling_stage 与 temporal_update。最初 48 条盖特历史中的两条出现 4 个跨 i32 边界差异，修正环绕运算并放开大倍率后，53 条历史 2853 次阶段和值及 28 条时空剩余值均吻合。另有 15 条含赋值、等级变更或不支持操作的历史、2 个原生故障输入和 1 条损坏时空头未计算。只验模型读取的列，不包括动画、音效与伤害归属。原生表式三维距离截断有边界差异，例如敞篷车坐标差 1793 仍得 1792，1794 才超过 7 格。

* [磁电拉车的攻略](https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/18220) 有反例。TELE 对建筑另走 MagneShake。抬升 3 至 12 格，要求地面层车辆或落地飞机、Strength 弹体参数严格大于目标 Size、未在车厂接触位、未处于保护或既有置换状态。原版 fix=false 的 Stop 之后两帧仍有链接。开启 FixOriginalBugs 才在用例中立即释放。实测移动撤出后可在占格另一车上坠毁，空地能恢复。树、悬崖、桥和精确落点仍待验证。依据 locomotor_lift.rs 与 scenario_tests/locomotor_lift_tests.rs。队友可配合的窗口按半开区间 [起,止) 算，最早生效为向上对齐到 16 的下单帧加 max(到场,剩余冷却) 再加在途。必须观察到状态，命令不能充当命中。
* [CAOS 混乱密集编队](https://cncnz.com/games/yuris-revenge/yuris-units/) 有限条件。Psychedelic 不直接扣血，敌我门排除盟友、建筑和心灵免疫对象。普通中心按对甲得到 E1 600、HTNK 300 的名义计时，每次刷新覆盖，结束解除。74 类候选中有 54 类通过该接收端条件，不说明能全部选中。retail_berserk_gi 用例证实可以转向同阵营并射击，但未证明必先打队友、特定索敌顺序或绝不打 CAOS。没有可射击的同阵营伙伴时相互伤害收益按零。见 combat/damage/gates.rs 与 combat/receiver_health.rs。
* [辐射封矿和跟进](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) 有限条件。原版按引擎绝对帧模 16 对地面 Foot 读取所在地格辐射值，跳过高飞、limbo、时空链及免疫目标。假设该次读到 500，则截断缩放后 100，再按 RadSite 和装甲折算，SLAV 100、APOC 10，SMIN、DESO 和建筑为零。无归属的地格辐射同样危及本方。没有由单个下令帧推断地格已达 500。见 combat/receiver_radiation.rs。
* [传送后方与装车](https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/51130) 有限条件。按 movement/teleport_movement.rs 原版一般移动时延为 max(16, floor(距离 lepton/48))，18 格示例 96。出车状态另验。时空消除按最大 Strength×10 起算，每次 Temporal 更新用当前参与链原始 Damage 总和，先后移交链头可保留剩余值，完全断链再发起需重算。400 HP 上限的 HTNK 单 CLEG 需 500 次，两人 250 次，FV 的 CRNeutronRifle 单独需 800 次。普通队友无法在目标被时空冻结期间补枪。BFRT 中主施术者距离超过 7 格另触发释放。见 temporal.rs 及 only_temporal_fire_reaches_a_warped_target。
* [盖特持续射击](https://gamepedia.cursecdn.com/cnc_gamepedia_en/8/8e/Red_Alert_2_-_Yuri%27s_Revenge_-_English.pdf#page=24) 可证。combat/gattling.rs 对普通车辆每次有效 Ok、Facing、Rearm、Rotating 都充能，对其他和无目标衰减。普通从零持续单 tick 的第 201、401 次升档，精英 101、201 次。600 满值失锁每次扣 50，第 5 次降中档、第 9 次归初档。建筑按 mission ticks，表格单 tick 压测不能直接当建筑帧数。SREF 普通 Comet 100 后最多 5 个 CometFragment，各原始 30；精英 SuperComet 150 后最多 5 个 50，每个再最多 3 个 30。实际按弹体格目标链选择，可能命中地形或随机格，不能把所有分光都记给主目标。见 combat/shrapnel_chain_tests.rs。
* [反要塞的空中诱饵](https://forums.cncnet.org/topic/10070-how-to-counter-battle-fortress-with-guardians-sealsniper/) 待实测。P1 对每类子实体和可用目标给普通/精英全投送、部分、完全被阻断三类条件价值。CARRIER 的 HORNET 一次整趟可投 5 次才扣一份 Ammo，三机全投对 NAWEAP 名义中心量 600。DRED 双弹 510、BSUB 对陆双弹 340。DEST 对潜 ASW 按相同 ROT≤1 且非 Inviso 的分支推演整趟，未做 ASW 五发实局确认。只考虑满电 NAFLAK 单个可对空槽、首击立即、连续无失误无换目标代价且三子机同时进入，首次投放前 16、32、64、128 帧模型幸存数为 3、2、1、0。无实测时不计防空转火、饱和与强迫投资奖励。见 spawn_manager_tests.rs、combat/combat_weapon.rs，另见 [V3](V3.md)。
* DRON 成功附着后首个有效宿主更新立即结算，对普通 HTNK 每次 50、之后相隔 60 帧。步兵走当前 HP 忽防分支。SQD 抓捕 DEST 时进入独立状态机，初段 10×3，末次已进入 10×4 翻滚的第一拍，故第 70 个有效宿主更新首次结算，之后每 40 次，忽略 ROF=99。每次结算前当前血量不高于 25%（精英 50%）改为沉没分支。攻击 DLPH、SQD 等走 Secondary，不能期待缠绕。落点须 WaterSet。受保护、已有寄生及移除规则需单独处理。详见 combat/parasite.rs、combat/parasite_grapple.rs 和 [解除条件](CARRIER.md)。
* [运输和定时](https://www.reddit.com/r/redalert2/comments/1xi5lmr/what_are_the_cruel_tricks_you_like_to_play_on/) 有限条件。SAPC 容量 12，单体上限 6，原版 Size 3 的 DTRUCK 理论可装四辆；HTK 对 SHK、DESO、TERROR 各自空载最多 5 人。车内 UnInit 与常规死亡事件分开。IVAN 附着后第 450 帧边界仍等待，下一帧若非 limbo 才触发；FV 工程师切换维修，TERROR 和 IVAN 乘车时常规死亡另走 CRNuke，不能把乘员死亡值重复计入。[普通驻军](GARRISON.md) 中 NABNKR 允许 E1/E2/INIT，最多 5 人、可手修，空时没有普通驻军输出；NATBNK 要求车辆进入。P1 列出 1 至 5 人轮换和下一枪冷却区间。
