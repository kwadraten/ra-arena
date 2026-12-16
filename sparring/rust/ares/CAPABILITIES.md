# Ares 能力验收

以 [StarCraft Stardust 的项目说明](https://github.com/bmnielsen/Stardust) 为工程参考，独立设计 RA Arena 的数据、模型与控制器。地图分析和战斗预测分别验收。搜索参考 [Moraes 等，JAIR 2022](https://webdocs.cs.ualberta.ca/~santanad/papers/2022/moraesNL22.pdf)。任何胜场只说明该完整组合在该配置的一局结果。

证据分级由低到高列在下表。每个层级要保留下一层可复查的入口。对局产物和原版数据只保存在本地。

|层级|必要证据|
|---|---|
|缺口|没有完整的运行路径或无法获得必要观测|
|实现|正常、边界、失败、恢复的可重放合成验证，能走到决策出口|
|触发|新版裁判在真实对局收到本步合法决策，记录可定位到帧|
|效果|后续观测或回执与预先声明的结果相符，仍标注因果歧义|
|收益|锁定版本与参数，在未参与调参的配对对照中评估胜负、到时和成本，报告不确定性|

## 复查清单

下表按现有源码标出入口和仍需证实的行为。领到一份任务、下令、抵达、生效和取得净收益要分开计数。无观测的状态显式保留未知。正式决策间隔恒为 16 帧，分别核对 `shroud` 开关与战争迷雾设置。静态地图不会提供动态单位、占领者和剩余矿量。

未标包名的模块位于 [crates/cli/src](crates/cli/src)，纯推演位于 [strategy](crates/strategy/src) 与 [search](crates/search/src)。验证入口集中在 [research/verification](research/verification/README.md)。以下各行均有相应实现或研究入口，具体版本的证据级别以该次复核记录为准。

|领域|能力|实现或研究入口|验证重点与局限|
|---|---|---|---|
|战略|迷雾记忆|geography、memory/association、memory/deployment|重见去重、归属变化、视野重新覆盖、历史过期。历史目标不能授权攻击|
|战略|对手经济|memory、strategic、operations/forces|按对手分别估算可见投入与后续产能，用赛后观测核对偏差。估计不等于真实余额|
|战略|战略识别|memory、grand、intercept|对照快攻、扩矿、科技、空军、超武证据和失视后的撤销时机|
|战略|侦察与反侦察|fronts/scouting、provenance、watch|复查价值、低价侦察损耗及误报。不能从“没见过”推得敌对身份|
|战略|开局和阶段|campaign、grand、economy、openings.py|十国、地图及出生方向、开局投资顺序、破防科技转型（`siege-shift`）、攻防切换。持续核验跨地图收益|
|战略|换家与避险|grand/trade、strategy/race|同时考虑被拆时间、敌我残存产能和返程路径，记录错误放弃防守|
|战略|跨局适应|offline.py、evolution.py|只允许赛后冻结参数，在未参与选择的地图和对手上复核。正式进程不读历史对局|
|经济|现金流与生产规划|production、macro_budget、strategy/production|跟踪可用余额、排队负担、到账延迟和断电。分别验证预留、购买、被迫停产和解锁|
|经济|采矿与回矿|investment、investment/safety、production/haul|比较矿场配送、负载、空驶、遭袭撤回、重新开工与堵塞。矿车数量增加不保证到账增加|
|经济|长期投资|investment/expansion、investment/coast、strategy/outlook|评估远矿储量、扩建、增产、卖基地、海岸 MCV 搬迁（二车或合法 `undeploy`）与迁移回本。失去矿场须重估|
|经济|动态组合和交付|grand/development、production、investment/expansion/delivery|新产能是否改变可用组合，订单是否出现于队列、完成并到岗。新车与捡箱子的车不能混认|
|地图|拓扑和战略地点|atlas、geography、operations/regions|验证海陆分量、桥、高差、窄口、矿区和中立建筑可达性。分量相通仍可能被建筑阻塞|
|地图|建筑布局与延伸|construction、extension、outpost|生产出口、矿道、延伸空间、防御范围、清障与基地车展开。地图覆写须参与校验|
|地图|动态路径与专项适应|navigation、steer、fronts/continuity|路径点执行、拥堵、动态威胁、绕回、等待和卡住恢复，交换出生位置并留出地图|
|指挥|战役和动态编队|operations、fronts、fronts/formation|从目标、集结门槛到实际下令，核对邻域拆并和不同兵种的子编组|
|指挥|多线和调度|operations/pressure、fronts/expedition、fronts/relief|同时检查主攻、施压、牵制、防守、护送和预备队。分配的兵力不等于抵达的兵力|
|指挥|攻防转换|operations/history、fronts/response、skirmishes|撤离、再集结、支援、反攻和追击止损。区分失视、重组和真实战损|
|指挥|任务生命周期|tasks、Activity、execute、ledger|按身份追踪抢占、取消、失控、超时和重试，检查整步资源冲突与无动作|
|搜索|前向模拟与评价|search/rollout、search/exchange、strategic|距离、移动、冷却、连射、特殊效果和交换损失。区分攻城、反单位、免疫与无法估计|
|搜索|对手回复与联合动作|search/planning、combat、skirmishes|比较脚本、非对称、PGS、SSS 的候选、协同、跨步复用和敌方假设，含撤退反例|
|搜索|计算预算|skirmishes、search/planning、options|各局部战斗的节点、剪枝和尾延迟。在同预算下消融和回放|
|搜索|误差校准|calibration、calibration/clock、calibration_fixture.py|追踪相容样本数、命中误差和无法归因的样本。校准诊断本身不改变作战规则|
|微操|队形与集火|fronts/formation、combat、check_volley.py|窄口和横向展开、遮挡、均摊、溢伤、失去射界与切换时机|
|微操|兵种与特殊组合|psychic、shelters、takeover、skills、skills/crew、launchers|控制、寄生、部署、驻军、维修、占领、`BFRT`/`FV` 乘员协同装填（仅用 `board`）和运输，验证动态免疫、控制释放与失败路径|
|微操|渗透与反制|infiltration、watch、provenance、spy_trial.py|同一轮核对偷钱、电力、科技和后续交付的星级。分别控制揭露、打断与误判|
|微操|投射体与保星|evasion、kiting、emergency、intercept|只用公开投射体，核对剩余生命、撤出、维修、归队、命中及坠落损失|
|微操|海陆空与超武|airsea、airsea/naval、airsea/ferry、support、support/chrono、blackout、tower|水域主动航行、多气垫船协同渡海、两步超时空传送（`chrono`）、断桥切两栖自救、空降、断电与点杀；宿主已屏蔽 `CABHUT` 修桥小屋，无法下发修桥指令|
|微操|十国特色|rules、exchange、research/rules|分国家统计机会、可造、生产、使用、效果和反例。单一阵营的胜利不能代表同阵营所有国家|
|工程|数据与规则|rules、atlas、research/rules、research/human|核对版本、地图覆盖、规则变体、证据来源和实际引擎差异|
|工程|解释与回归|ledger、diagnostics、research/verification|记录预测、实际动作、失败和后续结果，维持合成正常、边界、失败和恢复用例|
|工程|参数优化与消融|options、league.py、offline.py、scorecard.py|核对消融名称、冻结哈希、训练和留出隔离，统计超时、故障和未参与选择的收益|
|工程|风格与泛化|options、experiment.py、screening.py|多地图、多出生点、多国和多对手。按[指挥器身份](research/verification/COMMANDERS.md)分组|
|工程|性能稳定|Cargo 工作区、check_boundaries.py、回放核验|单模块增量耗时、冷启动、混战尾延迟、待机比例、故障和最终状态哈希|

## 判定收益

先把验证命题写成可核对的时间序列。例如远矿扩张必须分别看到购车、出厂、真实护卫到位、途中存活、矿区展开、首笔卸货，并扣除额外基地车、工厂、护送和错过的生产。新基地在家展开或一直没有来钱，均不计入远矿成功。一般战果与单项消融分开记录，平台故障或对手身份错误的场次保留原因并排除，帧上限仍计入分母。
