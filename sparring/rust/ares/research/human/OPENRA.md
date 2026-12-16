# 用可见行为区分对手的下一步

研究对象是 [OpenRA 发布版 release-20250330](https://github.com/OpenRA/OpenRA/releases/tag/release-20250330) 的 Red Alert 模组，固定 [b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787](https://github.com/OpenRA/OpenRA/commit/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787)。本仓库对照基线为 02864e88294c3370fb0de7aeb602d8118ed30168。这里比较可观察现象，既不把 OpenRA 当作尤里的复仇引擎，也不把 OpenRA 内部获得的世界状态当作 RA Arena 选手情报。下文的计时阈值是研究假设，没有跨游戏移植代码或参数。

## 可核对的机制

|公开源码|读到的行为|在 YR 中不能直接推断什么|
|---|---|---|
|[`ai` 2–25](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/mods/ra/rules/ai.yaml#L2-L25)、[`ai` 288–440](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/mods/ra/rules/ai.yaml#L288-L440)、[`SquadManagerBotModule` 410–470](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/SquadManagerBotModule.cs#L410-L470)|RA 有 rush、normal、turtle、naval 四种配置。常规集结基数分别为 20、40、10、1，叠加随机量；出动可带上整个待命池。另有专门的突击判断。|最小规模未必是快攻。仅凭一次来兵数无法区分海战、偏防御、分兵及残队归来。|
|[`SquadManagerBotModule` 53–71](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/SquadManagerBotModule.cs#L53-L71)、[`SquadManagerBotModule` 186–196](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/SquadManagerBotModule.cs#L186-L196)、[`SquadManagerBotModule` 332–375](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/SquadManagerBotModule.cs#L332-L375)|常规攻击、抢攻和角色分派的钟不同，开始时有随机错相。|不能把一次间隔外推成固定的下一波，更不能把 OpenRA tick 换成 VERA20K 帧。|
|[`ai` 81–282](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/mods/ra/rules/ai.yaml#L81-L282)、[`BotModuleLogic/BaseBuilderQueueManager` 245–312](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/BotModuleLogic/BaseBuilderQueueManager.cs#L245-L312)、[`UnitBuilderBotModule` 181–224](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/UnitBuilderBotModule.cs#L181-L224)|建筑计划含数量、偏好、延迟。电量不足、矿厂不足会改写优先级。生产受可造集合、现有比例、上限、装填条件影响。|持续补电有多种解释。发现机场不能等价于即将大规模空袭，必须再看出航和航线。|
|[`Squads/AttackOrFleeFuzzy` 166–215](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/Squads/AttackOrFleeFuzzy.cs#L166-L215)、[`Squads/States/GroundStates` 121–195](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/Squads/States/GroundStates.cs#L121-L195)、[`Squads/States/GroundStates` 198–268](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/Squads/States/GroundStates.cs#L198-L268)|兵力判断涉及双方健康比例、相对攻击能力与速度。移动时领队可停等，卡住会重选，撤退时可解散小队。|先头车停车不等于撤退；血量变化与后队追上是两种不同证据。|
|[`SquadManagerBotModule` 475–515](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/SquadManagerBotModule.cs#L475-L515)、[`Squads/States/ProtectionStates` 23–78](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/Squads/States/ProtectionStates.cs#L23-L78)|纳入保护的目标被打时可从基地附近另找可达单位回援。|看到回援不意味着正面全军撤走。必须确认原来那条接触线真的稀疏了。|
|[`HarvesterBotModule` 174–242](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/HarvesterBotModule.cs#L174-L242)、[`McvManagerBotModule` 127–149](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/McvManagerBotModule.cs#L127-L149)|采集会考虑局部威胁成本；缺建造厂且尚有生产条件时可补基地车。|矿车掉头可能是换矿或卸货。重见基地车也可能是在恢复建造权。|
|[`Squads/States/AirStates` 84–110](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/Squads/States/AirStates.cs#L84-L110)、[`Squads/States/AirStates` 141–218](https://github.com/OpenRA/OpenRA/blob/b4f3d8ae02b6bd6f4a3a5441e6d0daf7c5073787/OpenRA.Mods.Common/Traits/BotModules/Squads/States/AirStates.cs#L141-L218)|飞行小队评估接近目标是否安全，攻击和返航另考虑弹药。|掉头可能是补弹、近防或失去目标。机场尚在就保留复袭分支。|

## 本仓库的另一套解释

- [组队入口](../../../../../third_party/vera20k/src/sim/team_script_vm/ai_team_creation.rs#L81-L129)检查玩家控制方式、计时和模块占用，之后才选团队。重启延迟还可受指挥官个性比例影响。[选择器](../../../../../third_party/vera20k/src/sim/team_script_vm/ai_team_creation.rs#L207-L241)还有激活状态、随机和总数、防御队限制。[生产决策](../../../../../third_party/vera20k/src/sim/ai_unit_choice.rs#L188-L300)会受团队缺口与其他请求影响。一次检查不保证有队伍出发。
- [VERA AI 差异说明](../../../../../third_party/vera20k/docs/en/vera-ai.md#L1-L25)与[参数](../../../../../third_party/vera20k/src/rules/vera_ai.ini#L9-L26)明确区分原始 AI、VERA AI、模组及难度。零售 rulesmd.ini 第 78、98–100 行的 TeamDelays 为 2000/2500/3500、上限 30/30/30；VERA AI 对应为 900/1500/3000、45/35/30。它们描述检查，不描述抵达。不能从 native-brutal 这个实验标签反推出本局实际采用的配置。
- 零售 aimd.ini 的 0A86ACAC-G（176–181 行）标题称六辆灰熊，实际条目是四辆 MTNK 配各一辆 MGTK、SREF。脚本 1057–1087、触发器 7264–7270 还有间谍的不同目标与条件。名字、兵种共现甚至看到一整队均不足以断言激活了对应脚本。原版数据只用于离线举反例。对局不得读取对手脚本、内部团队、计时器、文件路径或历史战报。

## 可检验的并行情景

按公开敌方归属、己方受威胁地点、独立接近路线拆分。归属或位置不清的片段只给局部避险用。仅用本局已授权的当前观测、此前合法观测和己方状态。相邻两次近邻匹配必须唯一，否则不延续个体；同一群停留十个采样只算一次。地格可强攻不代表格中有人。被打、停电、对象消失均不自动生成敌方实体。

|假设|至少两种可见证据|可否证的下一步|低成本应对|
|---|---|---|---|
|O1 持续增援|不同时间有新前排进入同一路口，后排持续缩短距离|完整覆盖一段从最近已见生产点到路口的行程后，既无新接触又见原队回撤，降权|保矿和入口，留预备队，不远追第一批|
|O2 集结后推进|前队停，后队靠近，整体未明显掉血|后队到齐仍逆向远离，或仅剩残部持续远离，降权|保持射程边缘，等待实际接触再集火|
|O3 被迫撤退|近战交换后多名可连续关联者失血并逆行|再次朝我方靠近或出现成排补充，撤销追击|最多短追一段，视野断即释放|
|O4 局部回援|对可见经济点施压后，已见单位转向该点，正面同一路口减员|后方出现新兵但前队未移，否定正面变空|先侦察另一入口，避免大队冲入未见区域|
|O5 防御扩张或恢复|连续见落点向矿区变化，矿车开始往返；另记旧基地和新基地是否同时在场|只有新基地可见，旧点失去覆盖，不能认定双基地|有余力时限制矿路；避免把防御密度当现金|
|O6 循环空袭|可见出航、接触、返航，第二批沿相近走廊接近|连续覆盖的窗口中没有复袭且出现不同陆路大队，降低空袭预算|在矿区与厂区间布置已有防空，暂缓重复补兵|
|O7 多路渗透|正面有部队，独立方向又有可见运输单位或公开特殊步兵靠近关键建筑|运输单位直接返航且覆盖充分，未见后续新接触，取消临时增援|留犬和近防；从未见乘员不能按具体乘员下令|
|O8 海运转陆|可通海岸、已见船厂或舰艇、连续朝可卸载岸线移动|始终沿岸平行或视野不足，只能保留海域威胁|优先侦察可用岸线，不抽空另一条已受压路线|
|O9 重复编组进线|两次分离到来的部队有相近功能构成且走同一出口|同出口第三波主力功能改变，撤销重复假说|复查原拦截点，也保留第二入口的视野|
|O10 重建而非双基地|见到基地车在生产出口附近重新展开，旧址在完整观察窗内为空|旧基地与新基地同时存在|不因重见基地车就大幅增加对方经济估计|

## 可运行的判别表

[check_opponent.py](check_opponent.py) 接受单局逐路线事件，不读战报目录和任意对手文件。它验证事件到推断的切换；提取事件仍需上游按下表核验。每一条路线是同一可见阵营、同一受威胁地点的一条通路索引，编号 0–63。不同路线的证据不能拼成一次成团进攻。O7 的两条分线只在同一时段共同指向一个防区时，才在该防区主路提交一次关联事件。

下列值是合成测试初值，只有观察窗内持续可见、行程合理、能排除多重匹配时才使用。队形按移动能力与兵种功能分组，不能用临时别名跨帧追踪。每 16 帧送一行，只有发生变化才列事件。无新证据仍送空事件行。脚本以条件族的集合实现，重复一个族不会替代另一个族。

|编号|新事件的操作定义|否定事件和边界|
|---|---|---|
|O1|new_wave 表示先前队列离开后，至少两名新成员从入口外向内越线；rear_closing 表示后部与前部相距至少 4 格，两个采样内缩短至少 2 格|route_quiet 要有完整路口覆盖及行程窗口；formation_retreat 也直接反驳|
|O2|leader_waits 需先头连续两期位移不超过 1 格，且此前曾前进；另需 rear_closing|formation_breaks 是后队离散或明显转向另一出口；formation_retreat 同样撤销|
|O3|group_damage 至少两人各下降一个公开血量档；formation_retreat 至少两人连续两期离我方目标更远，净距至少增 2 格|renewed_push 需同群明确复进；new_wave 撤销追尾建议|
|O4|economic_pressure 是己方实际对公开经济目标造成压力并见损伤；front_thins 需原入口持续覆盖且前排减少；group_turns_home 需该群中至少两人向受压点转移|fresh_local_defenders 表示新增回援来自别处，或 front_reoccupied 表示前线已补齐|
|O5|outward_build 为连接到下一矿区的新建成建筑；mine_roundtrip 是同一可辨识矿车完成矿带到矿厂再返矿；both_bases 要求新旧两址同时可见|old_site_empty 必须覆盖原占地、等待可能的短暂部署切换后仍无旧基地，单纯失去视野不算|
|O6|sortie_return 为接触后朝已见机场方向返回；air_corridor_reused 为另一批随后进入相同廊道|air_quiet 只在覆盖廊道并跨过可行往返时间后成立|
|O7|main_contact 为正面实际接敌；parallel_special 为侧向不同入口出现可见运输机或已公开特殊步兵向关键建筑靠近|carrier_clear_window 需运输机已远离且完整覆盖潜在投送窗口仍无新威胁，不能解释为知道机舱为空|
|O8|sea_presence 要求已见船厂或海上单位及已知海岸；coast_approach 需连续靠近一处可卸载岸线|coast_parallel 需沿岸运动且法向距离无缩短，不能判定船内载荷|
|O9|wave_composition_repeats 比较两支可区分且各至少三人的新队，按兵种职能计数，交集总数除以并集总数至少 0.7；route_repeats 独立判断相同进线方向|different_composition 需后继新队的相似度低于 0.4。不能识别具体脚本或假设现金无限|
|O10|rebuild_at_exit 需当前看见基地车从已见出口移动并展开，另需 old_site_empty|both_bases 反驳。即使成立也不给旧基地被击毁计数|

对涉及“没看到”的事件，covered 表示由上游确认了整段可见性，horizon_met 表示等待时间已覆盖该事件所需行程；代码还会拒绝在非连续帧使用这些证据。合成验证运行 `python -B -m unittest test_opponent`。下例先建立 O1、O2，再在撤退时同时否定；敌方损伤独立成立后才升格 O3。

```jsonl
{"route":0,"frame":0,"events":["new_wave","leader_waits"],"covered":false,"horizon_met":false}
{"route":0,"frame":16,"events":["rear_closing"],"covered":false,"horizon_met":false}
{"route":0,"frame":32,"events":["formation_retreat"],"covered":false,"horizon_met":false}
{"route":0,"frame":48,"events":["group_damage"],"covered":false,"horizon_met":false}
```

## 切换与验证协议

以下为待校准的先验。用每 16 帧一期的观测，同一事件只加一次。独立支持族各加 1，明确相反的事件减 2 并清掉旧支持。两个不同族且至少跨两个采样才升格。支持在 12 期后失效，证据不足回到未知。改变行军方向等直接反例立即撤销对应假设。若两路同时满足就并存。真实已见即将接触的威胁始终优先，分类不延迟防御。看不到只允许过期，完整可见且等待超过可达时间才允许把未发生当反证。无法估算路线、速度或生产时，不以计时排除。

用 tower-relief 和塔的无特殊目标组验证“迟到目标不能提前推断”。用有无乘员的 rear 组测误警。用同配置、座位、视野、地图、种子配对，分别做未遮罩与遮罩组。锁定每次首次升格时刻，以后续独立可见事件评估 96/192/384 帧窗口，未覆盖或提前结束单列删失。统计误报、漏报、领先帧数、撤回延迟、预备队占用帧和矿车损失；胜负与超时另报。按地图和种子整组留出。人工场景只验可观测性和反例，不把注入脚本标作某个玩家的真实意图。
