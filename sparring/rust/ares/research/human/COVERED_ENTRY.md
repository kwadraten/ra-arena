# 进攻中的间谍和工程车

## 间谍跟随已在行动的步兵

[XWIS 的 Tour of Egypt 手册](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/)提醒陌生伪装步兵过早出现在阵地内会暴露意图。[兰博电竞的间谍资料](https://ra2.com/information/1076619233492094976)与 [Westwood 资料存档](https://www.cnclabs.com/redalert2/allies/units.aspx)可用于理解常见技能和防范。公开资料支持利用注意力转移、绕开军犬，不足以证明混入两名士兵会赋予引擎隐身、吸收伤害或直接增加成功率。该队形是可证伪的玩家建议，不能凭借人数断言安全。

- 原版 ini/rulesmd.ini 的 SPY 为 Agent、Infiltrate、CanDisguise 和 PermaDisguise，成本 1000。engines/vera/host/src/actions.rs 只允许当前合法的 disguise 和 infiltrate，重复伪装成当前同属同型可能被拒绝。提交确认只证明动作进入订单。同型伪装候选持续存在时停止重试。目标别名只在当前帧使用。
- third_party/vera20k/src/sim/spy_infiltration.rs 的普通分支先处理雷达、正出力、BuildTech，再判断超武、储存和工厂。原版 General 的 SpyMoneyStealPercent=.5 作用在敌方实际可用余额，不能用矿厂造价或储量当可得收入。SpyPowerBlackout=1000，实际黑屏效果不由对方一个建筑消失推断。BuildTech 来自原版三所实验室，虽然实验室带 ForceShieldSpecial 也先走科技分支。兵营和重工影响未来对应类别的新兵等级。扩展规则可能重定义效果，模块只在已知原版对象与本局属性相符时估值，仍须当帧候选，不能确定对方现金与科技增益。
- crates/cli/src/infiltration.rs 只占用一名空闲间谍。附近两名健康普通步兵提供接近条件，已朝同一局部行动、上一决策发起攻击或附近可见交战决定时机。并不指挥掩护兵，已在载具任务中的兵不作为掩护。低余额优先有储存的矿厂，近战且同一玩家有可见耗电防御提高供电权重，经济较好并有兵营时提高科技权重。看见探测器则检查当前直线路径，挡道时停止本次尝试，跨帧无进展或目标易主也释放。无队形时留给原有 tactics。
- 观察到消失且钱增记 cell_cash_coincidence，不确认偷窃。进门动作后在入口附近消失记 cell_entry_unconfirmed，其他消失记 cell_missing。原有 skills 仍能看到实际提交的工厂潜入动作和后来的新兵等级，不能据此归因到特定间谍。比较启用与 --ablate infiltration 应分别统计提交次数、进门线索、净现金变化、掩护兵损失和最终胜率。

## 载工程师的履带车

[防空履带车资料](https://ra2.com/information/1076624447506894848)讨论车尾朝向、下车顺序和护送；[工程师玩家教程](https://www.ra2.com/information/1195543229914689536)强调缩短下车到接管的间隔。[XWIS 反工程师讨论](https://xwis.net/forums/index.php/topic/166827-anti-engineer-rush-strategies-ra2/)建议狗守门、预留哨戒炮、收基地及蜘蛛拦车。[中文联机攻略](https://www.cr173.com/html/15787_1.html)强调车辆吸引火力时仍有家犬威胁下车步兵。玩家的快捷键与预设路径不直接映射到裁判指令。

|原版对象|核对结果|对陪练的含义|
|---|---|---|
|HTK|速 8、载 5、SizeLimit=2、Crusher=yes|工程师和狗各 Size=1，容量允许同乘，但要分别有合法上车候选。|
|FV|速 10、载 1、SizeLimit=1、Crusher=no|不可用压人解围，也不能同时带狗。|
|BFRT|速 4、载 5、OmniCrusher=yes|特殊判定，不能作为 HTK 碾压能力的证据。|
|E1|Crushable=yes，DeployedCrushable 默认 yes|站立和部署后均可能被普通车辆碾压。|
|GGI|Crushable=yes，DeployedCrushable=no|仅完成部署获得免疫，解除完成后恢复。当前敌方视图无可靠部署字段，按可能免疫处理。|
|DESO、BORIS、TANY|Crushable=no|普通 HTK 不能把它们当可压单位。|
|DOG、ADOG|速 8，默认可压|可以是防守威胁，也可作为备用护送。不能假设一定追上同速移动目标。|

1. sim/movement/bump_crush.rs 的 object_is_crushable_by 对普通车辆要求 crushable 且无当前 deploy_crush_immune，另排除友方与铁幕。sim/deploy.rs 在部署完成动作 27 写入免疫，解除完成撤销。趴下不是部署。是否载人不在这条受害者判断中。落伞中的目标另有保护。sim/movement/foot_approach.rs 中普通自动追压有控制者与距离条件，不可将地面 attack 等同于强移穿越。
2. 只有路径可达、无更急防守、目标仍在预计经过的格子、车辆有足够血量且没有更安全卸载点时，才考虑用已有合法移动越过单个挡路步兵。不要为压狗拖延已能安全接管的工程师。遇部署不明的 GGI、坦克集火、铁幕、墙体或窄门没有出口时，改换入口或撤退。目标不再出现不能确认压死。
3. sim/transport_unload.rs 按车尾和可用八方向寻找出口，失败可将人放回载荷头部，转向和卸员节拍影响时延。车尾方向只是倾向，不能锁定乘员落格。卸载以当帧许可为准，优先多出口、远离军犬和哨戒炮、到目标建筑短的地格。下一步确认工程师在近车位置出现，再按合法候选接管。见 [接力审计](RELAY.md)。
4. 狗不是必需乘员。已有投放场景中单工程师也出现后续占兵营与第二目标入账的证据。是否额外带狗应对照同图同种子成本、延迟和近门拦截者，避免因等狗错失机会。仅有容量不证明 passenger 类型可上车，不能默认攻略中的蜘蛛装载适用当前引擎。

## 验证

在仓库根目录设置 ARES_RULES_INI 为 ini/rulesmd.ini 的绝对路径，再在 sparring/rust/ares 运行 `cargo test --locked --offline -p ares-bot --bin ares-bot -- infiltration:: --include-ignored`。本机通过 12 项，包含原版属性、普通战术和技能模块协同、掩护兵不被挪用、未提交不进入后续状态、目标易手和探测器中断。

本机现有 VERA20K 测试程序使用 --include-ignored 和两项 REQUIRE 门槛执行 spy_infiltration::spy_infiltration_tests 通过 9 项。另一次 transport_unload::tests 9 项、guard_auto_deploy_reaches_the_native_action_from_infantry_ai 和 walk_stop_and_pending_callback_match_original_deployment_rows 2 项、paratrooper_crush_tests 4 项、approach_crush_matches_native_execution 1 项通过。此次另外 3 项 approach_crush_tests 在读取引擎预期目录中的 rulesmd.ini 时失败，先前带提取素材的同组日志为 8/8。主线随后恢复所需 INI 并报告复验通过。以上是独立行为测试，没有直接验证满员 HTK 穿越部署单位后立即卸载的组合场景。未启动比赛。
## 短程干预核验

research/verification/infiltration_fixture.py 在本地 PCOFDUNE 副本的 (60,82) 投放一名原版 SPY，混编组另放两名 E1。用触发器把 (62,81) 的普通建筑转给第二席，放置一名 E2 提供可见接触，军犬组另有 DOG。保持原版 SPY 自带 PermaDisguise，不注入对手身份或保证任意伪装成功。--fixture spy-cash、spy-power、spy-tech、spy-dog、spy-solo 用第一席美国、对手原生美国冷酷、种子 42、普通座位、无初始车队和箱子、16 帧一步、480 帧截止、--record-economy。开关配对只调整 --ablate infiltration，关闭时仍有原来单人战术。属于人工场景，不能纳入原版胜率统计。

从仓库根目录执行。$on 和 $off 分别为两组单局的 0000 目录。审计比较输入清单中的地图、程序、规则与裁判哈希以及主要运行参数，不把不同快照强配成同一批。

```powershell
python -B sparring/rust/ares/research/verification/check_infiltration.py $on --pair $off
python -B -m unittest discover -s sparring/rust/ares/research/verification -p test_infiltration_fixture.py
```

首批五组各一对均达到帧上限。矿厂混编与单人四局在第 32 帧提交伪装，48 提交潜入，112 入口附近间谍消失，单步余额从 9895 到 34857，净增 24962。这是内置冷酷 AI 特殊经济下的观察值，不能推成人类对手余额、精确毛收益或混编增益。实验室与电厂四局也在 112 帧发生附近消失，缺少对方电网与本方解锁状态，均不判已生效。军犬组开启版本先等到 80 帧提交伪装，掩护接触已结束，240 帧中断后由原战术在 272 帧提交潜入，336 帧净增 24864；关闭版本仍于 112 帧净增 24962。没有发现首批新增策略优于原战术的证据。

据此只对短距、有两名近旁健康掩护、已经提交过伪装且当前无可见探测器阻断的单位保留最多 96 帧的近接机会。只记录己方出发格和时间。仍须当前目标与合法候选，不能向过期敌方别名下令。已增加短期与过期合成对照。

新版在完全相同的人工地图各运行一对，使用同一新快照并核对配对输入。矿厂用例启闭均为 32/48/112 帧的伪装、潜入、近处消失，净增 24962。军犬用例开启后改为 80/96/160，净增 24932；关闭仍为 32/48/112，净增 24962。新版不再超时交回单人战术，但在该局仍为避让已见探测器多等待 48 帧。五组首轮与两组复核均为无黑幕，无证据证明升级带来平均收益或胜率优势。
