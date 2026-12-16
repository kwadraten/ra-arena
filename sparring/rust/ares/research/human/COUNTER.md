# 后方防偷、间谍、幻影和 Alt

先区分原版画面、引擎判定、RA Arena 公开观测。以下 K01–K05 为可撤回的策略候选。来源分为手册、公开玩家经验（含搜索索引片段）、本地原版配置和源码。没有用录像验证成功率。**不派步兵、警犬或其他牺牲单位去试探幻影。**

## K01 工程师、载具偷家和控制车辆

[中文防偷讨论](https://bbs.ra2ol.com/forum.php?extra=&mod=viewthread&ordertype=1&tid=3933)列举 HTK 带工程师、双工和蜘蛛同行的风险。[XWIS RA2 反工程师讨论](https://xwis.net/forums/index.php/topic/166827-anti-engineer-rush-strategies-ra2/)比较出车、犬、墙和收基地。[兰博工程师操作](https://www.ra2.com/information/1195543229914689536)给出下车即冲目标的人工操作。这些玩家对战经验只提供威胁模型，不能断言内置 AI 有同样组合。

* 守住建造场、重工、已占井与矿厂的可达入口。看见 HTK、FV 或其他能载人的单位向后方急转，先计算其最早卸客格，用一支已有守军横移至能同时看护两个入口的位置。载具空载、武装和载工是不同情形，不能读出未见乘员。单独散步的工程师也可能奔中立点。
* 看见敌工程师后按其到可占目标的最短时间和己方完成拦截的保守时间排优先级。若时间已不够，优先护下一入口并评估已获准的紧急措施。围墙仅在合法位置与施工时限内使用，留采矿、生产、自己收车与维修通路。对方绕行代价为零时墙无收益。收基地须确有 undeploy、能及时离场且不会撞上另一种威胁，尤其警惕蜘蛛。默认拒绝紧急卖基地。维修不保证阻止占领。
* “偷车”需要看当前局机制。[兰博对战细节](https://ra2.com/information/1238976771438792704)与[尤里单位说明](https://cncnz.com/games/yuris-revenge/yuris-units/)提示区分心控和普通载具效果。零售 rulesmd.ini 没有启用 VehicleThief=yes 的对象。对可见心控单位按当前配置的可控类别、距离与支援估值，撤开高价值孤车，避免让其先到控制范围。工程师进 FV 成维修车、蜘蛛附着矿车、被心控变色都不能按工程师直接夺取敌车编码。实战看接触、归属和行动许可变化，丢视野不算确认被夺。

## K02 防间谍

[兰博间谍科普](https://ramboplay.com/post/1209612897652633600)提到家中留犬与识别异常步兵外观。当前协议没有敌人伪装成己方单位的屏幕外观列表。不要把自己的步兵当敌方间谍点杀。按[间谍效果核对](VALIDATION.md)区分有现金时的矿厂、供电敏感时的发电厂、可授予升级的兵营或重工和高科技目标。己方余额 4000 时，按标准现金分支损失 2000。低现金局仍可能被偷电或升级，无法用低余额排除风险。

* 用 ADOG 或 DOG 在安全后方守门，在能覆盖两条进入线的位置守卫。长巡逻离开当前入口时，比较静止留守。敌军正面推进时重算守犬存活与空缺。没有可用警犬时按本阵营实际可生产的侦测对象和现有建筑选择防线，不能给尤里凭空下犬单。
* [自动选敌](../../../../../third_party/vera20k/src/sim/combat/greatest_threat.rs)中 DetectDisguise 的攻击者可跳过伪装拒绝，仍需合法攻击目标。与[主机公开敌人](../../../../../engines/vera/host/src/contacts.rs)的整方侦破是两件事。犬与 YURI 没写 DetectDisguiseRange，[默认读取](../../../../../third_party/vera20k/src/rules/object_type/reader.rs)为 0。不能用 Sight 当作全队识破半径，更不能假设狗能对付幻影车辆。
* NAPSIS 是 YR 尤里阵营建筑，原版 Sight=10、DetectDisguiseRange=15、Powered=true。核对[传感器生命周期](../../../../../third_party/vera20k/src/sim/sensor_lifecycle.rs)，预置对象与玩家新建对象走不同路径，补丁 stamps_built_sensor_array 会改变新建后的登记。规则值 15 不保证建好就有 15 格全图视野，仍要确认相应格受公开视野覆盖、真实接触出现。竞技版补丁与原版分组统计。

## K03 原版辨认幻影的依据

[兰博幻影条目](https://ra2.com/information/1076628169100251136)举出树种异常。[GameFAQs RA2 攻略](https://gamefaqs.gamespot.com/pc/914165-command-and-conquer-red-alert-2/faqs/14539)和[CnCNet 玩家讨论](https://forums.cncnet.org/topic/4042-beating-mirage-tanks-amp-tank-control)提到用光标经过树、手动点射。[兰博载具克制](https://ra2.com/information/981045883457851392)提醒抱团幻影难以靠近。原版 TreeTargeting=no，改版[游标设置](https://modenc2.markjfox.net/TreeTargeting)能改变真树反馈。树种、游标、刚刚多出一棵树是可设想的人类屏幕线索，没找到能证明按全图树木差分可靠检出的实测。

RA Arena 的 [cell_objects](../../../../../engines/vera/host/src/view.rs) 仅从 terrain_objects 提取真实活地形对象和非矿 overlay。静止 MGTK 的伪装身份没有写入这份真树清单。[visible_contact](../../../../../engines/vera/host/src/contacts.rs) 又会筛掉未侦破的伪装。于是同一个可见空地格在“没有单位”和“未侦破的静止幻影”两种场景中可以给出相同的地形对象字段。比对开局地图和观测可以描述真实地形变化，不能据此宣布发现幻影。也不利用候选动作差异枚举未知目标。

## K04 已目击后消失

1. 只给曾公开出现的 MGTK 建立短期记录。保存最后时刻、位置、上两次运动方向、可达地面层及测量间隔。下一步失联时检查是否仍覆盖该地、是否进入遮蔽或通信观测缺样。公开可见格内停止后消失提高警惕，不能据此确认仍在原格。可见目标已转移、确认死亡、记录超时即清除旧格。
2. 将可达位移上界与可能攻击区合并为通行风险，置信度随时间衰减。比较绕路、等待其跟随露出、转打其他目标和现有安全火力支援。不刷新旧目标攻击命令。多辆同时消失按重叠风险降低接近评分，禁止派步兵探查。已有单位在正常交战中恰好触发相邻判定，只消费后续可见接触。
3. [零售配置](../../../../../ini/rulesmd.ini)的 MGTK 静止伪装，MirageGun 与精英版本的基础射程分别为 7、9，开火不自动清雾。MirageWH 的 InfDeath=4 对应燃烧死亡效果。邻接暴露取决于单位链、阵营、层和时钟，参见[原生样本](../../../../../third_party/vera20k/src/sim/mirage_disguise_tests.rs)。步兵可能尚未接近就被点燃。假闪烁不构成公开敌方 ID。
4. 重新出现且有合法可见目标时再评分攻击。失联后不派人靠近强攻。主机 [near 和 cell_kinds](../../../../../engines/vera/host/src/actions.rs) 要求目标地面格可见、非自身格、切比雪夫距离至多 5、可强攻，[权限](../../../../../engines/vera/host/src/policy.rs) 还要 Combat 且非 temporal。即使有长射程，也不能在 7 格外任意指地。仅允许本就在接战的车辆，在无需接近、现成有效动作、近时刻明确目击、无友方或中立误伤风险且收益为正时比较一次点地。没有确认则退出，绝不循环试格。

## K05 Alt 强移与穿越

[Westwood RA2 键位表](https://gamepedia.cursecdn.com/cnc_gamepedia_en/9/94/Command_%26_Conquer_-_Red_Alert_2.pdf#page=2)、[Steam 玩家键位说明](https://steamcommunity.com/app/2229850/discussions/0/4299320559087086769/)和[兰博热键](https://ra2.com/information/983956864098758656)均支持 Alt 强制移动的用法。普通可压步兵分散后可能躲开，玩家所谓“穿越”不证明能无视建筑、堵塞或桥层。

[协议](../../../../../examples/cpp-sdk/arena.toml)无 Alt 位。主机 move_target 传 MoveAction::Move 和 false，对应[移动解析](../../../../../third_party/vera20k/src/sim/world/move_cell_input.rs)的 force_move_key=false。结果可能为 MoveToObject、Move 或拒绝。force_attack 产生攻击指令。可尝试的替代是把正常移动的终点放在同层、已确认可通的短通路另一端，核对下一步位移。寻路绕开、步兵让开、道路阻塞、目标免疫、追过防线都应取消。具体抽车保护见 [R04](RAID.md)。

## 可复验边界

`python -B sparring/rust/ares/research/human/check_counter.py --rules ini/rulesmd.ini` 核对 10 组配置与 5 项合成测试，含 5 格和 6 格边界、失联过期、非战斗对象拒绝、入口同帧到达、强移无支持。模型只输出比较意图，不能据此认定已执行。

按 [CONTROL](CONTROL.md) 的测试程序、原版素材、临时原版 INI 和两个 require 开关运行：

```powershell
& $sim --include-ignored --test-threads 2 sensor_lifecycle::tests::
& $sim --include-ignored --test-threads 2 cloak_disguise::mirage_tests techno_ai::mirage_disguise_tests greatest_threat::disguise_tests spy_infiltration::spy_infiltration_tests
```

前组 9 项通过。后组 22 项通过，1 项 native_whole_unit_ai_preserves_foot_then_mirage_rng_order_and_retention 在 foot_mission_oracle_tests.rs 的 signed 读值失败，未验证整帧随机顺序。不要把该失败解释为实战伪装失效。未实测主机对隐藏目标的点地伤害、拦截成功率或建成侦测圈。后续同席同种子记录被偷次数、常驻成本、误报回援、无效强攻、幻影区绕路损失与首个可靠重现时间。
