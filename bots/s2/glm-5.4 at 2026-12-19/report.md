# RA Arena 第二赛季 · 准备阶段报告：规则建模、数学分析与仿真（指导后续 C++ Bot）

> 作者：未来的你（同型号模型，无上下文）。本报告是上半场唯一提交物，力求自包含：所有数字均由 Julia 1.11（仅标准库）对 `ini/rulesmd.ini` + 四个模式覆盖 INI 解析计算得到；脚本清单见 §9，子代理完整结论文档作为附录 A–F 附于文末。
> 游戏时钟换算：**15 逻辑帧/秒，900 帧 = 1 分钟**。货币单位 cr。`κ = 0.567 帧/cr`（建造时间系数，见 §2.1，不确定区间 0.51~0.63，所有"时间"结论随 κ 线性缩放）。
>
> **阅读指南**：§0–§8 是面向 Bot 开发的可直接执行结论（约 260 行）；§9–§10 是复现方式与待验证预测。附录 A–F 是六位子代理的完整结论文档（含全部表格与计算过程：A 经济、B 四模式科技树与禁用表、C 建造顺序仿真、D 战斗效能/防御/超武、E 国家评分、F 协议与工程约束），附录 G 是共享 Julia 解析模块源码。**可信度提示**：规则数值（cost/伤害/Verses/前置/禁用）直接来自 INI，可信度高；时间与收入结论依赖 κ、t_b（采集每包耗时）、矿距 d 等参数，属"量级正确、需对局校准"；战斗仿真是无精度/无微操的简化模型，只采信方向性结论（胜率 ≥95%）。
> **韩国专属注意**：`ORCA`（Intruder）`ForbiddenHouses=Alliance`，韩国只能造黑鹰 BEAG，不能造 Intruder；`AMRADR` 仅美国（`RequiredHouses=Americans`），韩国雷达为 `GAAIRC`（`ForbiddenHouses=Americans`）。

---

## 0. 结论速览（TL;DR）

| 项目 | 结论 |
|---|---|
| **国家** | **韩国（Alliance，国家编号 1）**。`bot.json` sides 声明 Alliance/韩国。核心理由：黑鹰战机 BEAG 在**四种模式全部可造**（meat 只禁 ORCA/ZEP/JUMPJET，naval 只禁 ORCA/ZEP/SHAD/JUMPJET，均漏禁 BEAG），200 伤害、对全部 11 类装甲 100%（special_1 75%），仅需雷达；同时拥有盟军海军（Destroyer/Aegis/Carrier/Dolphin）与 battle/mw 的完整盟军科技树。量化：四模式等权综合分 0.882（第 1），权重 ±50% 的 10 组情景全部第 1（附录 E）。备选：伊拉克（苏联经济+Desolator 克步兵，meat 强、海军弱）、俄国（磁能坦克在 naval 未被禁）。 |
| 经济 | 矿车收入 R(d)=60·B·v/(B·t_b+travel+t_u+w)：苏联 War Miner(40 包) d=10 时 1154 cr/min，盟军 Chrono Miner(20 包，回程瞬移) 968 cr/min；最优 **2 车/精炼厂**；精炼厂 2000 cr 约 3.0~3.3 min 回本；巨富无采矿，油井 = 占领 +1000 后 180 cr/min/井。 |
| 建造 | T = κ·Cost·BuildTimeMultiplier 帧（κ=0.567）；电厂 800→30 s，精炼厂 2000→76 s，战工厂 2000→76 s，Grizzly 700×1.5→40 s。第 2 座同类工厂使该队列生产时间 ×0.8（MultipleFactory=0.8）。缺电按缺口比例减速。 |
| 兵种 | 等预算蒙特卡洛（2000 次）：Rhino 对 Grizzly 胜率 96%；Tank Destroyer 对 Tesla Tank 100%；部署 GI 对 Rhino 100%；Flak Track 对 GI 100%；Apocalypse 对 Rhino 100%；潜艇对 Destroyer 100%；Dolphin 对 Typhoon 92%。成本效能指数 √(EHP·DPS)/1000cr 的头部：Conscript、GI、GGI、BEAG、TTNK、TNKD、Rhino（§4）。 |
| 模式 | battle：全科技+超武，双精炼厂开局首坦克≈5:20（κ 名义）；meat：无 MCV/实验室/船厂/超武/大部分空军，兵营→单精炼厂→战工厂，首坦克≈4:00；naval：禁三族主战坦克与常规空军但保留实验室/船厂，纯海军速船首舰≈3:00；mw：无矿车无精炼厂，兵营→工程师占井→战工厂（前置只需兵营），首坦克≈2:45。 |

---

## 1. 赛制、地图与工程约束（对建模的硬边界）

- 正式赛参数：`rules: full`（基地车开局，unitCount=0）、`startingCredits: 10000`、`shortGame: true`（失去全部建筑即出局 → 必须保住至少一栋建筑；mcvRedeploy=true 允许建造厂打包再展开）、`crates: false`（无箱子，无意外收入）、`superweapons: true`（但 meat/naval 的覆盖 INI 禁用了全部超武建筑）。
- 地图/模式：冰天雪地 XMP32S8（yr:battle 标准对战）、埃及之旅 TOUROFEGYPT（yr:meatgrind 生死斗）、海啸 XTsunami（yr:navalwar 海战）、深水炸弹 XMP10S4（yr:megawealth 巨富）。**无地图文件**：矿位、油井、水域必须在对局中用 `terrain`/`exploredTerrain`/`neutralBuildings` 实时发现；地图尺寸在 `matchInfo.map.width/height/theater`。
- 协议（docs/bot-protocol.md、examples/cpp-sdk/arena.toml）：每 **16 逻辑帧**决策一次（≈1.07 s 游戏时间）；CPU 预算 600 ms/步，但 VERA 即时期限 = intervalFrames×22 ms = **352 ms**，端到端目标 ≤300 ms；默认 256 MiB 内存、单进程（pids.max=1，不要用线程/子进程）；只能读取本席观测（visibility=current_seat）；每局独立无状态沙箱（不可跨局读写文件，所有记忆放进程内存，换局清空）。
- 每步最多 128 条指令；`actionId` 与 `actionIds` 互斥；同一通道（object/category/wall/target/seat）不得重复；`tick` 必须等于当前观测 tick；对象别名与候选动作 ID 只在本次观测有效；回复 ≤16 KiB（log 计入）；观测 ≤1 MiB；坐标 0~511；请求 ID ≤96 字符。
- 运行时可读 `matchInfo.typeRules[]`（code、access ∈ {allowed,banned,unknown}、price、**buildFrames**、prerequisites、factories、power、techLevel、buildLimit）、`matchInfo.mode.id`（四种模式字符串）、`initialOptions`（startingCredits/unitCount/techLevel/superWeapons/mcvRedeploy/shortGame）。**用 buildFrames 在线校准 κ**（见 §2.1）。
- 动作类别：`produce/hold/resume/cancel/place`（生产；建筑造好需 `place` 且守卫 queue_ready）、`move/attack_move/march/attack_march[_path]/harvest/force_attack/attack/capture/engineer_repair/garrison/board/repair/repair_vehicle/deploy/undeploy/sell/power_toggle/set_rally/primary_factory/superweapon` 等。避免清单：wrong_tick、too_many、unauthorized、duplicate_channel、single_null、both_order_fields（详见附录 F）。

---

## 2. 规则模型（可直接写进 Bot 的公式与常数）

### 2.1 建造时间
- 规则：`[General] BuildSpeed=0.7`（"minutes to produce a 1000 credit cost item"），单位可带 `BuildTimeMultiplier`（如 Grizzly `MTNK` 1.5、Prism 1.2 等，解析时读取）。
- 模型：**T_frames = κ · Cost · BuildTimeMultiplier，κ = 0.9 × 0.7 × 900/1000 = 0.567**。其中 0.9 为引擎隐因子（不确定，故 κ∈[0.51,0.63]）。校准方法：首步读取 `typeRules[i].buildFrames`（"base_logic_frames"）与 price，若 `buildFrames/price/BTM` 稳定给出 κ̂，则后续所有时间预测乘 κ̂/0.567。
- 例（κ=0.567）：电厂 800→453.6 帧 30.2 s；苏/尤电厂 600→22.7 s；兵营 500→18.9 s；精炼厂 2000→75.6 s；战工厂 2000→75.6 s；雷达 1000→37.8 s；实验室 2000→75.6 s；Grizzly 700×1.5=595 帧 39.7 s；Rhino 900→510 帧 34 s；IFV 600→340 帧 22.7 s；GI 200→113 帧 7.6 s；Conscript 100→57 帧 3.8 s；工程师 500→284 帧 18.9 s。

### 2.2 队列与并行
- 建筑队列（Building，建造厂）**串行**且需放置后才能开始下一项；兵营（Infantry）、战工厂（Vehicle，海军同为 Vehicle 类工厂但为独立队列）、机场（Aircraft）各自**并行**推进；每条队列按帧连续投入资金，资金不足则暂停（低电另算）。
- `MultipleFactory=0.8`：同类第 2 座工厂使该类生产时间 ×0.8（吞吐 ×1.25），第 3 座 ×0.64。
- `MaximumQueuedObjects=29`；低电力：`LowPowerPenaltyModifier=1` → 生产速度 ×(1−缺口比例)（缺口 20% → 时间 ×1.25）。
- 出售退款 `RefundPercent=50%`；维修 `RepairPercent=15%`、`RepairRate=.016 min`、`RepairStep=8 HP`（1000 HP 建筑满修 300 cr、约 120 s）。

### 2.3 电力（开局平衡， battle）
| 阵营 | 建造厂 | 电厂 | 兵营 | 精炼厂 | 战工厂 | 雷达 | 实验室 |
|---|---|---|---|---|---|---|---|
| 盟军 | GACNST | GAPOWR +200 (800 cr) | GAPILE −10 | GAREFN −50 | GAWEAP −25 | GAAIRC −50 | GATECH −100 |
| 苏联 | NACNST | NAPOWR +150 (600) | NAHAND −10 | NAREFN −50 | NAWEAP −25 | NARADR −50 | NATECH −100 |
| 尤里 | YACNST | YAPOWR +150 (600) | YABRCK −10 | YAREFN 0 (1750) | YAWEAP −25 | NAPSIS −50 | YATECH −100 |

开局"电厂+兵营+精炼厂+战工厂"：盟军净 +115，苏联 +15，尤里 +65。苏联在加雷达（−50）后即为负 → **苏联第 2 座电厂应在雷达之前**（附录 D 推荐序列已含）。

### 2.4 经济常数（全部来自 ini）
- 矿石 `Riparius Value=25 cr/包`，宝石 `Cruentus Value=50`；`GrowthPercentage=.06`、`SpreadPercentage=.06`、`GrowthRate=5 min`（巨富覆盖为 0/0）。
- 矿车：`HARV` War Miner 1400 cr/1000 HP/40 包/Speed 4/自带 20mm 机枪；`CMIN` Chrono Miner 1400/1000/20 包/Teleporter=yes（回程瞬移）；`SMIN` Slave Miner 1750/2000 HP/20 包/就地精炼。精炼厂 `NumberOfDocks=1`、`FreeUnit=矿车`、`Storage=200`；`HarvestersPerRefinery=2,2,1`；`PurifierBonus=.25`（盟军矿石净化器）。
- 油井 `CAOILD`：`ProduceCashStartup=1000`，`ProduceCashAmount=20`，`ProduceCashDelay=100 帧` → **180 cr/min/井**；需工程师占领（`NeedsEngineer=yes`），不可出售。
- 巨富前置改写：`NAWEAP←NAHAND`、`GAWEAP←GAPILE`、`NAYARD/GAYARD←POWER`、`NARADR←NAHAND`、`GAAIRC/AMRADR←GAPILE`、`NAINDP←NATECH`、`NAPSIS/YAWEAP/YAYARD←YA*` → **精炼厂被跳过**，兵营后即可出战工厂/船厂/雷达。

---

## 3. 经济模型与仿真

### 3.1 矿车循环（battle/meat/naval）
变量：容量 B 包、每包价值 v=25、采集每包耗时 t_b（引擎硬编码，取 0.55 s，区间 0.4~0.8）、单程距离 d 格、车速 s=Speed/4 格/秒、卸货 t_u=10 s、排队 w。
公式：**R(d) = 60·B·v / (B·t_b + travel + t_u + w)**，HARV travel=2d/s，CMIN travel=d/s。

| d（格） | HARV 周期/收入 (s, cr/min) | CMIN 周期/收入 | 蒙特卡洛 HARV 均值[P10,P90] | 蒙特卡洛 CMIN |
|---:|---|---|---|---|
| 5 | 42.0 / 1429 | 26.0 / 1154 | 1361 [1161,1593] | 1099 [943,1280] |
| 10 | 52.0 / 1154 | 31.0 / 968 | 1110 [962,1278] | 929 [808,1065] |
| 15 | 62.0 / 968 | 36.0 / 833 | 938 [815,1076] | 805 [704,917] |
| 20 | 72.0 / 833 | 41.0 / 732 | 812 [706,932] | 710 [623,808] |
| 30 | 92.0 / 652 | 51.0 / 588 | 641 [555,739] | 575 [503,656] |

尤里 SMIN（5 奴隶并行、无行驶）上限约 2459 cr/min，单流保守值 1429。**矿距从 10 格缩到 5 格收入 +24%** → 把精炼厂贴近矿田是纯收益。

### 3.2 精炼厂排队（M/D/1 固定点，1 dock）与最优矿车数
HARV，d=10：n=1 → 1154 cr/min；n=2 → 2187（第 2 车边际 +1033，回本 81 s）；n=3 → 3133（边际 +945，89 s）；n=4 → 3911（边际 +779，108 s）；n=6 → 4880（边际 +392，215 s）。CMIN：n=2 → 1626（边际 +658，回本 128 s）。**结论：2 辆/精炼厂（1 免费 + 1 自购）最优；≥4 边际明显衰减。**

### 3.3 回本时间
| 项目 | 成本 | 增量收入 | 稳态回本 | 下单→回本（含建造） |
|---|---:|---:|---:|---:|
| NAREFN+赠送 HARV | 2000 | 1154 | 104 s | 180 s（3.0 min） |
| GAREFN+赠送 CMIN | 2000 | 968 | 124 s | 200 s（3.3 min） |
| YAREFN+SMIN | 1750 | 2459(上限) | 43 s | 119 s |
| 额外 HARV | 1400 | +1033 | 81 s | 134 s |
| 额外 CMIN | 1400 | +658 | 128 s | 181 s |

### 3.4 矿石再生与矿田寿命
dN/dt = rN − q，r = ln(1.06)/5 = 0.01165/min（倍增 59.5 min）。初始 3000 包（75000 cr）的矿田：2 辆 HARV（q=87.5 包/min）无增长 34.3 min 采完，有增长 **43.8 min、累计 95753 cr（+27.7%）**；q ≤ 72 包/min（1800 cr/min）可长期持续。**含义：单块矿田支撑约 40 分钟双车开采；长局需扩张到第二矿田（但 meat 不能造 MCV）。**

### 3.5 巨富模式总预算
Gross(t) = 10000 + 1000k + 180k·t（k 口井，t 分钟）。k=3：10/20/30 min 总资金 18400/23800/29200；k=6：26800/37600/48400。工程师 500 cr 占井：占领瞬间 +1000（净 +500），回本≈0（不计启动金 2.78 min）。**资本保全：维修 15% ≪ 重建 100%；出售 50%。**

---

## 4. 战斗效能模型与仿真

### 4.1 指标
对装甲类 a：EHP_a = Strength / Verses(敌方典型弹头, a)；DPS_a = Damage·Burst·Verses(弹头,a)/ROF·15；成本效能指数 I_a = √(EHP_a·DPS_a)/1000 cr（Lanchester 平方律单项计分）；生产效能 = √(EHP·DPS)/buildframes。

### 4.2 关键弹头 Verses（none/flak/plate/wood/light/heavy/steel/concrete/…）
- `SA`（M60 等）：100/80/80/50/25/25/75/50/25/100/100
- `AP`（105mm、120mm、ATGUN）：对 heavy 100%（见附录 D 完整表）
- `ORCAAP`（黑鹰 Maverick2）：100% 全部（special_1 75%）
- `UltraAP`（德国 SABOT）：对 heavy 100%、light 40%、步兵 2%
- `HollowPoint`（狙击 AWP）：步兵 200/100、装甲 1%
- `Electric`（磁能 TankBolt）：heavy/light 100%、steel 50%
- `TerrorBombWH`（恐怖分子）：步兵 150、建筑 steel 100/concrete 150
- `DemobombWH`（自爆卡车，CellSpread 8）：建筑 80~150%

### 4.3 等预算随机对决（2000 次蒙特卡洛，15 帧/步，含射程先手）
| 对局 | 预算 | 数量 | 胜率 | 剩余 |
|---|---:|---|---|---|
| Grizzly vs Rhino | 6300 | 9/7 | 3.6% / **96.4%** | 22% |
| Grizzly vs Tank Destroyer | 6300 | 9/7 | 0% / **100%** | 58% |
| Rhino vs Tesla Tank | 3600 | 4/3 | **100%** / 0% | 75% |
| Tesla Tank vs Tank Destroyer | 3600 | 3/4 | 0% / **100%** | 92% |
| IFV vs Rhino | 5400 | 9/6 | 0% / **100%** | 83% |
| Gattling vs Grizzly | 4200 | 7/6 | 14% / 86% | 15% |
| GI vs Conscript | 5000 | 25/50 | 0% / **100%** | 85% |
| 部署 GI vs Rhino | 5400 | 27/6 | **100%** / 0% | 91% |
| Flak Track vs GI | 5000 | 10/25 | **100%** / 0% | 75% |
| Terror Drone vs Rhino | 4500 | 9/5 | 0% / **100%** | 67% |
| Robot Tank vs Rhino | 5400 | 9/6 | 0% / **100%** | 45% |
| Apocalypse vs Rhino | 31500 | 18/35 | **100%** / 0% | 20% |
| Destroyer vs Typhoon Sub | 5000 | 5/5 | 0% / **100%** | 67% |
| Sea Scorpion vs Destroyer | 6000 | 10/6 | 0% / **100%** | 64% |
| Aegis vs Dreadnought | 6000 | 5/3 | 0% / **100%** | 100% |
| Boomer vs Destroyer | 6000 | 3/6 | **100%** / 0% | 53% |
| Dolphin vs Typhoon | 5000 | 10/5 | **92%** / 8% | 20% |

要点：**苏联主战坦克 Rhino 压制盟军 Grizzly/IFV/加特林/机器人/恐怖机器人**；盟军反坦克答案是**部署的 GI/GGI（反装甲导弹）与德国坦克杀手**；海军中**潜艇对水面舰有硬克制**，Dolphin 是反潜性价比单位，Aegis 纯防空。模型局限：未建模命中精度、弹道飞行、超杀转移、微操，故以"胜率≥95%"的方向性结论为准。

### 4.4 成本效能排名（battle，I=√(EHP·DPS)/1000 cr）
- 对重装甲：Conscript 335 > Initiate 250 > Shock Trooper 208 > **Black Eagle 204** > GGI 194 > GI 188 > Intruder 153 > Tank Destroyer 126。
- 对步兵：**Black Eagle 408** > Kirov 387 > Dreadnought 360 > Conscript 356 > Gattling 331 > Intruder 306 > Sea Scorpion 303 > Dolphin 245。
- 对建筑：Conscript 530 > Initiate 395 > GI 296 > **Black Eagle 204** > Flak Trooper 173 > Kirov 170。
（步兵指数偏高是因 EHP 按 none 装甲被 AP 弹头低效计算，实际怕机枪/火炮/碾压；黑鹰在三类目标均进前 4，是**唯一"全目标高效"的单位**。）

### 4.5 防御建筑
Pillbox/Sentry 指数 133/1000 cr（最便宜高效对地）；Gattling Cannon 对空 290/1000 cr；3 辆 Grizzly 拆 Pillbox 约 19 s。Tesla/Prism（1500 cr、−75 电）在 meat 被禁；Grand Cannon（法国 2000 cr、射程 15）四模式可造。**结论：防御只做"点"（矿车/精炼厂旁 1~2 座 Pillbox/Sentry + 对空 1 座），不做"线"。**

### 4.6 超级武器（仅 battle/mw 可用）
RechargeTime：核弹 10 min、闪电风暴 10、铁幕 5、超时空 7、心灵支配 10、基因突变 ?、美国伞兵 4（8×GI）。建筑 5000 cr/−200 电（铁幕/超时空/基因 2500）。核弹 `AtomDamage=1000` 中心、辐射 2000 单位；对 10 辆 Rhino 集群期望毁伤 3373/9000 cr（37.5%）。首次就绪：核弹/闪电 ≈1095/1103 s，铁幕 ≈701 s（κ 名义、无干扰）。**启示：铁幕（2500 cr、5 min 充能、750 帧无敌）性价比最高；核弹要 20 分钟后才可能首发射。**

---

## 5. 国家选择：韩国（Alliance，编号 1）

评分模型（附录 E）：S(c,m) = 0.3·专属资产效能 E1 + 0.2·经济 E2 + 0.25·科技完整度 E3 + 0.25·防御/反制 E4，四模式等权。

| 排名 | 国家 | 总分 | battle | meat | naval | mw | 关键专属 |
|---:|---|---:|---|---|---|---|---|
| **1** | **韩国 Alliance** | **0.882** | 2 | 1 | 1 | 2 | 黑鹰 BEAG（四模式可造） |
| 2 | 尤里 | 0.836 | 1 | 3 | 4 | 1 | 整阵营；naval 失去 Lasher/Magnetron/Disk |
| 3 | 法国 | 0.805 | 3 | 5 | 2 | 3 | 巨炮 GTGCAN（四模式可造） |
| 4 | 伊拉克 | 0.783 | — | — | — | — | Desolator（克步兵/矿车） |
| 5 | 美国 | 0.765 | — | — | — | — | 伞兵 8×GI/4 min（AMRADR） |

已核实 `[Countries]` 中所有被动加成（CostUnitsMult、BuildTimeDefensesMult、SpeedUnitsMult、IncomeMult、Veteran*）**全部被注释、不生效**；国家差异仅来自专属单位/建筑。

选择韩国的理由（规则层面，稳定）：
1. **黑鹰 BEAG**：1200 cr，200 HP，light，`Maverick2` 200 伤害 / ROF 10 / 射程 6 / `Ammo=1`，`ORCAAP` 全装甲 100%，`Prerequisite=RADAR`（GAAIRC 1000 cr，4 个停机位，−50 电）。meat/naval 的覆盖文件漏禁 → **在对手没有空军的模式里，韩国仍有空军**。反制：敌方防空（苏 FLAKT/HTK/NAFLAK、盟 IFV/NASAM、尤 YTNK/YAGGUN）；黑鹰对 AA 单位需评估后出击。
2. **海军**：盟军 Destroyer/Aegis/Carrier/Dolphin 体系评分 1.092（苏 0.42、尤 0.61 级别），naval 模式下与黑鹰协同（黑鹰反舰 200×100% 对 heavy：3 发击沉 600 HP 驱逐舰）。
3. **battle/mw 完整盟军科技**：Mirage/Prism/Battle Fortress/Robot/Carrier/Chrono；mw 无采矿劣势被抹平（阵营经济相同）。
4. 风险与对策：①盟军矿车 20 包 → 早期收入比苏联低 16%，用"双精炼厂 + 每厂 2 车 + 贴矿放置"弥补；②meat 失去实验室 → 依靠 Grizzly+IFV+部署 GI/GGI+黑鹰，避免与 Rhino 正面坦克战（§4.3）；③黑鹰需机场与雷达 → 雷达（−50 电）与机场（−50 电）前先补电厂。

---

## 6. 四模式规则分析与策略

| 维度 | battle 冰天雪地 | meat 埃及之旅 | naval 海啸 | mw 深水炸弹 |
|---|---|---|---|---|
| 禁用（TechLevel=11） | 无 | 45 项直接禁 + 14 项间接不可达：MCV(AMCV/SMCV/PCV)、三族实验室、三族船厂、Tesla/Prism/心灵塔/Gap/克隆/核反应堆/净化器、超武全部；单位 APOC/MGTK/V3/SREF/BFRT/SCHP/ORCA/ZEP/JUMPJET/CLEG/TELE/MIND/DISK/CAOS/YURIPR/GHOST(SEAL)/SPY/YURI/IVAN/TANY/BORIS（完整表见附录 B） | 23 项：MTNK/HTNK/LTNK/APOC/MGTK/V3/SREF、JUMPJET/ZEP/SHAD/ORCA、CLEG/TELE/MIND/DISK/CAOS/SCHP、超武全部 | 7 项：HARV/CMIN/SMIN、GAREFN/NAREFN/YAREFN、GAOREP；矿石不生长 |
| 保留的关键 | 全部 | 雷达 GAAIRC/NARADR、NASAM/NAFLAK（TechLevel=10，房间默认 TechLevel=10 可造）、Grizzly/Rhino/Lasher、TTNK/TNKD、DESO/TERROR/DTRUCK/SNIPE、**BEAG/SHAD**、Grand Cannon（BFRT 已禁） | 实验室、船厂、海军全部、TTNK/TNKD/YTNK/ROBO/FV/HTK/DRON、BFRT、**BEAG**、Tesla/Prism/Grand Cannon | 全科技（无采矿）：战工厂只需兵营、船厂只需电厂 |
| 经济 | 常规采矿 | 常规采矿 | 常规采矿 | 10000 + 油井（1000+180/min） |
| 超武 | 全开 | 全禁 | 全禁 | 全开（可造） |
| 核心兵种（韩） | Grizzly→Mirage/Prism、BFRT、GGI 部署、BEAG、超时空/闪电 | Grizzly+IFV+GGI（部署）+BEAG； Pillbox/Sentry 防御；不与 Rhino 换坦克 | Destroyer+Dolphin 反潜、Aegis 防空、BEAG 反舰、陆上 GGI/IFV 防守 | 同 battle，资金有限 → 维修优先、不出超武（5000 cr 不划算） |
| 进攻时机 | 8~10 分钟第一波（≥6 辆坦克+4 架黑鹰） | 持续消耗、步兵/坦克混合、黑鹰点杀 | 首舰 3:00，5:00 时 4 艘即压制对手船厂 | 2:45 首坦克，用 10k 初始资金打"短局"节奏 |

补充：meat 不能造新 MCV → 建造厂是唯一基地；shortGame 下**建造厂被拆=出局**，兵营/电厂任一建筑存活亦不算出局（"最后一栋建筑"），所以 2~3 栋分散的低价值建筑是保险。

---

## 7. 开局建造序列（Julia 逐帧仿真，κ=0.567，矿距 d≈10，含资金/电力/队列约束）

### 7.1 battle（推荐双精炼厂，盟军/韩国）
| 时间 | 项目 | 累计建筑花费 | 完成后现金 | 净电 |
|---|---|---:|---:|---:|
| 0:33 | GAPOWR | 800 | 9200 | 200 |
| 1:49 | GAREFN | 2800 | 7200 | 150 |
| 2:08 | GAPILE | 3300 | 6700 | 140 |
| 3:23 | GAREFN | 5300 | 5700 | 90 |
| 4:39 | GAWEAP | 7300 | 5700 | 65 |
| 5:09 | GAPOWR ×2 | 8100 | 5366 | 265 |
| 5:47 | GAAIRC | 9100 | 4700 | 215 |
| 7:03 | GATECH | 11100 | 3368 | 115 |
生产检查点：首辆 Grizzly **5:19**，之后每 ≈39 s 一辆；10 min 8 辆、现金 ≈5.7k、J8=7358。单精炼厂开局首坦克 4:03 但 10 min 少 1 辆且现金少 ≈2.3k；束搜索最优为 3 精炼厂（J8 12589）但首坦克推迟到 6:34 → **对 Bot 推荐双精炼厂（稳健）**。战车队列：前 2 辆后插入 1 辆 CMIN（第 2 精炼厂各 2 车）。

### 7.2 meat（兵营优先，单精炼厂）
盟军：0:33 电厂 → 0:52 兵营 → 2:08 精炼厂 → 3:23 战工厂；首名 GI 1:00、第 12 名 2:23、首坦克 4:03、第 6 辆 7:22。苏联对应 4:00/7:41。**Bot 指引：兵营好后持续出 GI/GGI 交替（GGI 反装甲），战工厂好后 Grizzly+IFV，GAAIRC 后 2~4 架黑鹰。**

### 7.3 naval（纯海军速船）
盟军：0:33 电厂 → 1:49 精炼厂 → 2:27 船厂；首艘 Destroyer **3:04**，第 2/3 艘 3:42/4:20；10 min 11 艘。苏联 2:57 首艇、10 min 12 艘。先造战工厂会推迟首舰 1:35。**Bot 指引：海战先船厂，生产 Destroyer 为主 + 每 3 艘配 1 Dolphin（反潜）+ 1 Aegis（防空，若敌方有黑鹰/基洛夫）；矿车照常；陆上只留 GGI 部署守精炼厂。**

### 7.4 mw（k=3 口井）
盟军：0:33 电厂 → 0:52 兵营 → 1:11/1:30/1:49 三名工程师 → 占 3 井（+3000）→ 2:08 战工厂（只需兵营）；首坦克 **2:47**，20 min 25 辆、井收入 12900。苏联 2:44/20 辆。**Bot 指引：工程师是最高 ROI（500→1000 立即）；优先抢离双方等距的井；不造精炼厂/矿车/超武（5000 cr ≈ 整局 25% 预算）。**

### 7.5 稳态资金分配（LP/比值贪心）
收入 ≤2645（盟）/2808（苏）cr/min 时，全部资金投战车队列边际战力最高；2000 cr/min 时战车队列满载后剩余 ≈400~780 cr/min 给步兵；建筑队列仅在收入更高或投资回收期 <3.6 min（精炼厂）时才有正收益。

---

## 8. 面向 Bot 开发的落地指导

### 8.1 启动与配置
1. `ready` 后首步解析 `matchInfo.mode.id` → 选择 profile（battle/meat/naval/mew）；缓存 `typeRules`（access=allowed 的集合即"本模式科技树"），拒绝 access=banned；用 `buildFrames/price` 校准 κ̂。
2. 无状态：所有状态（建造序列进度、矿车编号、侦察记忆、敌军估计）在进程内存；换局/新 matchInfo 全量快照（无 baseRevision）时清空。

### 8.2 顶层状态机（每 16 帧一次，≤300 ms）
`OPENING`（执行 §7 序列，建筑造好立刻 `place`，贴矿放精炼厂、贴建造厂放其他）→ `EXPAND`（第 2 精炼厂/矿车补到 2/厂、电厂保正电力）→ `ARMY`（战车队列永不空：Grizzly/Mirage + IFV；兵营队列 GGI/GI 交替；机场 2~4 黑鹰）→ `ATTACK`（部队价值 ≥ 阈值或敌方暴露弱点：黑鹰点杀矿车/防御；主力 attack_march 到敌方建造厂）→ `DEFEND`（基地/矿车受袭时回防；敌军价值 > 己方 1.5 倍时退守 Pillbox 后）。superweapons：battle/mw 下铁幕优先（2500），计时用 `superweaponTimers`，敌方计时 `enemySuperweaponTimers` 用于分散部队。

### 8.3 检查点（到点未达 = 偏慢，单位 min:s，κ 名义）
- battle：1:50 首精炼厂；3:25 双精炼+兵营；4:45 战工厂；5:25 首坦克；7:05 实验室且电 ≥0；10:00 ≥8 辆坦克。
- meat：0:55 兵营；3:30 战工厂；4:05 首坦克；7:30 前 6 辆；2:25 前 12 步兵。
- naval：2:35 前船厂；3:10 前首舰；5:00 4 艘；10:00 ≥11 艘。
- mw：0:50 兵营；1:15 首名工程师出发占井；2:10 战工厂；2:50 首坦克；5:00 ≥4 辆；20:00 ≥20 辆。

### 8.4 工程红线
- 每步指令 ≤128；同通道不重复；`tick` 用当前观测值；不混用 actionId/actionIds；log 精简（≤16 KiB）。
- 单线程、≤256 MiB；禁止文件/网络；地图 ≤512×512 用位图/紧凑数组；避免每步全量拷贝观测。
- `place` 失败重试 ≤3 次后换位置（`MaximumBuildingPlacementFailures=3`，PlacementDelay 45 帧）。
- 矿车：`harvest` 指向矿格；2 车归 1 厂；精炼厂被毁时立刻切换目标厂；矿田枯竭（>40 min）切换远矿。

---

## 9. Julia 源码与复现
全部脚本仅依赖 Julia 1.11 标准库；核心解析模块 `RA2.jl`（附录 G 全文）提供 `merge_rules(mode)`、`alltypes(R)`、`buildframes(t)`、`eco(R)`、`weapon(R,id)`、`verses(R,wh)`。

| 文件 | 作用 | 关键输出 |
|---|---|---|
| work/extract.jl | 导出四模式全部类型与 DPS 表 | data/types_buildable.csv、types_all.csv |
| work/agents/econ/econ_model.jl | 矿车循环/蒙特卡洛/排队/回本/矿田/油井/建造时间 | results.txt |
| work/agents/combat/{stats,defense,lanchester,montecarlo,superweapons}.jl | 成本效能、防御、Lanchester、随机对决、超武 | efficiency_*.csv、montecarlo.csv、superweapons.csv |
| work/agents/modes/{modes,fragments,assemble,verify}.jl | 四模式可造清单、禁用表、前置 DAG、国家矩阵 | 各 CSV/MD |
| work/agents/buildorder/{sim,experiments,lp}.jl | 逐帧生产仿真器、三开局对比、束搜索、LP | curve_*.csv、experiment_out.txt |
| work/agents/country/country_analysis.jl | 国家评分与敏感性 | results.txt |

复现：`cd /workspace/work && julia extract.jl && julia agents/econ/econ_model.jl && julia agents/buildorder/experiments.jl && julia agents/country/country_analysis.jl`。

## 10. 可通过对局验证的预测（后续阶段逐条核对并回填）
1. 建造时间：若 `buildFrames(Grizzly)=595±30` 则 κ=0.567 成立；否则用 κ̂ 重标定所有检查点。
2. 双精炼厂方 5:00 现金比单精炼厂多 ≈2300（盟）/2500（苏），首坦克晚 ≈75 s。
3. d=10 时单辆 War Miner 60 s 内应带回 ≈1000~1200 cr；Chrono Miner ≈900~1000 cr。
4. meat 中韩国 GAAIRC 后可 produce BEAG（typeRules.access=allowed）；若 banned，则改用 §6 的无空军方案。
5. naval 中 TNKD/TTNK/YTNK/ROBO/BFRT 均 allowed，MTNK/HTNK/LTNK banned。
6. mw 中 GAREFN/HARV banned；GAWEAP 的 prerequisites 不含 PROC；占井后现金立即 +1000，每 100 帧 +20。
7. 等预算 Rhino 部队对 Grizzly 部队胜率 >90%；部署 GGI 混编可反制 Rhino。
8. 黑鹰对 Pillbox/矿车/驱逐舰的点杀效率：每架每趟 200 伤害（受 AA 影响显著）。

---

## 附录 A：经济模型完整结论文档（econ 子代理）

# RA Arena 经济模型 findings（rulesmd.ini + 四模式覆盖）

复现：`cd /workspace/work/agents/econ && /usr/local/bin/julia econ_model.jl > results.txt`。
代码：`econ_model.jl`；完整输出：`results.txt`。规则来自 `/workspace/ini/rulesmd.ini` 与 `MPBattleMD.ini`（battle）、`MPMWMD.ini`（mw）；battle 覆盖仅含 `AlliesAllowed=yes`，经济常数与 rulesmd 相同。所有秒/帧/分钟换算：15 帧/秒，900 帧/分钟。

## 0. 关键假设（先说明，避免把模型当引擎源码）

1. 每包（bail）为 1 个 Storage 单位；`General` 注释明确 `Storage=number of 'bails'`。标准 ore 每包 `v=25 cr`；gems `v=50 cr`。主表按 ore 计算。
2. 采集每包耗时 `t_b` 引擎硬编码、规则文件不暴露：基准 `0.55 s/包`，区间 `0.4~0.8 s/包`。
3. 卸完一整车 `t_u=10 s`；`Speed=4` 映射为 `s=1.0 格/s`（`s=Speed/4`）。距离 `d` 为矿区到精炼厂单程格数。
4. War Miner：`B=40`，往返 `2d/s`；Chrono Miner：`B=20`，回程瞬移，只计去程 `d/s`；Slave Miner：`B=20`、5 个奴隶并行（`SlavesNumber=5`）、就地精炼 `d=0`，保留一个 10 s 的沉积/精炼周期 `t_u`。因此 SMIN 的 `t_harvest=20*t_b/5=2.2 s`，满包 500 cr。若把 SMIN 误当单流（不分 5 奴隶），基准为 `500/(20*0.55+10)=1428.6 cr/min`，作为保守敏感性一并给出。
5. 单车孤立收入取 `w=0`；排队等待 `w=Wq` 在 §3 单独建模。`PurifierBonus`、`AIVirtualPurifiers` 不进入基础单车表（AI 虚拟加成不是人类玩家收入）。
6. 回本时间均为“稳态收入/成本”的简单回收期；另单列名义建造时间，给出“下单→回本”值。未计采矿路上的战斗损失、倒矿路线绕行、Chrono 传送延迟、矿田多车争抢同一矿包。
7. mw 无矿可采：`Riparius/Cruentus/Vinifera/Aboreus.GrowthPercentage=0`、`SpreadPercentage=0`，且 `HARV/CMIN/SMIN/GAREFN/NAREFN/YAREFN/GAOREP.TechLevel=11`（不可建造）。油井是唯一持续收入。

## 1. 规则常数核实（section.key = value）

### 1.1 四种矿（`[Tiberiums]` 列表：`0=Riparius, 1=Cruentus, 2=Vinifera, 3=Aboreus`）

| section.key | Value (cr/bail) | Growth | GrowthPercentage | Spread | SpreadPercentage | mw 覆盖 |
|---|---:|---:|---:|---:|---:|---|
| Riparius.Value / Growth / GrowthPercentage / Spread / SpreadPercentage | 25 | 2200 | .06（6%/5min） | 2200 | .06 | GrowthPercentage=0, SpreadPercentage=0 |
| Cruentus.* | 50 | 10000 | 0 | 10000 | 0 | 0 / 0 |
| Vinifera.* | 25 | 2200 | .06 | 2200 | .06 | 0 / 0 |
| Aboreus.* | 25 | 2200 | .06 | 2200 | .06 | 0 / 0 |

注：`General.GrowthRate=5`（分钟/次）；`Riparius.Growth=2200`、`Spread=2200` 为引擎原始速率字段，简化模型只用 `GrowthPercentage=6%` 与 `GrowthRate=5 min`。

### 1.2 `[General]` 经济/维修/生产键（battle）

| 键 | 值 | 含义/单位 |
|---|---:|---|
| GrowthRate | 5 | 矿增长间隔（分钟） |
| TiberiumGrows / TiberiumSpreads | yes / yes | 矿可增密/扩散；mw 实际由百分比 0 关闭 |
| HarvestersPerRefinery | 2,2,1 | AI 每精炼厂矿车数（难/中/易） |
| PurifierBonus | .25 | 矿石精炼器 +25% 矿值 |
| AIVirtualPurifiers | 4,2,0 | AI 虚拟精炼器（难/中/易），仅 AI |
| MultipleFactory | 0.8 | 同类工厂第 2 座起累计乘数：1, .8, .64, .512… |
| RefundPercent | 50% | 出售返还原价 50% |
| RepairPercent | 15% | 完全修复成本为原价 15% |
| RepairRate | .016 | 每次维修 tick 间隔（分钟）=0.96 s=14.4 帧 |
| RepairStep | 8 | 每 tick 恢复 8 HP |
| BuildSpeed | .7 | 每 1000 cr 名义 0.7 分钟 |
| MaximumQueuedObjects | 29 | 生产队列上限 |
| LowPowerPenaltyModifier | 1 | 电力缺口比例 ×1 = 生产减速比例 |
| MinLowPowerProductionSpeed / MaxLowPowerProductionSpeed | .5 / .8 | 低电生产速度钳制在 50%~80% |

### 1.3 精炼厂、矿仓、矿车、特殊经济建筑

| section.key | Cost | Storage (bails) | Power | FreeUnit / 其他 | Prerequisite / 备注 |
|---|---:|---:|---:|---|---|
| GAREFN.Cost/Storage/Power/FreeUnit | 2000 | 200 | -50 | FreeUnit=CMIN | POWER,GACNST；NumberOfDocks=1；TechLevel=1 |
| NAREFN.Cost/Storage/Power/FreeUnit | 2000 | 200 | -50 | FreeUnit=HARV | POWER,NACNST；NumberOfDocks=1；TechLevel=1 |
| YAREFN.Cost/Storage/Power/FreeUnit | 1750 | 200 | 0 | FreeUnit 缺失；Enslaves=SLAV, SlavesNumber=5 | POWER,YACNST；UndeploysInto=SMIN；BuildTimeMultiplier=1.15 |
| GASILO / NASILO / YASILO | — | — | — | rulesmd.ini 与四个覆盖文件均无此 section | 无 Cost/Storage，YR 规则中不可用 |
| HARV.Cost/Storage/Speed/Strength/Prereq/BTM | 1400 | 40 | — | Speed=4, Strength=1000 | NAWEAP,PROC；BTM 缺省=1.0 |
| CMIN.Cost/Storage/Speed/Strength/Prereq/BTM | 1400 | 20 | — | Speed=4, Strength=1000 | GAWEAP,PROC；BTM 缺省=1.0 |
| SMIN.Cost/Storage/Speed/Strength/Prereq/BTM | 1750 | 20 | — | Speed=3, Strength=2000；SlavesNumber=5, DeploysInto=YAREFN | YAWEAP；BTM=0.8；SlaveReloadRate=25, SlaveRegenRate=500 |
| CAOILD.ProduceCashStartup/Amount/Delay | 0（不可造） | — | — | 1000 cr 占领启动；20 cr/100 帧 | Capturable=yes, NeedsEngineer=yes, Unsellable=yes；=180 cr/min |
| GAOREP.Cost/Power/TechLevel | 2500 | — | -200 | OrePurifier=yes；BuildLimit=1 | GATECH,PROC,GACNST；TechLevel=10；配合 PurifierBonus=.25 |
| NAINDP.Cost/Power/TechLevel | 2500 | — | -200 | FactoryPlant=yes；UnitsCostBonus=0.75；Infantry/Aircraft/Buildings/DefensesCostBonus=1.0 | NATECH,PROC,NACNST；TechLevel=10；仅单位成本 -25%，无 BuildTime 加成键 |
| YAGRND.Cost/Power/TechLevel | 600 | — | -50 | Grinding=yes | YAWEAP,YACNST；TechLevel=9 |

补充：`NAINDP` 只有 `UnitsCostBonus=0.75`（车辆/单位造价 ×0.75），没有 `BuildTimeUnitsMult`；rulesmd 中 `CostUnitsMult=.85` 是 `[Americans]`/`[Russians]` 的注释行，不属于工业厂。`GAOREP` 在 battle/naval 可用，meat（`MPMeatMD.ini`）与 mw 将其 `TechLevel=11` 禁用。`Proc`/`POWER` 是 `[General]` 的别名组：`PrerequisiteProc=GAREFN,NAREFN,YAREFN`，`PrerequisiteProcAlternate=SMIN`，`PrerequisitePower=GAPOWR,NAPOWR,NANRCT,YAPOWR`。

### 1.4 电厂/建造厂/开局建筑（Cost, Power）

| 建筑 | Cost | Power | 说明 |
|---|---:|---:|---|
| GACNST / NACNST / YACNST | 3000 | 0 | 建造厂；开局由 MCV 部署，不占 10000 起始资金 |
| GAPOWR | 800 | +200 | 盟军电厂 |
| NAPOWR | 600 | +150 | 苏联特斯拉反应堆 |
| YAPOWR | 600 | +150 | 尤里生化反应堆；ExtraPower=+100/人，Passengers=5，满 5 人可达 +650 |
| NANRCT | 1000 | +2000 | 苏联核反应堆；TechLevel=9 |
| GAAIRC | 1000 | -50 | 盟军空指部；TechLevel=3 |
| GAPILE / NAHAND / YABRCK | 500 | -10 | 兵营 |
| GAREFN / NAREFN / YAREFN | 2000 / 2000 / 1750 | -50 / -50 / 0 | 精炼厂 |
| GAWEAP / NAWEAP / YAWEAP | 2000 | -25 | 战工厂 |

## 2. 矿车循环模型

变量：`B` 包/车；`v=25 cr/包`；`t_b` 秒/包；`t_harvest=B*t_b`；`s=Speed/4` 格/秒；`d` 单程格；`t_u=10 s`；`w` 排队等待秒。
公式：`T_cycle = t_harvest + travel + t_u + w`；`R(d) = 60*B*v / T_cycle`（cr/min）。
- HARV：`travel=2d/s`，`B=40`，`Bv=1000`；
- CMIN：`travel=d/s`（回程瞬移），`B=20`，`Bv=500`；
- SMIN：`d=0`，`travel=0`，`B=20`，`Bv=500`，`t_harvest=B*t_b/5=2.2 s`（5 奴隶并行）。

### 2.1 基准表（t_b=0.55 s/包，t_u=10 s，w=0；格式：周期 s / 收入 cr/min）

| d（格） | HARV：T / R | CMIN：T / R | SMIN：T / R |
|---:|---:|---:|---:|
| 5 | 42.0 / 1428.6 | 26.0 / 1153.8 | 12.2 / 2459.0 |
| 10 | 52.0 / 1153.8 | 31.0 / 967.7 | 12.2 / 2459.0 |
| 15 | 62.0 / 967.7 | 36.0 / 833.3 | 12.2 / 2459.0 |
| 20 | 72.0 / 833.3 | 41.0 / 731.7 | 12.2 / 2459.0 |
| 30 | 92.0 / 652.2 | 51.0 / 588.2 | 12.2 / 2459.0 |

SMIN 单流敏感性（不分 5 奴隶）：T=21.0 s，R=1428.6 cr/min。若矿区为 gems（v=50），表中每车收入 ×2（在本模型下）。

### 2.2 蒙特卡洛（N=10000，seed=20261219；t_b~U(0.4,0.8)，t_u~Tri(6,10,16)，d~U(0.75d,1.25d)）

格式：均值 [P10, P90]，单位 cr/min。

| d | HARV | CMIN | SMIN（d=0，各 d 同分布） |
|---:|---:|---:|---:|
| 5 | 1360.9 [1160.8, 1592.5] | 1099.3 [943.0, 1279.6] | 2356.4 [1875.8, 2897.7] |
| 10 | 1109.5 [961.9, 1277.7] | 928.6 [808.1, 1065.1] | 2356.4 [1875.8, 2897.7] |
| 15 | 937.5 [815.4, 1075.6] | 804.5 [704.3, 917.0] | 2356.4 [1875.8, 2897.7] |
| 20 | 812.1 [706.1, 931.5] | 710.0 [622.7, 808.4] | 2356.4 [1875.8, 2897.7] |
| 30 | 641.1 [554.8, 739.2] | 575.3 [503.3, 656.6] | 2356.4 [1875.8, 2897.7] |

结论：模型下 WAR 因单车容量 40 包（1000 cr）且卸货只收一次 10 s，单看收入高于 CMIN；CMIN 的优势是回程瞬移、实际路线受地形影响小。SMIN 的上限取决于 5 奴隶并行的假设；若奴隶往返/被击杀，实际值会显著低于 2356~2459 cr/min，单流值 1429 cr/min 可作为保守下限。`t_b` 的不确定性约造成 ±12% 的 P10–P90 区间（d=10）。

## 3. 精炼厂排队与回本

### 3.1 M/D/1 固定点模型（1 精炼厂 = 1 dock，`NumberOfDocks=1`）

单个矿车无排队时周期 `T0`（HARV、d=10：`T0=52 s`）；卸货服务时间 `t_u=10 s`，服务台容量 = `60*1000/10=6000 cr/min`。
对 n 辆车，令 `T=T0+Wq`，`ρ=n*t_u/T`，M/D/1 等待 `Wq = ρ*t_u/[2(1-ρ)]`。n=1 精确取 `Wq=0`；n≥2 解上述固定点（闭合排队近似）。`总 R=n*Bv/T*60`；边际回收 `60*1400/(Δ总R)` 秒。

| n 车/精炼厂 | Wq (s) | ρ | T (s) | 总 R (cr/min) | 单均 (cr/min) | Δ总R（第 n 车） | 第 n 车回本 (s) |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 0.00 | 0.192 | 52.00 | 1153.8 | 1153.8 | 1153.8 | 72.8 |
| 2 | 2.87 | 0.365 | 54.87 | 2187.1 | 1093.5 | 1033.2 | 81.3 |
| 3 | 5.46 | 0.522 | 57.46 | 3132.5 | 1044.2 | 945.4 | 88.8 |
| 4 | 9.36 | 0.652 | 61.36 | 3911.2 | 977.8 | 778.7 | 107.9 |
| 5 | 14.84 | 0.748 | 66.84 | 4488.1 | 897.6 | 576.9 | 145.6 |
| 6 | 21.78 | 0.813 | 73.78 | 4879.6 | 813.3 | 391.5 | 214.6 |
| 8 | 38.41 | 0.885 | 90.41 | 5309.0 | 663.6 | 172.0 | 488.3 |

CMIN 对应（T0=31 s，d=10）：n=1 967.7 cr/min；n=2 1625.5（+657.7，回本 127.7 s）；n=3 2104.9（+479.4，175.2 s）；n=4 2383.8（+278.9，301.2 s）。因此在“已有精炼厂+免费矿车”的前提下，**最优矿车数为 2 辆/精炼厂（1 免费+1 自购）**：对 HARV 第二辆的边际回收 81.3 s 最短，且 n≥4 后排队与边际回收明显恶化；这与 `HarvestersPerRefinery=2` 的提示一致。若只看总吞吐而不计矿车成本，n 越大越接近码头 6000 cr/min，但经济上不划算。

### 3.2 精炼厂/矿车回本（d=10，n=1 无排队；稳态简单回收）

| 项目 | 成本 (cr) | 增量收入 R (cr/min) | 稳态回本 | 名义建造时间 | 下单→回本 |
|---|---:|---:|---:|---:|---:|
| 苏联 NAREFN + 赠送 HARV | 2000 | 1153.8 | 104.0 s（1.73 min） | 75.6 s | 179.6 s（2.99 min） |
| 盟军 GAREFN + 赠送 CMIN | 2000 | 967.7 | 124.0 s（2.07 min） | 75.6 s | 199.6 s（3.33 min） |
| 尤里 YAREFN + SMIN（5 奴隶） | 1750 | 2459.0 | 42.7 s（0.71 min） | 76.1 s（BTM=1.15） | 118.8 s（1.98 min） |
| HARV 额外矿车（n=1→2） | 1400 | +1033.2（总 1153.8→2187.1） | 81.3 s（1.35 min） | 52.9 s | 134.2 s（2.24 min） |
| CMIN 额外矿车（n=1→2） | 1400 | +657.7（总 967.7→1625.5） | 127.7 s（2.13 min） | 52.9 s | 180.6 s（3.01 min） |
| 苏联“精炼厂+2 车”整块（NAREFN+HARV+买 1 HARV） | 3400 | 2187.1 | 93.3 s（1.55 min） | — | — |
| 盟军“精炼厂+2 车”整块 | 3400 | 1625.5 | 125.5 s（2.09 min） | — | — |

尤里额外 SMIN 成本 1750 cr（不是 1400），且 SMIN 部署后自身就是精炼厂（`DeploysInto=YAREFN`）；若把单台 SMIN 当 1 个精炼厂+免费矿车，其稳态回收 42.7 s，但实际需要 5 奴隶采集和部署时间。

### 3.3 第 k 个精炼厂（含赠送矿车，HARV，d=10，无限矿）

若每个精炼厂只配自己的免费 HARV 且各自独立码头，新增第 k 个厂（成本 2000）带来的增量收入恒为 1153.8 cr/min，故“第 k 个”的简单回收期与 k 无关：

| k（累计精炼厂） | 累计资本 (cr) | 累计收入 (cr/min) | 简单回收期 | 单厂名义建造时间 |
|---:|---:|---:|---:|---:|
| 1 | 2000 | 1153.8 | 104.0 s | 75.6 s |
| 2 | 4000 | 2307.7 | 104.0 s | 75.6 s |
| 3 | 6000 | 3461.5 | 104.0 s | 75.6 s |
| 4 | 8000 | 4615.4 | 104.0 s | 75.6 s |
| 5 | 10000 | 5769.2 | 104.0 s | 75.6 s |

解释：无限矿且独立码头时，精炼厂扩张是线性回报，与“往同一精炼厂堆矿车”的边际递减形成对比。若矿田只有 3000 包且不扩张，则后期精炼厂会因矿量枯竭而达不到表中收入（见 §4）；实际对局中第 k 个厂的回收期应把建造时间与矿田余量一起看。

## 4. 矿石再生与有限矿田

规则：`Riparius.GrowthPercentage=.06`、`Vinifera/Aboreus=.06`、`Cruentus=0`；`General.GrowthRate=5 min`。按题设简化为每 5 分钟矿量 ×1.06：`N(t)=N0*(1+g)^(t/5)`，连续等价 `r=ln(1.06)/5=0.011654 /min`，倍增时间 `ln2/r=59.48 min`。

### 4.1 无开采时的矿量/潜在价值（N0=3000 包，v=25 cr/包；cap=6000 包）

| T (min) | 无上限 N (包) | 无上限价值 (cr) | cap=6000 N (包) | cap=6000 价值 (cr) |
|---:|---:|---:|---:|---:|
| 0 | 3000 | 75000 | 3000 | 75000 |
| 5 | 3180 | 79500 | 3180 | 79500 |
| 10 | 3370.8 | 84270 | 3370.8 | 84270 |
| 20 | 3787.4 | 94686 | 3787.4 | 94686 |
| 30 | 4255.6 | 106389 | 4255.6 | 106389 |
| 45 | 5068.4 | 126711 | 5068.4 | 126711 |
| 60 | 6036.6 | 150915 | 6000 | 150000 |
| 90 | 8563.0 | 214075 | 6000 | 150000 |
| 120 | 12146.8 | 303670 | 6000 | 150000 |

饱和含义：无上限指数式增长在长局会给出不现实的 30 万+；实际矿田受“格数×单格最大密度”限制，`N≤Ncap`。达到 cap 后增长停止，最大可持续采集率 `g*Ncap/(5min)=0.06*6000/5=72 包/min=1800 cr/min`。初始 3000 包、不等待时，自然增长率仅 `r*N0=34.96 包/min=874 cr/min`。

### 4.2 参数化开采（N0=3000 包，v=25，cap=6000；q 为持续采集率）

开采动力学：`dN/dt = r*N - q`（低于 cap 时；到 cap 后增长=0）。若 `q>r*N0`，无 cap 约束时解析解
`T_dep=(1/r) ln[q/(q-r*N0)]`，`累计包数=q*T_dep`。

| q (包/min) | cr/min | T_dep (min) | 累计包数 | 累计收入 (cr) | 20 min 累计 (cr) | 60 min 累计 (cr) |
|---:|---:|---:|---:|---:|---:|---:|
| 30.00 | 750 | 不枯竭（Inf） | 120 min 内 3629.9 | 120 min 90746 | 15000 | 45000 |
| 60.00 | 1500 | 74.99 | 4499.4 | 112486 | 30000 | 90000 |
| 87.48（2 HARV，d=10） | 2187.1 | 43.78 | 3830.1 | 95753 | 43741 | 95753 |
| 150.00 | 3750 | 22.77 | 3415.6 | 85391 | 75000 | 85391 |

典型结论：初始 3000 包静态值 = **75000 cr**；2 辆 HARV（d=10，含排队 2187.1 cr/min = 87.48 包/min）无增长时 34.29 min 采完；`6%/5min` 的增长把矿田寿命延长到 **43.78 min**，累计收入提高到约 **95753 cr**（+20753 cr，+27.7%）。`q=30` 时因低于 `r*N0=34.96`，矿量反而增长；有 cap=6000 时，长期只要 `q≤72 包/min=1800 cr/min` 就可在 cap 附近持续；但基线 2 HARV 的需求 87.48 包/min 高于此，故单块 3000 包矿田在约 44 min 后枯竭。多矿田/扩张是长局维持收入的必要条件。参数化可替换 `N0`、`v`、`q`、`Ncap` 复算。

## 5. 巨富（Mega Wealth）模式

mw 规则：无采矿、无精炼厂/精炼器（`TechLevel=11`），所有矿 `GrowthPercentage=0/SpreadPercentage=0`；油井 `CAOILD.ProduceCashStartup=1000`，`ProduceCashAmount=20`，`ProduceCashDelay=100 帧`。100 帧 = 6.667 s；900/100=9 tick/min；每井 `20*9=180 cr/min`。占领即有 1000 cr 启动金。

公式（k 口井均在 t=0 占领）：`Gross(t)=10000 + 1000k + 180k*t`（cr，t 分钟）；扣除 k 个工程师成本 500 后 `Net(t)=Gross-500k`。Julia 按帧循环到 100 帧倍数结算，结果与闭式一致。

| k 口井 | 10 min 总资金 | 20 min 总资金 | 30 min 总资金 | 10 min 净资金 | 20 min 净资金 | 30 min 净资金 |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 12800 | 14600 | 16400 | 12300 | 14100 | 15900 |
| 2 | 15600 | 19200 | 22800 | 14600 | 18200 | 21800 |
| 3 | 18400 | 23800 | 29200 | 16900 | 22300 | 27700 |
| 4 | 21200 | 28400 | 35600 | 19200 | 26400 | 33600 |
| 6 | 26800 | 37600 | 48400 | 23800 | 34600 | 45400 |

总预算观点：20 min 时每个油井贡献 `1000+180*20=4600 cr`（毛），扣除工程师 500 后净 4100 cr，工程师投资 ROI=4100/500=8.2×。20 min 总预算（毛）`=10000+4600k`，净 `=10000+4100k`；k=3 时即题设例子 `10000+3000+3*180*20=23800 cr`（毛），扣 3 个工程师后 22300 cr（净）。工程师（500 cr）占领一口井：占领瞬间拿 1000 cr 启动金，净现金立即 +500 cr，**从占领时刻计回本时间为 0**；若不计启动金，仅靠 180 cr/min，回本 `500/180=2.78 min=166.7 s`。工程师名义建造 283.5 帧=18.9 s，从下单到回本再加行军时间。

在无法采矿的 mw，初始 10000 与油井是全部预算来源，因此**维修 15%** 和**出售退款 50%** 是资本保全的核心：
- 出售：`RefundPercent=50%`，卖一座 2000 cr 建筑返 1000 cr，但失去功能；mw 中精炼厂、矿车、GAOREP 被 `TechLevel=11` 禁用，卖掉后不能重建。`CAOILD.Unsellable=yes`，油井不能卖。
- 维修：`RepairPercent=15%`；满修一座 2000 cr / 1000 HP 建筑仅需 300 cr，耗时 `1000/8=125 tick × 0.96 s=120 s`（`RepairRate=.016 min`，`RepairStep=8`）。与“毁掉再花 2000 cr 重建”相比省 1700 cr；维修费仅为出售所得 1000 cr 的 30%。故油井收入有限时优先维修关键建筑，出售只用于腾出非必要建筑或紧急变现。

## 6. 建造时间、多工厂、低电力与开局电力

### 6.1 建造时间模型

`BuildSpeed=.7` 分钟/1000 cr = 0.63 帧/cr（不含隐因子）；引擎实际有 0.9 因子，`κ=0.9*0.7*900/1000=0.567 帧/cr`（区间 0.51~0.63）。`T_frames=κ*Cost*BuildTimeMultiplier`；`T_sec=T_frames/15`；`T_min=T_frames/900`。下表用 κ=0.567、单工厂、满电。

| 项目 | Cost (cr) | BTM | 帧 | 秒 | 分钟 |
|---|---:|---:|---:|---:|---:|
| GAPOWR | 800 | 1.00 | 453.6 | 30.24 | 0.504 |
| NAPOWR / YAPOWR | 600 | 1.00 | 340.2 | 22.68 | 0.378 |
| GAPILE / NAHAND / YABRCK | 500 | 1.00 | 283.5 | 18.90 | 0.315 |
| GAREFN / NAREFN | 2000 | 1.00 | 1134.0 | 75.60 | 1.260 |
| YAREFN | 1750 | 1.15 | 1141.1 | 76.07 | 1.268 |
| GAWEAP / NAWEAP / YAWEAP | 2000 | 1.00 | 1134.0 | 75.60 | 1.260 |
| HARV / CMIN | 1400 | 1.00 | 793.8 | 52.92 | 0.882 |
| SMIN | 1750 | 0.80 | 793.8 | 52.92 | 0.882 |
| GAOREP / NAINDP | 2500 | 1.00 | 1417.5 | 94.50 | 1.575 |
| YAGRND | 600 | 1.00 | 340.2 | 22.68 | 0.378 |
| NANRCT / GAAIRC | 1000 | 1.00 | 567.0 | 37.80 | 0.630 |

### 6.2 MultipleFactory=0.8

同类工厂第 f 座时，时间乘数 `0.8^(f-1)`（累计，非边际）；相对吞吐 `1/0.8^(f-1)`。

| 同类工厂数 | 时间乘数 | 2000 cr 建造时间 (s) | 相对吞吐 |
|---:|---:|---:|---:|
| 1 | 1.0000 | 75.60 | 1.0000× |
| 2 | 0.8000 | 60.48 | 1.2500× |
| 3 | 0.6400 | 48.38 | 1.5625× |
| 4 | 0.5120 | 38.71 | 1.9531× |
| 5 | 0.4096 | 30.97 | 2.4414× |

即第 2 座同类工厂使该厂类生产时间 ×0.8，吞吐 ×1.25。

### 6.3 低电力惩罚

`General.LowPowerPenaltyModifier=1`；注释：`multiply this by the power short to get the actual penalty`（缺口 30%→实际 penalty 30%；modifier=2 时 30% 缺口→60% penalty）。同时 `MinLowPowerProductionSpeed=.5`、`MaxLowPowerProductionSpeed=.8`，注释明确 99% 电力也按 80% 生产速度处理。故对缺口比例 p>0：
`speed_factor = clamp(1 - p*modifier, 0.5, 0.8)`；`build_time_factor = 1/speed_factor`。
即“生产减速比例”是速度下降，不是简单把时间 ×(1+p)；30% 缺口 → 速度 70% → 时间 ×1.4286。若实测建造计时更符合加法时间惩罚，可用该预测反证。

| 电力缺口 p | 实际 penalty | 生产速度因子 | 建造时间因子 |
|---:|---:|---:|---:|
| 0% | 0 | 1.000 | 1.0000 |
| 1% | 1% | 0.800 | 1.2500 |
| 10% | 10% | 0.800 | 1.2500 |
| 20% | 20% | 0.800 | 1.2500 |
| 30% | 30% | 0.700 | 1.4286 |
| 50% | 50% | 0.500 | 2.0000 |
| 70% | 70% | 0.500 | 2.0000 |

例：2000 cr 精炼厂满电 75.60 s；20% 缺口 94.50 s；30% 缺口 108.00 s；≥50% 缺口 151.20 s。

### 6.4 各阵营开局电力平衡（建造厂+1 电厂+兵营+精炼厂+战工厂）

不含开局 MCV/建造厂成本；起始 10000 cr，建完核心建筑后的余额：

| 阵营 | 建筑 Power 序列 | 合计 Power | 核心建筑成本 (cr) | 剩余资金 (cr) |
|---|---|---:|---:|---:|
| Allied | GACNST 0 + GAPOWR +200 + GAPILE -10 + GAREFN -50 + GAWEAP -25 | **+115** | 5300 | 4700 |
| Soviet | NACNST 0 + NAPOWR +150 + NAHAND -10 + NAREFN -50 + NAWEAP -25 | **+65** | 5100 | 4900 |
| Yuri | YACNST 0 + YAPOWR +150 + YABRCK -10 + YAREFN 0 + YAWEAP -25 | **+115** | 4850 | 5150 |

- 盟军再建 GAAIRC（-50，1000 cr）：核心 Power 余额降至 +65（总成本 6300，剩 3700）。
- 苏联用 NANRCT（+2000，1000 cr，TechLevel=9）替换 NAPOWR：Power 余额 +1915。
- 尤里 YAPOWR 可吸纳 5 名步兵，每名 `ExtraPower=+100`，满员总 +650（基础 +150）。

## 7. 可通过对局验证的预测

1. **单车收入**：d≈10 格、矿石、单厂单矿车时，War Miner 毛收入 ≈ **1154 cr/min**，Chrono Miner ≈ **968 cr/min**；d=5 时分别 ≈1429/1154；若War Miner与其他车共用码头，不能简单按×n（见第 2 条）。Yuri SMIN 在 5 奴隶并行模型下 ≈ **2459 cr/min**；若实测只有单流水平（≈1429），说明奴隶往返/击杀显著。
2. **同码头第 2 辆**：已有 1 座精炼厂+1 辆 HARV（d=10，总 1154 cr/min），再买 1 辆 HARV 后稳态总增速应约 **2187 cr/min**（+1033），而非 2308；这辆车从建成到回本约 **81.3 s**，含 52.9 s 建造约 134 s。
3. **第 2 座精炼厂落地**：若两厂各只有 1 辆免费矿车、d=10、矿量充足，落地后 60 s 内毛资金增速应约 **苏联 2308 cr/min、盟军 1936 cr/min**（相对单厂单车的增量分别 +1154、+968）。若第 2 厂落地后 60 s 实测增速远低于此，优先检查：矿田距离>10、矿量不足、采矿路线堵塞、或新厂未出免费矿车。
4. **额外矿车回收**：1400 cr 的 HARV 在 d=10、已有 1 辆时，稳态回本约 **81 s**；若 d=20，单车 R 从 1154 降到 833，边际回收期显著拉长（用 §2 表重算）。
5. **MW 油井**：每口井在 10/20/30 min 的总资金贡献（毛，含 1000 启动）为 **2800/4600/6400 cr**；3 井 20 min 总资金毛 **23800 cr**、扣 3 工程师净 **22300 cr**。占领瞬间资金应净跳 +500 cr；若不计启动金，单井靠 180 cr/min 需 2.78 min 回本。
6. **建造时间/电力**：满电单工厂下 NAREFN **75.6 s**、HARV **52.9 s**、GAPOWR **30.2 s**；若同时缺电 20%，应变为 **94.5/66.2/37.8 s**（时间 ×1.25）。第 2 座同类工厂落地后，同类单位/建筑生产时间应乘 0.8（2000 cr 从 75.6 s→60.5 s）。
7. **矿田枯竭**：3000 包 ore 矿田、2 辆 HARV d=10（约 2187 cr/min）时，静态 75000 cr 只够 34.3 min；按 6%/5min 增长模型可延长到约 **43.8 min**，累计约 **95753 cr**。若对局中单矿田在 40 min 后仍保持 >2000 cr/min 收入，说明存在未建模的多矿田/矿车换矿/实际增长高于 6% 或初始矿量更大。
8. **出售/维修**：卖 2000 cr 建筑应返 1000 cr；满修 2000 cr/1000 HP 建筑应花 300 cr、约 120 s（125 tick）。在 mw 中若维修费高于 300 cr 或时间远长于 120 s，需检查维修是否按比例/建筑血量规则另算。

## 附录 B：四模式规则差异与科技树（modes 子代理）

# RA Arena 游戏模式规则与科技树分析（battle / meat / naval / mw）

> 子代理：游戏模式规则；工作区 `/workspace`；输入 `ini/rulesmd.ini` + 4 个 `MP*MD.ini`。所有数字均由 `modes.jl` / `fragments.jl` 实际运行生成，原始 CSV 在 `/workspace/work/agents/modes/`。

## 0. 关键结论（先读）

1. **默认房间参数已核实**：`rulesmd.ini [MultiplayerDialogSettings]` 中 `Money=10000`、`TechLevel=10`、`UnitCount=10`、`ShortGame=yes`、`MCVRedeploys=yes`、`Crates=yes`；正式赛以 `unitCount=0 / startingCredits=10000 / crates=false / superweapons=true / mcvRedeploy=true / shortGame=true` 覆盖。故 `TechLevel=10` 的单位/建筑仍可造（如 meat 的 `NAFLAK/NASAM`），`TechLevel=11` 才是硬禁。
2. **规则口径可建造数**（唯一 ID，`1<=TechLevel<=10 && Cost>0`）：battle **125**、meat **80**、naval **102**、mw **118**。按己方建造厂前置可达并去重后：battle **123**、meat **64**、naval **100**、mw **116**（差额主要是 `YADOG/YDOG` 两条 Owner/RequiredHouses=YuriCountry 但前置是 GAPILE/NAHAND 的不可达条目；meat 另有 12 个海军单位 + `NAINDP/ROBO` 因船厂/高科被禁而间接不可达）。
3. **meat**：直接禁 45 项 + 间接 14 项；禁三族 MCV、三族船厂、三族作战实验室、全部 6 座超武、高阶坦克/空军/英雄；但 **GAAIRC/NARADR/NAPSIS 均未被禁**，雷达仍可造，只是实验室被禁后雷达不再通向 T3/超武。`NAFLAK/NASAM` 仅 TechLevel 4→10（默认房间仍可造）。`SHAD` 与韩国 `BEAG` 未被覆盖，仍可造。
4. **naval**：直接禁 23 项；三族**主战坦克 MTNK/HTNK/LTNK** 与 APOC/MGTK/SREF/V3、常规空军/直升机、超武全禁；但保留 MCV、精炼厂/矿车、作战实验室、三族船厂及全部海军；保留 IFV/Flak Track/Terror Drone/Gattling/Tesla Tank/Tank Destroyer/BFRT、Tanya/Boris/Spy/SEAL/Ivan/YURI/YURIPR，以及韩国 `BEAG`。
5. **mw**：禁三族精炼厂、三族矿车/奴隶矿车与 `GAOREP`（7 项），四类矿生长/扩散全设 0；**无矿车无精炼厂 → 除油井外无持续收入**，起手 10000 是硬预算。前置改写使战工厂/船厂/雷达跳过精炼厂（但尤里 `NAPSIS` 改为需 `YAWEAP`，雷达/实验室拓扑反而更深一层）；起手 10000 可满电力买到 **2500 的便宜超武**（盟 9600 / 苏 9800 / 尤 9800），买不起 5000 的昂贵超武（12100/12300/12300）。
6. **专属单位**：9 国专属项在四种模式全部可用（其 TechLevel 未被覆盖且前置链可达）。**Owner 字段不能区分专属**：例如 `AMRADR` 与 `GAAIRC` 的 Owner 都写了 10 国，真正生效的是 `AMRADR RequiredHouses=Americans` 与 `GAAIRC ForbiddenHouses=Americans`（美国用 AMRADR 替代 GAAIRC；韩国 `RequiredHouses=Alliance` 得 BEAG 且不能造 ORCA）。
7. **地图文件不存在**：Glob/find 在 `/workspace` 未找到任何 `.map/.mpr/.yrm/.mmx/.yro`；`docs/` 只有 `bot-protocol.md`（协议文档，无地图/模式数据）。地图规模、油井数量、行军距离只能按文件名推断，本文所有涉及地图的判断均标注为“推断”。

## 1. 数据与方法

- 合并规则：`RA2.merge_rules(mode)`，覆盖文件 `MPMeatMD.ini` / `MPNavalMD.ini` / `MPMWMD.ini` / `MPBattleMD.ini`；覆盖采用最后值。
- 可建造口径（任务指定）：`1 <= TechLevel <= 10 && Cost > 0`；另加**己方科技链可达**：从己方建造厂 `GACNST/NACNST/YACNST` 出发，解析 `Prerequisite`（`POWER`→电厂、`PROC`→精炼厂、`BARRACKS/Barracks`→兵营、`RADAR`→雷达、`TECH`→实验室），要求所有前置科技等级合法且可达，并检查 `Owner`、`RequiredHouses`、`ForbiddenHouses`。不计算“捕获敌方建造厂后跨阵营造建筑”的情况。
- 阵营：盟军 = `British/French/Germans/Americans/Alliance`；苏联 = `Russians/Confederation/Africans/Arabs`；尤里 = `YuriCountry`。建筑 Owner 多数写成全部 10 国，因此**必须结合前置与本国建造厂**才能得到真实阵营清单（如 `GAPOWR` 前置 `GACNST`，苏联/尤里不可达）。
- `RequiredHouses` 的映射：`British`=英国、`French`=法国、`Germans`=德国、`Americans`=美国、`Alliance`=韩国、`Russians`=俄国、`Confederation`=古巴、`Africans`=利比亚、`Arabs`=伊拉克、`YuriCountry`=尤里。
- 时间模型：沿用 `RA2.jl`，`buildframes(t)=KAPPA*Cost*BTM`，`KAPPA=0.9*0.7*900/1000=0.567` 帧/信用点，15 帧/秒、900 帧/分钟（即 `KAPPA` 对 BTM=1 时为 0.63 分钟/1000 cr；共享模块注明引擎 0.9 因子不确定）。所有时间为**满电力、结构队列串行**估算，不包含 MCV 展开、建筑放置/寻找矿点、单位行军、矿车往返与开局采集；链成本/时间已补足电力差额所需额外电厂。`KAPPA` 标定不确定区间约 0.51–0.63（bot 子代理报告），本文所有绝对时间应视为可同比缩放的估计值。
- `PrerequisiteOverride`（如 `YURI` 的 CARUS03）为战役专用，不用于常规多人可达性。

### 1.1 模式覆盖文件与原版差异规模

| 模式 | 覆盖文件 | 直接 TechLevel=11（对比 battle） | 其他关键覆盖 | 规则口径 raw 可造 |
|---|---|---:|---|---:|
| battle | `MPBattleMD.ini` | 0 | 仅 `AlliesAllowed=yes` | 125 |
| meat | `MPMeatMD.ini` | 45 | 禁 MCV/船厂/实验室/超武/高阶单位；`NAFLAK/NASAM` 4→10 | 80 |
| naval | `MPNavalMD.ini` | 23 | 禁主战坦克/高级坦克/常规空军/超武；若干 `CrateGoodie=no`（正式赛 crates=false 不影响） | 102 |
| mw | `MPMWMD.ini` | 7 | 禁精炼厂/矿车/GAOREP；四矿生长扩散=0；改写战工厂/雷达/船厂/尤里前置；工程师可开局 | 118 |

完整逐键覆盖见 `mode_overrides.csv`（mw 关键项见 §4.3）。

## 2. 各模式可建造清单（按阵营分组，完整表）

以下每张表均满足：盟军/苏联/尤里分节；列为 `ID / 名称 / 类型 / Cost / Prerequisite / 工厂或来源 / 是否海军 / 备注`。备注中的“仅X/排除X”来自 `RequiredHouses/ForbiddenHouses`；“需窃取科技”来自 `RequiresStolen*Tech`（`PTROOP/CIVAN/CCOMAND` 正常局需渗透/窃取对应阵营高科，三阵营表各出现一次，这是阵营合计比唯一 ID 多 6 的原因）。

### 2.1 battle 标准对战完整清单

#### battle 标准对战 可建造清单（按阵营；TechLevel 1..10, Cost>0, 前置可达）

| 阵营 | 数量 | 其中需窃取科技 |
|---|---:|---:|
| 盟军 | 50 | 3 |
| 苏联 | 45 | 3 |
| 尤里 | 34 | 3 |

##### 盟军 (Allied) — 50 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| BEAG | Black Eagle | aircraft | 1200 | RADAR | 空军基地 | 否 | 仅韩国 |
| ORCA | Intruder | aircraft | 1200 | RADAR | 空军基地 | 否 | 排除韩国 |
| GAWALL | Allied Wall | building | 100 | GAPILE | 建造厂 | 否 | - |
| GAPILE | Allied Barracks | building | 500 | POWER+GACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| GAPILL | Allied Pill Box | building | 500 | BARRACKS+GACNST | 建造厂 | 否 | - |
| GAROBO | Allied Robot Control Center | building | 600 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GADEPT | Allied Service Depot | building | 800 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GAPOWR | Allied Power Plant | building | 800 | GACNST | 建造厂 | 否 | - |
| AMRADR | Allied American Airforce Command Headquarters | building | 1000 | GAREFN+GACNST | 建造厂(并作AircraftType工厂) | 否 | 仅美国 |
| GAAIRC | Allied Airforce Command Headquarters | building | 1000 | GAREFN+GACNST | 建造厂(并作AircraftType工厂) | 否 | 排除美国 |
| GAGAP | Allied Gap Generator | building | 1000 | GATECH+GACNST | 建造厂 | 否 | - |
| GAYARD | Allied Shipyard | building | 1000 | PROC+POWER+GACNST | 建造厂(并作UnitType工厂) | 是 | - |
| NASAM | Allied Patriot Missile | building | 1000 | BARRACKS+GACNST | 建造厂 | 否 | - |
| ATESLA | Allied Prism Cannon | building | 1500 | POWER+RADAR+GACNST | 建造厂 | 否 | - |
| GASPYSAT | Allied SpySat Uplink | building | 1500 | GATECH+GACNST | 建造厂 | 否 | - |
| GAREFN | Allied Ore Refinery | building | 2000 | POWER+GACNST | 建造厂 | 否 | - |
| GATECH | Allied Battle Lab | building | 2000 | GAWEAP+RADAR+GACNST | 建造厂 | 否 | - |
| GAWEAP | Allied War Factory | building | 2000 | PROC+GAPILE+GACNST | 建造厂(并作UnitType工厂) | 否 | - |
| GTGCAN | Allied Grand Cannon | building | 2000 | RADAR+GACNST | 建造厂 | 否 | 仅法国 |
| GACSPH | Allied Chrono Sphere | building | 2500 | GATECH+GACNST | 建造厂 | 否 | - |
| GAOREP | Allied Ore Processor | building | 2500 | GATECH+PROC+GACNST | 建造厂 | 否 | - |
| GAWEAT | Allied Weather Controller | building | 5000 | GATECH+GACNST | 建造厂 | 否 | - |
| ADOG | Allied Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| E1 | GI | infantry | 200 | GAPILE | 兵营 | 否 | - |
| GGI | Guardian GI | infantry | 400 | GAPILE | 兵营 | 否 | - |
| ENGINEER | Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| JUMPJET | Rocketeer | infantry | 600 | GAPILE+RADAR | 兵营 | 否 | - |
| SNIPE | Sniper | infantry | 600 | GAPILE+RADAR | 兵营 | 否 | 仅英国 |
| GHOST | SEAL | infantry | 1000 | GAPILE+RADAR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| SPY | Spy | infantry | 1000 | GAPILE+GATECH | 兵营 | 否 | - |
| CLEG | Chrono Legionnaire | infantry | 1500 | GAPILE+TECH | 兵营 | 否 | - |
| TANY | Tanya | infantry | 1500 | GAPILE+GATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DLPH | Dolphin | vehicle | 500 | GAYARD+GATECH | 船厂 | 是 | - |
| FV | IFV | vehicle | 600 | GAWEAP | 战车工厂 | 否 | - |
| ROBO | Robot Tank | vehicle | 600 | GAWEAP+GAROBO | 战车工厂 | 否 | - |
| MTNK | Grizzly Battle Tank | vehicle | 700 | GAWEAP | 战车工厂 | 否 | - |
| LCRF | Landing Craft | vehicle | 900 | GAYARD | 船厂 | 是 | - |
| TNKD | Tank Destroyer | vehicle | 900 | GAWEAP+RADAR | 战车工厂 | 否 | 仅德国 |
| DEST | Destroyer | vehicle | 1000 | GAYARD | 船厂 | 是 | - |
| MGTK | Mirage Tank | vehicle | 1000 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| SHAD | BlackHawk Transport | vehicle | 1000 | GAWEAP | 战车工厂 | 否 | - |
| AEGIS | Aegis Cruiser | vehicle | 1200 | GAYARD+RADAR | 船厂 | 是 | - |
| SREF | Prism Tank | vehicle | 1200 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| CMIN | Chrono Miner | vehicle | 1400 | GAWEAP+PROC | 战车工厂 | 否 | - |
| BFRT | Battle Fortress | vehicle | 2000 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| CARRIER | Aircraft Carrier | vehicle | 2000 | GAYARD+TECH | 船厂 | 是 | - |
| AMCV | Allied Construction Vehicle | vehicle | 3000 | GAWEAP+GADEPT | 战车工厂 | 否 | - |

##### 苏联 (Soviet) — 45 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| NAWALL | Soviet Wall | building | 100 | NAHAND | 建造厂 | 否 | - |
| NABNKR | Soviet Battle Bunker | building | 500 | NACNST | 建造厂 | 否 | - |
| NAHAND | Soviet Barracks | building | 500 | POWER+NACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| NALASR | Soviet Sentry Gun | building | 500 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NAPOWR | Soviet Tesla Reactor | building | 600 | NACNST | 建造厂 | 否 | - |
| NADEPT | Soviet Service Depot | building | 800 | NAWEAP+NACNST | 建造厂 | 否 | - |
| NAFLAK | Soviet Flak Cannon | building | 1000 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NANRCT | Soviet Nuclear Reactor | building | 1000 | NATECH+NACNST | 建造厂 | 否 | - |
| NARADR | Soviet Radar Tower | building | 1000 | NAREFN+NACNST | 建造厂 | 否 | - |
| NAYARD | Soviet Shipyard | building | 1000 | PROC+POWER+NACNST | 建造厂(并作UnitType工厂) | 是 | - |
| TESLA | Soviet Tesla Coil | building | 1500 | POWER+RADAR+NACNST | 建造厂 | 否 | - |
| NAREFN | Soviet Ore Refinery | building | 2000 | POWER+NACNST | 建造厂 | 否 | - |
| NATECH | Soviet Battle Lab | building | 2000 | NAWEAP+RADAR+NACNST | 建造厂 | 否 | - |
| NAWEAP | Soviet War Factory | building | 2000 | PROC+NAHAND+NACNST | 建造厂(并作UnitType工厂) | 否 | - |
| NAINDP | Soviet Industrial Plant | building | 2500 | NATECH+PROC+NACNST | 建造厂 | 否 | - |
| NAIRON | Soviet Iron Curtain Device | building | 2500 | NATECH+NACNST | 建造厂 | 否 | - |
| NAMISL | Soviet Nuclear Missile Silo | building | 5000 | NATECH+NACNST | 建造厂 | 否 | - |
| E2 | Conscript | infantry | 100 | NAHAND | 兵营 | 否 | - |
| DOG | Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| TERROR | Terrorist | infantry | 200 | NAHAND+RADAR | 兵营 | 否 | 仅古巴 |
| FLAKT | Flak Trooper | infantry | 300 | NAHAND+NARADR | 兵营 | 否 | - |
| SENGINEER | Soviet Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| SHK | Shock Trooper | infantry | 500 | NAHAND | 兵营 | 否 | - |
| DESO | Desolater | infantry | 600 | NAHAND+RADAR | 兵营 | 否 | 仅伊拉克 |
| IVAN | Crazy Ivan | infantry | 600 | NAHAND+NARADR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| BORIS | Boris | infantry | 1500 | NAHAND+NATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DRON | Terror Drone | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HTK | Flak Track | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HYD | Sea Scorpion | vehicle | 600 | NAYARD+NARADR | 船厂 | 是 | - |
| V3 | V3 Launcher | vehicle | 800 | NAWEAP+NARADR | 战车工厂 | 否 | - |
| HTNK | Rhino Heavy Tank | vehicle | 900 | NAWEAP | 战车工厂 | 否 | - |
| SAPC | Armored Transport | vehicle | 900 | NAYARD | 船厂 | 是 | - |
| SQD | Giant Squid | vehicle | 1000 | NAYARD+NATECH | 船厂 | 是 | - |
| SUB | Typhoon Attack Sub | vehicle | 1000 | NAYARD | 船厂 | 是 | - |
| SCHP | Soviet Siege Chopper | vehicle | 1100 | NAWEAP+TECH | 战车工厂 | 否 | - |
| TTNK | Tesla Tank | vehicle | 1200 | NAWEAP+NARADR | 战车工厂 | 否 | 仅俄国 |
| HARV | War Miner | vehicle | 1400 | NAWEAP+PROC | 战车工厂 | 否 | - |
| DTRUCK | Demolitions Truck | vehicle | 1500 | NAWEAP+RADAR | 战车工厂 | 否 | 仅利比亚 |
| APOC | Apocalypse | vehicle | 1750 | NAWEAP+NATECH | 战车工厂 | 否 | - |
| DRED | Dreadnought | vehicle | 2000 | NAYARD+NATECH | 船厂 | 是 | - |
| ZEP | Kirov Airship | vehicle | 2000 | NAWEAP+NATECH | 战车工厂 | 否 | - |
| SMCV | Soviet Construction Vehicle | vehicle | 3000 | NAWEAP+NADEPT | 战车工厂 | 否 | - |

##### 尤里 (Yuri) — 34 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| GAFWLL | Yuri Citadel Wall | building | 100 | YABRCK | 建造厂 | 否 | - |
| NATBNK | Yuri Tank Bunker | building | 400 | YACNST | 建造厂 | 否 | - |
| YABRCK | Yuri Barracks | building | 500 | POWER+YACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| YAGRND | Yuri Grinder | building | 600 | YAWEAP+YACNST | 建造厂 | 否 | - |
| YAPOWR | Yuri Bio Reactor | building | 600 | YACNST | 建造厂 | 否 | - |
| NAPSIS | Yuri Psychic Sensor | building | 1000 | YACNST+PROC | 建造厂 | 否 | - |
| YAGGUN | Yuri Gattling Cannon | building | 1000 | BARRACKS+YACNST | 建造厂 | 否 | - |
| YAYARD | Yuri Submarine Pen | building | 1000 | YACNST+POWER+PROC | 建造厂(并作UnitType工厂) | 是 | - |
| YAPSYT | Yuri Psychic Tower | building | 1500 | NAPSIS+YACNST | 建造厂 | 否 | - |
| YAREFN | Yuri Ore Refinery | building | 1750 | POWER+YACNST | 建造厂 | 否 | - |
| YATECH | Yuri Battle Lab | building | 2000 | YAWEAP+YACNST+RADAR | 建造厂 | 否 | - |
| YAWEAP | Yuri War Factory | building | 2000 | PROC+YABRCK+YACNST | 建造厂(并作UnitType工厂) | 否 | - |
| NACLON | Yuri Cloning Vats | building | 2500 | YATECH+YACNST | 建造厂 | 否 | - |
| YAGNTC | Yuri Genetic Mutator Device | building | 2500 | YATECH+YACNST | 建造厂 | 否 | - |
| YAPPET | Yuri Puppet Master | building | 5000 | YATECH+YACNST | 建造厂 | 否 | - |
| INIT | Yuri Initiate | infantry | 200 | YABRCK | 兵营 | 否 | - |
| BRUTE | Yuri Brute | infantry | 500 | YABRCK | 兵营 | 否 | - |
| YENGINEER | Yuri Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/俄国/古巴/利比亚/伊拉克 |
| VIRUS | Yuri Virus | infantry | 700 | YABRCK+RADAR | 兵营 | 否 | - |
| YURI | Yuri Clone | infantry | 800 | YABRCK+NAPSIS | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| YURIPR | Yuri Prime | infantry | 1500 | YABRCK+YATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| YTNK | Gattling Tank | vehicle | 600 | YAWEAP | 战车工厂 | 否 | - |
| LTNK | Lasher Light Tank | vehicle | 700 | YAWEAP | 战车工厂 | 否 | - |
| YHVR | Hover Transport Yuri | vehicle | 900 | YAYARD | 船厂 | 是 | - |
| CAOS | Chaos Drone | vehicle | 1000 | YAWEAP | 战车工厂 | 否 | - |
| TELE | Magnetron | vehicle | 1000 | YAWEAP+NAPSIS | 战车工厂 | 否 | - |
| DISK | Floating Disk | vehicle | 1750 | YAWEAP+YATECH | 战车工厂 | 否 | - |
| MIND | Master Mind | vehicle | 1750 | YAWEAP+YATECH | 战车工厂 | 否 | - |
| SMIN | Slave Miner | vehicle | 1750 | YAWEAP | 战车工厂 | 否 | - |
| BSUB | Yuri Boomer | vehicle | 2000 | YAYARD+RADAR | 船厂 | 是 | - |
| PCV | Yuri Construction Vehicle | vehicle | 3000 | YAWEAP+YAGRND | 战车工厂 | 否 | - |


### 2.2 meat 生死斗完整清单

#### meat 生死斗 可建造清单（按阵营；TechLevel 1..10, Cost>0, 前置可达）

| 阵营 | 数量 | 其中需窃取科技 |
|---|---:|---:|
| 盟军 | 25 | 3 |
| 苏联 | 26 | 3 |
| 尤里 | 19 | 3 |

##### 盟军 (Allied) — 25 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| BEAG | Black Eagle | aircraft | 1200 | RADAR | 空军基地 | 否 | 仅韩国 |
| GAWALL | Allied Wall | building | 100 | GAPILE | 建造厂 | 否 | - |
| GAPILE | Allied Barracks | building | 500 | POWER+GACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| GAPILL | Allied Pill Box | building | 500 | BARRACKS+GACNST | 建造厂 | 否 | - |
| GADEPT | Allied Service Depot | building | 800 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GAPOWR | Allied Power Plant | building | 800 | GACNST | 建造厂 | 否 | - |
| AMRADR | Allied American Airforce Command Headquarters | building | 1000 | GAREFN+GACNST | 建造厂(并作AircraftType工厂) | 否 | 仅美国 |
| GAAIRC | Allied Airforce Command Headquarters | building | 1000 | GAREFN+GACNST | 建造厂(并作AircraftType工厂) | 否 | 排除美国 |
| NASAM | Allied Patriot Missile | building | 1000 | BARRACKS+GACNST | 建造厂 | 否 | - |
| GAREFN | Allied Ore Refinery | building | 2000 | POWER+GACNST | 建造厂 | 否 | - |
| GAWEAP | Allied War Factory | building | 2000 | PROC+GAPILE+GACNST | 建造厂(并作UnitType工厂) | 否 | - |
| GTGCAN | Allied Grand Cannon | building | 2000 | RADAR+GACNST | 建造厂 | 否 | 仅法国 |
| ADOG | Allied Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| E1 | GI | infantry | 200 | GAPILE | 兵营 | 否 | - |
| GGI | Guardian GI | infantry | 400 | GAPILE | 兵营 | 否 | - |
| ENGINEER | Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| SNIPE | Sniper | infantry | 600 | GAPILE+RADAR | 兵营 | 否 | 仅英国 |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| FV | IFV | vehicle | 600 | GAWEAP | 战车工厂 | 否 | - |
| MTNK | Grizzly Battle Tank | vehicle | 700 | GAWEAP | 战车工厂 | 否 | - |
| TNKD | Tank Destroyer | vehicle | 900 | GAWEAP+RADAR | 战车工厂 | 否 | 仅德国 |
| SHAD | BlackHawk Transport | vehicle | 1000 | GAWEAP | 战车工厂 | 否 | - |
| CMIN | Chrono Miner | vehicle | 1400 | GAWEAP+PROC | 战车工厂 | 否 | - |

##### 苏联 (Soviet) — 26 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| NAWALL | Soviet Wall | building | 100 | NAHAND | 建造厂 | 否 | - |
| NABNKR | Soviet Battle Bunker | building | 500 | NACNST | 建造厂 | 否 | - |
| NAHAND | Soviet Barracks | building | 500 | POWER+NACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| NALASR | Soviet Sentry Gun | building | 500 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NAPOWR | Soviet Tesla Reactor | building | 600 | NACNST | 建造厂 | 否 | - |
| NADEPT | Soviet Service Depot | building | 800 | NAWEAP+NACNST | 建造厂 | 否 | - |
| NAFLAK | Soviet Flak Cannon | building | 1000 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NARADR | Soviet Radar Tower | building | 1000 | NAREFN+NACNST | 建造厂 | 否 | - |
| NAREFN | Soviet Ore Refinery | building | 2000 | POWER+NACNST | 建造厂 | 否 | - |
| NAWEAP | Soviet War Factory | building | 2000 | PROC+NAHAND+NACNST | 建造厂(并作UnitType工厂) | 否 | - |
| E2 | Conscript | infantry | 100 | NAHAND | 兵营 | 否 | - |
| DOG | Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| TERROR | Terrorist | infantry | 200 | NAHAND+RADAR | 兵营 | 否 | 仅古巴 |
| FLAKT | Flak Trooper | infantry | 300 | NAHAND+NARADR | 兵营 | 否 | - |
| SENGINEER | Soviet Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| SHK | Shock Trooper | infantry | 500 | NAHAND | 兵营 | 否 | - |
| DESO | Desolater | infantry | 600 | NAHAND+RADAR | 兵营 | 否 | 仅伊拉克 |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DRON | Terror Drone | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HTK | Flak Track | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HTNK | Rhino Heavy Tank | vehicle | 900 | NAWEAP | 战车工厂 | 否 | - |
| TTNK | Tesla Tank | vehicle | 1200 | NAWEAP+NARADR | 战车工厂 | 否 | 仅俄国 |
| HARV | War Miner | vehicle | 1400 | NAWEAP+PROC | 战车工厂 | 否 | - |
| DTRUCK | Demolitions Truck | vehicle | 1500 | NAWEAP+RADAR | 战车工厂 | 否 | 仅利比亚 |

##### 尤里 (Yuri) — 19 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| GAFWLL | Yuri Citadel Wall | building | 100 | YABRCK | 建造厂 | 否 | - |
| NATBNK | Yuri Tank Bunker | building | 400 | YACNST | 建造厂 | 否 | - |
| YABRCK | Yuri Barracks | building | 500 | POWER+YACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| YAGRND | Yuri Grinder | building | 600 | YAWEAP+YACNST | 建造厂 | 否 | - |
| YAPOWR | Yuri Bio Reactor | building | 600 | YACNST | 建造厂 | 否 | - |
| NAPSIS | Yuri Psychic Sensor | building | 1000 | YACNST+PROC | 建造厂 | 否 | - |
| YAGGUN | Yuri Gattling Cannon | building | 1000 | BARRACKS+YACNST | 建造厂 | 否 | - |
| YAREFN | Yuri Ore Refinery | building | 1750 | POWER+YACNST | 建造厂 | 否 | - |
| YAWEAP | Yuri War Factory | building | 2000 | PROC+YABRCK+YACNST | 建造厂(并作UnitType工厂) | 否 | - |
| INIT | Yuri Initiate | infantry | 200 | YABRCK | 兵营 | 否 | - |
| BRUTE | Yuri Brute | infantry | 500 | YABRCK | 兵营 | 否 | - |
| YENGINEER | Yuri Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/俄国/古巴/利比亚/伊拉克 |
| VIRUS | Yuri Virus | infantry | 700 | YABRCK+RADAR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| YTNK | Gattling Tank | vehicle | 600 | YAWEAP | 战车工厂 | 否 | - |
| LTNK | Lasher Light Tank | vehicle | 700 | YAWEAP | 战车工厂 | 否 | - |
| SMIN | Slave Miner | vehicle | 1750 | YAWEAP | 战车工厂 | 否 | - |


### 2.3 naval 海战完整清单

#### naval 海战 可建造清单（按阵营；TechLevel 1..10, Cost>0, 前置可达）

| 阵营 | 数量 | 其中需窃取科技 |
|---|---:|---:|
| 盟军 | 41 | 3 |
| 苏联 | 38 | 3 |
| 尤里 | 27 | 3 |

##### 盟军 (Allied) — 41 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| BEAG | Black Eagle | aircraft | 1200 | RADAR | 空军基地 | 否 | 仅韩国 |
| GAWALL | Allied Wall | building | 100 | GAPILE | 建造厂 | 否 | - |
| GAPILE | Allied Barracks | building | 500 | POWER+GACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| GAPILL | Allied Pill Box | building | 500 | BARRACKS+GACNST | 建造厂 | 否 | - |
| GAROBO | Allied Robot Control Center | building | 600 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GADEPT | Allied Service Depot | building | 800 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GAPOWR | Allied Power Plant | building | 800 | GACNST | 建造厂 | 否 | - |
| AMRADR | Allied American Airforce Command Headquarters | building | 1000 | GAREFN+GACNST | 建造厂(并作AircraftType工厂) | 否 | 仅美国 |
| GAAIRC | Allied Airforce Command Headquarters | building | 1000 | GAREFN+GACNST | 建造厂(并作AircraftType工厂) | 否 | 排除美国 |
| GAGAP | Allied Gap Generator | building | 1000 | GATECH+GACNST | 建造厂 | 否 | - |
| GAYARD | Allied Shipyard | building | 1000 | PROC+POWER+GACNST | 建造厂(并作UnitType工厂) | 是 | - |
| NASAM | Allied Patriot Missile | building | 1000 | BARRACKS+GACNST | 建造厂 | 否 | - |
| ATESLA | Allied Prism Cannon | building | 1500 | POWER+RADAR+GACNST | 建造厂 | 否 | - |
| GASPYSAT | Allied SpySat Uplink | building | 1500 | GATECH+GACNST | 建造厂 | 否 | - |
| GAREFN | Allied Ore Refinery | building | 2000 | POWER+GACNST | 建造厂 | 否 | - |
| GATECH | Allied Battle Lab | building | 2000 | GAWEAP+RADAR+GACNST | 建造厂 | 否 | - |
| GAWEAP | Allied War Factory | building | 2000 | PROC+GAPILE+GACNST | 建造厂(并作UnitType工厂) | 否 | - |
| GTGCAN | Allied Grand Cannon | building | 2000 | RADAR+GACNST | 建造厂 | 否 | 仅法国 |
| GAOREP | Allied Ore Processor | building | 2500 | GATECH+PROC+GACNST | 建造厂 | 否 | - |
| ADOG | Allied Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| E1 | GI | infantry | 200 | GAPILE | 兵营 | 否 | - |
| GGI | Guardian GI | infantry | 400 | GAPILE | 兵营 | 否 | - |
| ENGINEER | Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| SNIPE | Sniper | infantry | 600 | GAPILE+RADAR | 兵营 | 否 | 仅英国 |
| GHOST | SEAL | infantry | 1000 | GAPILE+RADAR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| SPY | Spy | infantry | 1000 | GAPILE+GATECH | 兵营 | 否 | - |
| TANY | Tanya | infantry | 1500 | GAPILE+GATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DLPH | Dolphin | vehicle | 500 | GAYARD+GATECH | 船厂 | 是 | - |
| FV | IFV | vehicle | 600 | GAWEAP | 战车工厂 | 否 | - |
| ROBO | Robot Tank | vehicle | 600 | GAWEAP+GAROBO | 战车工厂 | 否 | - |
| LCRF | Landing Craft | vehicle | 900 | GAYARD | 船厂 | 是 | - |
| TNKD | Tank Destroyer | vehicle | 900 | GAWEAP+RADAR | 战车工厂 | 否 | 仅德国 |
| DEST | Destroyer | vehicle | 1000 | GAYARD | 船厂 | 是 | - |
| AEGIS | Aegis Cruiser | vehicle | 1200 | GAYARD+RADAR | 船厂 | 是 | - |
| CMIN | Chrono Miner | vehicle | 1400 | GAWEAP+PROC | 战车工厂 | 否 | - |
| BFRT | Battle Fortress | vehicle | 2000 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| CARRIER | Aircraft Carrier | vehicle | 2000 | GAYARD+TECH | 船厂 | 是 | - |
| AMCV | Allied Construction Vehicle | vehicle | 3000 | GAWEAP+GADEPT | 战车工厂 | 否 | - |

##### 苏联 (Soviet) — 38 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| NAWALL | Soviet Wall | building | 100 | NAHAND | 建造厂 | 否 | - |
| NABNKR | Soviet Battle Bunker | building | 500 | NACNST | 建造厂 | 否 | - |
| NAHAND | Soviet Barracks | building | 500 | POWER+NACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| NALASR | Soviet Sentry Gun | building | 500 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NAPOWR | Soviet Tesla Reactor | building | 600 | NACNST | 建造厂 | 否 | - |
| NADEPT | Soviet Service Depot | building | 800 | NAWEAP+NACNST | 建造厂 | 否 | - |
| NAFLAK | Soviet Flak Cannon | building | 1000 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NANRCT | Soviet Nuclear Reactor | building | 1000 | NATECH+NACNST | 建造厂 | 否 | - |
| NARADR | Soviet Radar Tower | building | 1000 | NAREFN+NACNST | 建造厂 | 否 | - |
| NAYARD | Soviet Shipyard | building | 1000 | PROC+POWER+NACNST | 建造厂(并作UnitType工厂) | 是 | - |
| TESLA | Soviet Tesla Coil | building | 1500 | POWER+RADAR+NACNST | 建造厂 | 否 | - |
| NAREFN | Soviet Ore Refinery | building | 2000 | POWER+NACNST | 建造厂 | 否 | - |
| NATECH | Soviet Battle Lab | building | 2000 | NAWEAP+RADAR+NACNST | 建造厂 | 否 | - |
| NAWEAP | Soviet War Factory | building | 2000 | PROC+NAHAND+NACNST | 建造厂(并作UnitType工厂) | 否 | - |
| NAINDP | Soviet Industrial Plant | building | 2500 | NATECH+PROC+NACNST | 建造厂 | 否 | - |
| E2 | Conscript | infantry | 100 | NAHAND | 兵营 | 否 | - |
| DOG | Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| TERROR | Terrorist | infantry | 200 | NAHAND+RADAR | 兵营 | 否 | 仅古巴 |
| FLAKT | Flak Trooper | infantry | 300 | NAHAND+NARADR | 兵营 | 否 | - |
| SENGINEER | Soviet Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| SHK | Shock Trooper | infantry | 500 | NAHAND | 兵营 | 否 | - |
| DESO | Desolater | infantry | 600 | NAHAND+RADAR | 兵营 | 否 | 仅伊拉克 |
| IVAN | Crazy Ivan | infantry | 600 | NAHAND+NARADR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| BORIS | Boris | infantry | 1500 | NAHAND+NATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DRON | Terror Drone | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HTK | Flak Track | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HYD | Sea Scorpion | vehicle | 600 | NAYARD+NARADR | 船厂 | 是 | - |
| SAPC | Armored Transport | vehicle | 900 | NAYARD | 船厂 | 是 | - |
| SQD | Giant Squid | vehicle | 1000 | NAYARD+NATECH | 船厂 | 是 | - |
| SUB | Typhoon Attack Sub | vehicle | 1000 | NAYARD | 船厂 | 是 | - |
| TTNK | Tesla Tank | vehicle | 1200 | NAWEAP+NARADR | 战车工厂 | 否 | 仅俄国 |
| HARV | War Miner | vehicle | 1400 | NAWEAP+PROC | 战车工厂 | 否 | - |
| DTRUCK | Demolitions Truck | vehicle | 1500 | NAWEAP+RADAR | 战车工厂 | 否 | 仅利比亚 |
| DRED | Dreadnought | vehicle | 2000 | NAYARD+NATECH | 船厂 | 是 | - |
| SMCV | Soviet Construction Vehicle | vehicle | 3000 | NAWEAP+NADEPT | 战车工厂 | 否 | - |

##### 尤里 (Yuri) — 27 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| GAFWLL | Yuri Citadel Wall | building | 100 | YABRCK | 建造厂 | 否 | - |
| NATBNK | Yuri Tank Bunker | building | 400 | YACNST | 建造厂 | 否 | - |
| YABRCK | Yuri Barracks | building | 500 | POWER+YACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| YAGRND | Yuri Grinder | building | 600 | YAWEAP+YACNST | 建造厂 | 否 | - |
| YAPOWR | Yuri Bio Reactor | building | 600 | YACNST | 建造厂 | 否 | - |
| NAPSIS | Yuri Psychic Sensor | building | 1000 | YACNST+PROC | 建造厂 | 否 | - |
| YAGGUN | Yuri Gattling Cannon | building | 1000 | BARRACKS+YACNST | 建造厂 | 否 | - |
| YAYARD | Yuri Submarine Pen | building | 1000 | YACNST+POWER+PROC | 建造厂(并作UnitType工厂) | 是 | - |
| YAPSYT | Yuri Psychic Tower | building | 1500 | NAPSIS+YACNST | 建造厂 | 否 | - |
| YAREFN | Yuri Ore Refinery | building | 1750 | POWER+YACNST | 建造厂 | 否 | - |
| YATECH | Yuri Battle Lab | building | 2000 | YAWEAP+YACNST+RADAR | 建造厂 | 否 | - |
| YAWEAP | Yuri War Factory | building | 2000 | PROC+YABRCK+YACNST | 建造厂(并作UnitType工厂) | 否 | - |
| NACLON | Yuri Cloning Vats | building | 2500 | YATECH+YACNST | 建造厂 | 否 | - |
| INIT | Yuri Initiate | infantry | 200 | YABRCK | 兵营 | 否 | - |
| BRUTE | Yuri Brute | infantry | 500 | YABRCK | 兵营 | 否 | - |
| YENGINEER | Yuri Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/俄国/古巴/利比亚/伊拉克 |
| VIRUS | Yuri Virus | infantry | 700 | YABRCK+RADAR | 兵营 | 否 | - |
| YURI | Yuri Clone | infantry | 800 | YABRCK+NAPSIS | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| YURIPR | Yuri Prime | infantry | 1500 | YABRCK+YATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| YTNK | Gattling Tank | vehicle | 600 | YAWEAP | 战车工厂 | 否 | - |
| YHVR | Hover Transport Yuri | vehicle | 900 | YAYARD | 船厂 | 是 | - |
| SMIN | Slave Miner | vehicle | 1750 | YAWEAP | 战车工厂 | 否 | - |
| BSUB | Yuri Boomer | vehicle | 2000 | YAYARD+RADAR | 船厂 | 是 | - |
| PCV | Yuri Construction Vehicle | vehicle | 3000 | YAWEAP+YAGRND | 战车工厂 | 否 | - |


### 2.4 mw 巨富完整清单

#### mw 巨富 可建造清单（按阵营；TechLevel 1..10, Cost>0, 前置可达）

| 阵营 | 数量 | 其中需窃取科技 |
|---|---:|---:|
| 盟军 | 47 | 3 |
| 苏联 | 43 | 3 |
| 尤里 | 32 | 3 |

##### 盟军 (Allied) — 47 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| BEAG | Black Eagle | aircraft | 1200 | RADAR | 空军基地 | 否 | 仅韩国 |
| ORCA | Intruder | aircraft | 1200 | RADAR | 空军基地 | 否 | 排除韩国 |
| GAWALL | Allied Wall | building | 100 | GAPILE | 建造厂 | 否 | - |
| GAPILE | Allied Barracks | building | 500 | POWER+GACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| GAPILL | Allied Pill Box | building | 500 | BARRACKS+GACNST | 建造厂 | 否 | - |
| GAROBO | Allied Robot Control Center | building | 600 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GADEPT | Allied Service Depot | building | 800 | GAWEAP+GACNST | 建造厂 | 否 | - |
| GAPOWR | Allied Power Plant | building | 800 | GACNST | 建造厂 | 否 | - |
| AMRADR | Allied American Airforce Command Headquarters | building | 1000 | GAPILE+GACNST | 建造厂(并作AircraftType工厂) | 否 | 仅美国 |
| GAAIRC | Allied Airforce Command Headquarters | building | 1000 | GAPILE+GACNST | 建造厂(并作AircraftType工厂) | 否 | 排除美国 |
| GAGAP | Allied Gap Generator | building | 1000 | GATECH+GACNST | 建造厂 | 否 | - |
| GAYARD | Allied Shipyard | building | 1000 | POWER+GACNST | 建造厂(并作UnitType工厂) | 是 | - |
| NASAM | Allied Patriot Missile | building | 1000 | BARRACKS+GACNST | 建造厂 | 否 | - |
| ATESLA | Allied Prism Cannon | building | 1500 | POWER+RADAR+GACNST | 建造厂 | 否 | - |
| GASPYSAT | Allied SpySat Uplink | building | 1500 | GATECH+GACNST | 建造厂 | 否 | - |
| GATECH | Allied Battle Lab | building | 2000 | GAWEAP+RADAR+GACNST | 建造厂 | 否 | - |
| GAWEAP | Allied War Factory | building | 2000 | GAPILE+GACNST | 建造厂(并作UnitType工厂) | 否 | - |
| GTGCAN | Allied Grand Cannon | building | 2000 | RADAR+GACNST | 建造厂 | 否 | 仅法国 |
| GACSPH | Allied Chrono Sphere | building | 2500 | GATECH+GACNST | 建造厂 | 否 | - |
| GAWEAT | Allied Weather Controller | building | 5000 | GATECH+GACNST | 建造厂 | 否 | - |
| ADOG | Allied Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| E1 | GI | infantry | 200 | GAPILE | 兵营 | 否 | - |
| GGI | Guardian GI | infantry | 400 | GAPILE | 兵营 | 否 | - |
| ENGINEER | Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除俄国/古巴/利比亚/伊拉克/尤里 |
| JUMPJET | Rocketeer | infantry | 600 | GAPILE+RADAR | 兵营 | 否 | - |
| SNIPE | Sniper | infantry | 600 | GAPILE+RADAR | 兵营 | 否 | 仅英国 |
| GHOST | SEAL | infantry | 1000 | GAPILE+RADAR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| SPY | Spy | infantry | 1000 | GAPILE+GATECH | 兵营 | 否 | - |
| CLEG | Chrono Legionnaire | infantry | 1500 | GAPILE+TECH | 兵营 | 否 | - |
| TANY | Tanya | infantry | 1500 | GAPILE+GATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DLPH | Dolphin | vehicle | 500 | GAYARD+GATECH | 船厂 | 是 | - |
| FV | IFV | vehicle | 600 | GAWEAP | 战车工厂 | 否 | - |
| ROBO | Robot Tank | vehicle | 600 | GAWEAP+GAROBO | 战车工厂 | 否 | - |
| MTNK | Grizzly Battle Tank | vehicle | 700 | GAWEAP | 战车工厂 | 否 | - |
| LCRF | Landing Craft | vehicle | 900 | GAYARD | 船厂 | 是 | - |
| TNKD | Tank Destroyer | vehicle | 900 | GAWEAP+RADAR | 战车工厂 | 否 | 仅德国 |
| DEST | Destroyer | vehicle | 1000 | GAYARD | 船厂 | 是 | - |
| MGTK | Mirage Tank | vehicle | 1000 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| SHAD | BlackHawk Transport | vehicle | 1000 | GAWEAP | 战车工厂 | 否 | - |
| AEGIS | Aegis Cruiser | vehicle | 1200 | GAYARD+RADAR | 船厂 | 是 | - |
| SREF | Prism Tank | vehicle | 1200 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| BFRT | Battle Fortress | vehicle | 2000 | GAWEAP+GATECH | 战车工厂 | 否 | - |
| CARRIER | Aircraft Carrier | vehicle | 2000 | GAYARD+TECH | 船厂 | 是 | - |
| AMCV | Allied Construction Vehicle | vehicle | 3000 | GAWEAP+GADEPT | 战车工厂 | 否 | - |

##### 苏联 (Soviet) — 43 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| NAWALL | Soviet Wall | building | 100 | NAHAND | 建造厂 | 否 | - |
| NABNKR | Soviet Battle Bunker | building | 500 | NACNST | 建造厂 | 否 | - |
| NAHAND | Soviet Barracks | building | 500 | POWER+NACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| NALASR | Soviet Sentry Gun | building | 500 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NAPOWR | Soviet Tesla Reactor | building | 600 | NACNST | 建造厂 | 否 | - |
| NADEPT | Soviet Service Depot | building | 800 | NAWEAP+NACNST | 建造厂 | 否 | - |
| NAFLAK | Soviet Flak Cannon | building | 1000 | BARRACKS+NACNST | 建造厂 | 否 | - |
| NANRCT | Soviet Nuclear Reactor | building | 1000 | NATECH+NACNST | 建造厂 | 否 | - |
| NARADR | Soviet Radar Tower | building | 1000 | NAHAND+NACNST | 建造厂 | 否 | - |
| NAYARD | Soviet Shipyard | building | 1000 | POWER+NACNST | 建造厂(并作UnitType工厂) | 是 | - |
| TESLA | Soviet Tesla Coil | building | 1500 | POWER+RADAR+NACNST | 建造厂 | 否 | - |
| NATECH | Soviet Battle Lab | building | 2000 | NAWEAP+RADAR+NACNST | 建造厂 | 否 | - |
| NAWEAP | Soviet War Factory | building | 2000 | NAHAND+NACNST | 建造厂(并作UnitType工厂) | 否 | - |
| NAINDP | Soviet Industrial Plant | building | 2500 | NATECH+NACNST | 建造厂 | 否 | - |
| NAIRON | Soviet Iron Curtain Device | building | 2500 | NATECH+NACNST | 建造厂 | 否 | - |
| NAMISL | Soviet Nuclear Missile Silo | building | 5000 | NATECH+NACNST | 建造厂 | 否 | - |
| E2 | Conscript | infantry | 100 | NAHAND | 兵营 | 否 | - |
| DOG | Attack Dog | infantry | 200 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| TERROR | Terrorist | infantry | 200 | NAHAND+RADAR | 兵营 | 否 | 仅古巴 |
| FLAKT | Flak Trooper | infantry | 300 | NAHAND+NARADR | 兵营 | 否 | - |
| SENGINEER | Soviet Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/尤里 |
| SHK | Shock Trooper | infantry | 500 | NAHAND | 兵营 | 否 | - |
| DESO | Desolater | infantry | 600 | NAHAND+RADAR | 兵营 | 否 | 仅伊拉克 |
| IVAN | Crazy Ivan | infantry | 600 | NAHAND+NARADR | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| BORIS | Boris | infantry | 1500 | NAHAND+NATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| DRON | Terror Drone | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HTK | Flak Track | vehicle | 500 | NAWEAP | 战车工厂 | 否 | - |
| HYD | Sea Scorpion | vehicle | 600 | NAYARD+NARADR | 船厂 | 是 | - |
| V3 | V3 Launcher | vehicle | 800 | NAWEAP+NARADR | 战车工厂 | 否 | - |
| HTNK | Rhino Heavy Tank | vehicle | 900 | NAWEAP | 战车工厂 | 否 | - |
| SAPC | Armored Transport | vehicle | 900 | NAYARD | 船厂 | 是 | - |
| SQD | Giant Squid | vehicle | 1000 | NAYARD+NATECH | 船厂 | 是 | - |
| SUB | Typhoon Attack Sub | vehicle | 1000 | NAYARD | 船厂 | 是 | - |
| SCHP | Soviet Siege Chopper | vehicle | 1100 | NAWEAP+TECH | 战车工厂 | 否 | - |
| TTNK | Tesla Tank | vehicle | 1200 | NAWEAP+NARADR | 战车工厂 | 否 | 仅俄国 |
| DTRUCK | Demolitions Truck | vehicle | 1500 | NAWEAP+RADAR | 战车工厂 | 否 | 仅利比亚 |
| APOC | Apocalypse | vehicle | 1750 | NAWEAP+NATECH | 战车工厂 | 否 | - |
| DRED | Dreadnought | vehicle | 2000 | NAYARD+NATECH | 船厂 | 是 | - |
| ZEP | Kirov Airship | vehicle | 2000 | NAWEAP+NATECH | 战车工厂 | 否 | - |
| SMCV | Soviet Construction Vehicle | vehicle | 3000 | NAWEAP+NADEPT | 战车工厂 | 否 | - |

##### 尤里 (Yuri) — 32 项

| ID | 名称 | 类型 | Cost | Prerequisite | 工厂/来源 | 海军 | 备注 |
|---|---|---|---:|---|---|---|---|
| GAFWLL | Yuri Citadel Wall | building | 100 | YABRCK | 建造厂 | 否 | - |
| NATBNK | Yuri Tank Bunker | building | 400 | YACNST | 建造厂 | 否 | - |
| YABRCK | Yuri Barracks | building | 500 | POWER+YACNST | 建造厂(并作InfantryType工厂) | 否 | - |
| YAGRND | Yuri Grinder | building | 600 | YAWEAP+YACNST | 建造厂 | 否 | - |
| YAPOWR | Yuri Bio Reactor | building | 600 | YACNST | 建造厂 | 否 | - |
| NAPSIS | Yuri Psychic Sensor | building | 1000 | YAWEAP+YACNST | 建造厂 | 否 | - |
| YAGGUN | Yuri Gattling Cannon | building | 1000 | BARRACKS+YACNST | 建造厂 | 否 | - |
| YAYARD | Yuri Submarine Pen | building | 1000 | YABRCK+YACNST | 建造厂(并作UnitType工厂) | 是 | - |
| YAPSYT | Yuri Psychic Tower | building | 1500 | NAPSIS+YACNST | 建造厂 | 否 | - |
| YATECH | Yuri Battle Lab | building | 2000 | YAWEAP+YACNST+RADAR | 建造厂 | 否 | - |
| YAWEAP | Yuri War Factory | building | 2000 | YABRCK+YACNST | 建造厂(并作UnitType工厂) | 否 | - |
| NACLON | Yuri Cloning Vats | building | 2500 | YATECH+YACNST | 建造厂 | 否 | - |
| YAGNTC | Yuri Genetic Mutator Device | building | 2500 | YATECH+YACNST | 建造厂 | 否 | - |
| YAPPET | Yuri Puppet Master | building | 5000 | YATECH+YACNST | 建造厂 | 否 | - |
| INIT | Yuri Initiate | infantry | 200 | YABRCK | 兵营 | 否 | - |
| BRUTE | Yuri Brute | infantry | 500 | YABRCK | 兵营 | 否 | - |
| YENGINEER | Yuri Engineer | infantry | 500 | Barracks | 兵营 | 否 | 排除英国/法国/德国/美国/韩国/俄国/古巴/利比亚/伊拉克 |
| VIRUS | Yuri Virus | infantry | 700 | YABRCK+RADAR | 兵营 | 否 | - |
| YURI | Yuri Clone | infantry | 800 | YABRCK+NAPSIS | 兵营 | 否 | - |
| PTROOP | Psi-Corp Trooper | infantry | 1000 | BARRACKS | 兵营 | 否 | 需窃取尤里科技 |
| YURIPR | Yuri Prime | infantry | 1500 | YABRCK+YATECH | 兵营 | 否 | - |
| CIVAN | Chrono Ivan | infantry | 1750 | BARRACKS | 兵营 | 否 | 需窃取苏军科技 |
| CCOMAND | Chrono Commando | infantry | 2000 | BARRACKS | 兵营 | 否 | 需窃取盟军科技 |
| YTNK | Gattling Tank | vehicle | 600 | YAWEAP | 战车工厂 | 否 | - |
| LTNK | Lasher Light Tank | vehicle | 700 | YAWEAP | 战车工厂 | 否 | - |
| YHVR | Hover Transport Yuri | vehicle | 900 | YAYARD | 船厂 | 是 | - |
| CAOS | Chaos Drone | vehicle | 1000 | YAWEAP | 战车工厂 | 否 | - |
| TELE | Magnetron | vehicle | 1000 | YAWEAP+NAPSIS | 战车工厂 | 否 | - |
| DISK | Floating Disk | vehicle | 1750 | YAWEAP+YATECH | 战车工厂 | 否 | - |
| MIND | Master Mind | vehicle | 1750 | YAWEAP+YATECH | 战车工厂 | 否 | - |
| BSUB | Yuri Boomer | vehicle | 2000 | YAYARD+RADAR | 船厂 | 是 | - |
| PCV | Yuri Construction Vehicle | vehicle | 3000 | YAWEAP+YAGRND | 战车工厂 | 否 | - |


### 2.5 数量汇总

| 模式 | 规则口径 raw（1≤TL≤10 & cost>0 的唯一 ID） | 阵营有效可造（含需窃取科技） 盟/苏/尤 | 有效唯一 ID | 不含需窃取科技的唯一 ID |
|---|---:|---|---:|---:|
| battle | 125 | 50/45/34 | 123 | 120 |
| meat | 80 | 25/26/19 | 64 | 61 |
| naval | 102 | 41/38/27 | 100 | 97 |
| mw | 118 | 47/43/32 | 116 | 113 |


## 3. 被禁用清单与战术意义

`disabled_vs_battle.csv` 用两种方式记录：(a) 自身 `TechLevel` 被改为 11；(b) 自身 TechLevel 合法但所有阵营前置断链（间接不可达）。下表列出全部直接禁用和全部间接不可达项。

### 直接 TechLevel 禁用项（对比 battle 规则口径）

| 模式 | ID | 名称 | 类型 | Cost | battle TL → 模式 TL | 战术意义 |
|---|---|---|---|---:|---|---|
| meat | AMCV | Allied Construction Vehicle | vehicle | 3000 | 10→11 | 盟军基地车；禁后不能补造/扩张分基地（初始 MCV 仍可部署；mcvRedeploy 只能让原建造厂重新打包，不是新造） |
| meat | APOC | Apocalypse | vehicle | 1750 | 7→11 | 苏军顶级重坦；禁后苏军地面最高档降到 Rhino/Tesla Tank，缺少高血量攻城核心 |
| meat | ATESLA | Allied Prism Cannon | building | 1500 | 6→11 | 盟军光棱塔；禁后盟军基地高级防御降级（仍可造 NASAM/NAFLAK，TL10） |
| meat | BFRT | Battle Fortress | vehicle | 2000 | 10→11 | 盟军战斗要塞；禁后盟军缺少可载兵的高血量终局坦克 |
| meat | BORIS | Boris | infantry | 1500 | 9→11 | 苏军英雄；禁后无远程召唤米格/狙击步兵的战术点杀 |
| meat | CAOS | Chaos Drone | vehicle | 1000 | 4→11 | 混沌无人机；禁后尤里失去干扰/爆破无人机 |
| meat | CLEG | Chrono Legionnaire | infantry | 1500 | 10→11 | 超时空军团兵；禁后无传送抹除建筑/坦克的手段 |
| meat | DISK | Floating Disk | vehicle | 1750 | 2→11 | 镭射浮碟；禁后尤里失去可攻可守的飞行支援 |
| meat | GACSPH | Allied Chrono Sphere | building | 2500 | 10→11 | 盟军超时空球（2500）；超级武器禁用 |
| meat | GAGAP | Allied Gap Generator | building | 1000 | 7→11 | 盟军裂缝产生器；禁后无防侦察/遮图 |
| meat | GAOREP | Allied Ore Processor | building | 2500 | 10→11 | 盟军矿石精炼器；禁/无精炼厂后失去采矿加成 |
| meat | GAROBO | Allied Robot Control Center | building | 600 | 10→11 | 盟军机器人控制中心；禁后 ROBO 机器人坦克不可达 |
| meat | GASPYSAT | Allied SpySat Uplink | building | 1500 | 9→11 | 盟军间谍卫星；禁后无全图持续视野 |
| meat | GATECH | Allied Battle Lab | building | 2000 | 8→11 | 盟军作战实验室；禁后盟军 T3/高级单位/超武全部断链 |
| meat | GAWEAT | Allied Weather Controller | building | 5000 | 10→11 | 盟军天气控制器（5000）；超级武器禁用 |
| meat | GAYARD | Allied Shipyard | building | 1000 | 4→11 | 盟军船厂；禁后无盟军海军（船厂前置链整体不可用） |
| meat | GHOST | SEAL | infantry | 1000 | 9→11 | 海豹突击队；禁后盟军失去 C4 拆建筑/反步兵特种兵 |
| meat | IVAN | Crazy Ivan | infantry | 600 | 5→11 | 疯狂伊万；禁后苏军失去 C4 炸弹/拆建筑特化 |
| meat | JUMPJET | Rocketeer | infantry | 600 | 3→11 | 盟军火箭飞行兵；禁后失去廉价飞行反装甲/偷家 |
| meat | MGTK | Mirage Tank | vehicle | 1000 | 9→11 | 盟军幻影坦克；禁后盟军失去隐形伏击/远程反装甲主力 |
| meat | MIND | Master Mind | vehicle | 1750 | 2→11 | 精神控制车（Master Mind）；禁后尤里失去群体心灵控制 |
| meat | NACLON | Yuri Cloning Vats | building | 2500 | 9→11 | 尤里复制中心；禁后不能复制步兵 |
| meat | NAIRON | Soviet Iron Curtain Device | building | 2500 | 10→11 | 苏军铁幕（2500）；超级武器禁用 |
| meat | NAMISL | Soviet Nuclear Missile Silo | building | 5000 | 10→11 | 苏军核弹井（5000）；超级武器禁用 |
| meat | NANRCT | Soviet Nuclear Reactor | building | 1000 | 9→11 | 苏军核电站；禁后只能用 NAPOWR（150 电力），高科电力更紧张 |
| meat | NATECH | Soviet Battle Lab | building | 2000 | 7→11 | 苏军作战实验室；禁后苏军 T3/高级单位/超武全部断链 |
| meat | NAYARD | Soviet Shipyard | building | 1000 | 2→11 | 苏军船厂；禁后无苏军海军 |
| meat | ORCA | Intruder | aircraft | 1200 | 3→11 | 盟军入侵者战机；禁后盟军无常规机场攻击机（韩国 BEAG 未被覆盖，仍可造） |
| meat | PCV | Yuri Construction Vehicle | vehicle | 3000 | 10→11 | 尤里基地车；同上，无法新造基地车 |
| meat | SCHP | Soviet Siege Chopper | vehicle | 1100 | 7→11 | 苏军武装直升机；禁后苏军失去直升机对地/对空骚扰 |
| meat | SMCV | Soviet Construction Vehicle | vehicle | 3000 | 10→11 | 苏军基地车；同上，无法新造基地车 |
| meat | SPY | Spy | infantry | 1000 | 5→11 | 间谍；禁后无偷科技/偷电/渗透 |
| meat | SREF | Prism Tank | vehicle | 1200 | 8→11 | 盟军光棱坦克；禁后失去超远距离溅射拆建筑/清步兵 |
| meat | TANY | Tanya | infantry | 1500 | 9→11 | 盟军英雄 Tanya；禁后无 C4 爆破与高速反步兵 |
| meat | TELE | Magnetron | vehicle | 1000 | 2→11 | 磁电坦克；禁后尤里失去把坦克吸起/投掷的攻城控制 |
| meat | TESLA | Soviet Tesla Coil | building | 1500 | 5→11 | 苏军磁暴线圈；禁后苏军基地高级防御降级（仍可造 NAFLAK/NASAM，TL10） |
| meat | V3 | V3 Launcher | vehicle | 800 | 3→11 | 苏军 V3 火箭车；禁后苏军失去超远射程攻城炮兵 |
| meat | YAGNTC | Yuri Genetic Mutator Device | building | 2500 | 10→11 | 尤里基因突变器（2500）；超级武器禁用 |
| meat | YAPPET | Yuri Puppet Master | building | 5000 | 10→11 | 尤里 Puppet Master（5000）；超级武器禁用 |
| meat | YAPSYT | Yuri Psychic Tower | building | 1500 | 7→11 | 尤里心灵控制塔；禁后尤里基地防御少一环（YAGGUN 仍在） |
| meat | YATECH | Yuri Battle Lab | building | 2000 | 8→11 | 尤里作战实验室；禁后尤里 T3/高级单位/超武全部断链 |
| meat | YAYARD | Yuri Submarine Pen | building | 1000 | 4→11 | 尤里潜艇坞；禁后无尤里海军 |
| meat | YURI | Yuri Clone | infantry | 800 | 10→11 | 尤里复制人（心灵控制步兵）；禁后尤里基础控场削弱 |
| meat | YURIPR | Yuri Prime | infantry | 1500 | 10→11 | 尤里 Prime；禁后尤里失去英雄级心灵控制 |
| meat | ZEP | Kirov Airship | vehicle | 2000 | 10→11 | 苏军基洛夫空艇；禁后无重装战略轰炸 |
| naval | APOC | Apocalypse | vehicle | 1750 | 7→11 | 苏军顶级重坦；禁后苏军地面最高档降到 Rhino/Tesla Tank，缺少高血量攻城核心 |
| naval | CAOS | Chaos Drone | vehicle | 1000 | 4→11 | 混沌无人机；禁后尤里失去干扰/爆破无人机 |
| naval | CLEG | Chrono Legionnaire | infantry | 1500 | 10→11 | 超时空军团兵；禁后无传送抹除建筑/坦克的手段 |
| naval | DISK | Floating Disk | vehicle | 1750 | 2→11 | 镭射浮碟；禁后尤里失去可攻可守的飞行支援 |
| naval | GACSPH | Allied Chrono Sphere | building | 2500 | 10→11 | 盟军超时空球（2500）；超级武器禁用 |
| naval | GAWEAT | Allied Weather Controller | building | 5000 | 10→11 | 盟军天气控制器（5000）；超级武器禁用 |
| naval | HTNK | Rhino Heavy Tank | vehicle | 900 | 2→11 | 苏军犀牛主战坦克；禁后苏军失去基础装甲主力（仍有 Flak Track/Tesla Tank/Desolater） |
| naval | JUMPJET | Rocketeer | infantry | 600 | 3→11 | 盟军火箭飞行兵；禁后失去廉价飞行反装甲/偷家 |
| naval | LTNK | Lasher Light Tank | vehicle | 700 | 2→11 | 尤里狂风轻型坦克；禁后尤里地面只剩 Gattling Tank/Brute 等 |
| naval | MGTK | Mirage Tank | vehicle | 1000 | 9→11 | 盟军幻影坦克；禁后盟军失去隐形伏击/远程反装甲主力 |
| naval | MIND | Master Mind | vehicle | 1750 | 2→11 | 精神控制车（Master Mind）；禁后尤里失去群体心灵控制 |
| naval | MTNK | Grizzly Battle Tank | vehicle | 700 | 2→11 | 盟军灰熊主战坦克；禁后盟军陆军失去中型坦克主力（仍有 IFV/坦克杀手/Tanya 等） |
| naval | NAIRON | Soviet Iron Curtain Device | building | 2500 | 10→11 | 苏军铁幕（2500）；超级武器禁用 |
| naval | NAMISL | Soviet Nuclear Missile Silo | building | 5000 | 10→11 | 苏军核弹井（5000）；超级武器禁用 |
| naval | ORCA | Intruder | aircraft | 1200 | 3→11 | 盟军入侵者战机；禁后盟军无常规机场攻击机（韩国 BEAG 未被覆盖，仍可造） |
| naval | SCHP | Soviet Siege Chopper | vehicle | 1100 | 7→11 | 苏军武装直升机；禁后苏军失去直升机对地/对空骚扰 |
| naval | SHAD | BlackHawk Transport | vehicle | 1000 | 7→11 | 盟军 BlackHawk 运输直升机；海战禁用空中运输/机降 |
| naval | SREF | Prism Tank | vehicle | 1200 | 8→11 | 盟军光棱坦克；禁后失去超远距离溅射拆建筑/清步兵 |
| naval | TELE | Magnetron | vehicle | 1000 | 2→11 | 磁电坦克；禁后尤里失去把坦克吸起/投掷的攻城控制 |
| naval | V3 | V3 Launcher | vehicle | 800 | 3→11 | 苏军 V3 火箭车；禁后苏军失去超远射程攻城炮兵 |
| naval | YAGNTC | Yuri Genetic Mutator Device | building | 2500 | 10→11 | 尤里基因突变器（2500）；超级武器禁用 |
| naval | YAPPET | Yuri Puppet Master | building | 5000 | 10→11 | 尤里 Puppet Master（5000）；超级武器禁用 |
| naval | ZEP | Kirov Airship | vehicle | 2000 | 10→11 | 苏军基洛夫空艇；禁后无重装战略轰炸 |
| mw | CMIN | Chrono Miner | vehicle | 1400 | 1→11 | 盟军超时空矿车；同上 |
| mw | GAOREP | Allied Ore Processor | building | 2500 | 10→11 | 盟军矿石精炼器；禁/无精炼厂后失去采矿加成 |
| mw | GAREFN | Allied Ore Refinery | building | 2000 | 1→11 | 盟军矿石精炼厂；mw 禁炼油厂，改走无矿经济 |
| mw | HARV | War Miner | vehicle | 1400 | 1→11 | 苏军矿车；与炼油厂一起禁，mw 无采矿收入 |
| mw | NAREFN | Soviet Ore Refinery | building | 2000 | 1→11 | 苏军矿石精炼厂；同上 |
| mw | SMIN | Slave Miner | vehicle | 1750 | 1→11 | 尤里奴隶矿车；同上 |
| mw | YAREFN | Yuri Ore Refinery | building | 1750 | 1→11 | 尤里矿石精炼厂；同上（标准局还自带奴隶/矿车经济，mw 全无） |

### 间接不可达（自身 TechLevel 未升到 11，但前置被禁）

| 模式 | 不可达项 | 原因/分类 |
|---|---|---|
| meat | AEGIS, BSUB, CARRIER, DEST, DLPH, DRED, HYD, LCRF, SAPC, SQD, SUB, YHVR | 船厂(GAYARD/NAYARD/YAYARD)被禁 → 海军全链路不可达 |
| meat | NAINDP, ROBO | GAROBO/NATECH 被禁 → ROBO/NAINDP 断链 |

> 注：meat 中 `NAFLAK` 与 `NASAM` 仅被改为 `TechLevel=10`（未禁）；默认房间 `TechLevel=10` 下仍可建造，只是变为高门槛；若房间 TechLevel<10 才会锁。`GAAIRC/NARADR/NAPSIS` 在 meat/naval 均未被禁，雷达本身仍可造。


补充核实：
- **meat 雷达没有被禁**：`GAAIRC`（TechLevel 3，Pre GAREFN+GACNST）、`NARADR`（3，NAREFN+NACNST）、`NAPSIS`（3，YACNST+PROC）均不在 `MPMeatMD.ini` 的覆盖中，`buildable_meat.md` 也可查到。影响：`GATECH/NATECH/YATECH` 被禁，所以雷达**不再**解锁实验室/超武/高阶科技；雷达仍提供小地图、`BEAG`（RADAR）、`TTNK`（NARADR）、`SNIPE/TNKD/DESO/TERROR/DTRUCK`（RADAR）、`FLAKT/IVAN/VIRUS` 等本国专属或雷达门槛单位，以及 `AMRADR/GAAIRC` 的机场/美国伞兵能力。`NAFLAK/NASAM` 的前置本来就是兵营+建造厂，被改成 TechLevel=10，在默认房间 TechLevel=10 下仍可造。
- **meat 仍保留的地面/可用高阶**：`MTNK/HTNK/LTNK`（基础主战坦克）、`IFV/HTK/DRON/YTNK`、`TTNK`（TL10，需 NARADR）、`DESO`、`TERROR`、`DTRUCK`、`SNIPE`、`TNKD`、`YAGGUN`、`YAGRND`、`GADEPT/NADEPT`、`NAPSIS`；`SHAD` 与韩国 `BEAG` 未被覆盖仍可造。
- **naval 仍保留的陆战/特种**：`FV/HTK/DRON/YTNK/TNKD/TTNK/DESO/TERROR`、`BFRT`（需 GATECH）、`TANY/GHOST/SPY/IVAN/BORIS`、尤里 `INIT/BRUTE/VIRUS/YURI/YURIPR` 等；被削掉的是三族主战坦克与 `APOC/MGTK/SREF/V3` 等重型/远程装甲，以及 `ORCA/JUMPJET/ZEP/SHAD/SCHP` 与超武。海军单位（`DEST/SUB/BSUB/AEGIS/HYD/SQD/DLPH/CARRIER/DRED/LCRF/SAPC/YHVR`）均保留；`BEAG` 仍可造，因此韩国保有 Black Eagle 空军。
- **mw 的间接影响**：`GAOREP` 禁用、三族精炼厂/矿车禁用；但 `NAINDP` 仍可造（前置已改 `NATECH,NACNST`），`NACLON` 仍可造；`GAREFN/NAREFN/YAREFN` 与 `HARV/CMIN/SMIN` 全部不可造意味着**无矿石收入**，四类矿 `GrowthPercentage/SpreadPercentage=0` 意味着即使有敌方残留矿车也几乎无再生收益。

## 4. 前置链 DAG 分析

### 4.1 解析方法与拓扑层

`Prerequisite` 中出现的通用 token 按阵营解析：`POWER`→`GAPOWR/NAPOWR/YAPOWR`，`PROC`→`GAREFN/NAREFN/YAREFN`，`BARRACKS/Barracks`→`GAPILE/NAHAND/YABRCK`，`RADAR`→`GAAIRC/NARADR/NAPSIS`（美国为 `AMRADR`），`TECH`→`GATECH/NATECH/YATECH`。DAG 拓扑层定义为“从己方建造厂出发的最长前置距离”（建造厂 L0）。未发现前置环；唯一词法异常 `YADOG/YDOG` 的不可达已在上文说明。

拓扑层的关键差异：standard 三族实验室都在 **L4**；mw 盟军/苏军实验室仍为 **L4**（但删掉精炼厂节点），**尤里 mw 实验室变为 L5**——因为 `NAPSIS` 被改成依赖 `YAWEAP`（L3），使 `NAPSIS` L4、`YATECH` L5。标准局尤里的 `NAPSIS` 与 `YAWEAP` 都可从 L2 的精炼厂直接到达（均在 L3），实验室 L4。这是 mw 尤里科技并不比标准局“线性变快”的原因。

### 4.2 关键节点最早前置链（全模式对比）

每格格式：`拓扑有序前置链 [总成本, 满电力总时间]`；`—` 表示该模式不可达/被禁。链已包含补足电力的额外电厂（如标准盟军实验室链 `GAPOWR+GAPILE+GAREFN+GAAIRC+GAWEAP+GATECH` 需 2 座 GAPOWR，总成本 9100 而非 8300）。

#### 盟军 关键节点最早前置链与成本/时间

| 节点 | battle | meat | naval | mw |
|---|---|---|---|---|
| 电厂 | 电厂 [800cr, 0.504min] | 电厂 [800cr, 0.504min] | 电厂 [800cr, 0.504min] | 电厂 [800cr, 0.504min] |
| 兵营 | 电厂→兵营 [1300cr, 0.819min] | 电厂→兵营 [1300cr, 0.819min] | 电厂→兵营 [1300cr, 0.819min] | 电厂→兵营 [1300cr, 0.819min] |
| 精炼厂 | 电厂→精炼厂 [2800cr, 1.764min] | 电厂→精炼厂 [2800cr, 1.764min] | 电厂→精炼厂 [2800cr, 1.764min] | — |
| 战车工厂 | 电厂→兵营→精炼厂→战工厂 [5300cr, 3.339min] | 电厂→兵营→精炼厂→战工厂 [5300cr, 3.339min] | 电厂→兵营→精炼厂→战工厂 [5300cr, 3.339min] | 电厂→兵营→战工厂 [3300cr, 2.079min] |
| 雷达 | 电厂→精炼厂→雷达 [3800cr, 2.394min] | 电厂→精炼厂→雷达 [3800cr, 2.394min] | 电厂→精炼厂→雷达 [3800cr, 2.394min] | 电厂→兵营→雷达 [2300cr, 1.449min] |
| 作战实验室 | 电厂→兵营→精炼厂→雷达→战工厂→实验室 [9100cr, 5.733min] | — | 电厂→兵营→精炼厂→雷达→战工厂→实验室 [9100cr, 5.733min] | 电厂→兵营→雷达→战工厂→实验室 [6300cr, 3.969min] |
| 船厂 | 电厂→精炼厂→船厂 [3800cr, 2.394min] | — | 电厂→精炼厂→船厂 [3800cr, 2.394min] | 电厂→船厂 [1800cr, 1.134min] |
| 超武-便宜(2500) | 电厂→兵营→精炼厂→雷达→战工厂→实验室→超时空球 [12400cr, 7.812min] | — | — | 电厂→兵营→雷达→战工厂→实验室→超时空球 [9600cr, 6.048min] |
| 超武-昂贵(5000) | 电厂→兵营→精炼厂→雷达→战工厂→实验室→天气控制器 [14900cr, 9.387min] | — | — | 电厂→兵营→雷达→战工厂→实验室→天气控制器 [12100cr, 7.623min] |
| 矿石精炼器/工业工厂 | 电厂→兵营→精炼厂→雷达→战工厂→实验室→矿石精炼器 [12400cr, 7.812min] | — | 电厂→兵营→精炼厂→雷达→战工厂→实验室→矿石精炼器 [12400cr, 7.812min] | — |

#### 苏联 关键节点最早前置链与成本/时间

| 节点 | battle | meat | naval | mw |
|---|---|---|---|---|
| 电厂 | 电厂 [600cr, 0.378min] | 电厂 [600cr, 0.378min] | 电厂 [600cr, 0.378min] | 电厂 [600cr, 0.378min] |
| 兵营 | 电厂→兵营 [1100cr, 0.693min] | 电厂→兵营 [1100cr, 0.693min] | 电厂→兵营 [1100cr, 0.693min] | 电厂→兵营 [1100cr, 0.693min] |
| 精炼厂 | 电厂→精炼厂 [2600cr, 1.638min] | 电厂→精炼厂 [2600cr, 1.638min] | 电厂→精炼厂 [2600cr, 1.638min] | — |
| 战车工厂 | 电厂→兵营→精炼厂→战工厂 [5100cr, 3.213min] | 电厂→兵营→精炼厂→战工厂 [5100cr, 3.213min] | 电厂→兵营→精炼厂→战工厂 [5100cr, 3.213min] | 电厂→兵营→战工厂 [3100cr, 1.953min] |
| 雷达 | 电厂→精炼厂→雷达 [3600cr, 2.268min] | 电厂→精炼厂→雷达 [3600cr, 2.268min] | 电厂→精炼厂→雷达 [3600cr, 2.268min] | 电厂→兵营→雷达 [2100cr, 1.323min] |
| 作战实验室 | 电厂→兵营→精炼厂→雷达→战工厂→实验室 [8700cr, 5.481min] | — | 电厂→兵营→精炼厂→雷达→战工厂→实验室 [8700cr, 5.481min] | 电厂→兵营→雷达→战工厂→实验室 [6700cr, 4.221min] |
| 船厂 | 电厂→精炼厂→船厂 [3600cr, 2.268min] | — | 电厂→精炼厂→船厂 [3600cr, 2.268min] | 电厂→船厂 [1600cr, 1.008min] |
| 超武-便宜(2500) | 电厂→兵营→精炼厂→雷达→战工厂→实验室→铁幕 [11800cr, 7.434min] | — | — | 电厂→兵营→雷达→战工厂→实验室→铁幕 [9800cr, 6.174min] |
| 超武-昂贵(5000) | 电厂→兵营→精炼厂→雷达→战工厂→实验室→核弹井 [14300cr, 9.009min] | — | — | 电厂→兵营→雷达→战工厂→实验室→核弹井 [12300cr, 7.749min] |
| 矿石精炼器/工业工厂 | 电厂→兵营→精炼厂→雷达→战工厂→实验室→工业工厂 [11800cr, 7.434min] | — | 电厂→兵营→精炼厂→雷达→战工厂→实验室→工业工厂 [11800cr, 7.434min] | 电厂→兵营→雷达→战工厂→实验室→工业工厂 [9800cr, 6.174min] |

#### 尤里 关键节点最早前置链与成本/时间

| 节点 | battle | meat | naval | mw |
|---|---|---|---|---|
| 电厂 | 电厂 [600cr, 0.378min] | 电厂 [600cr, 0.378min] | 电厂 [600cr, 0.378min] | 电厂 [600cr, 0.378min] |
| 兵营 | 电厂→兵营 [1100cr, 0.693min] | 电厂→兵营 [1100cr, 0.693min] | 电厂→兵营 [1100cr, 0.693min] | 电厂→兵营 [1100cr, 0.693min] |
| 精炼厂 | 电厂→精炼厂 [2350cr, 1.646min] | 电厂→精炼厂 [2350cr, 1.646min] | 电厂→精炼厂 [2350cr, 1.646min] | — |
| 战车工厂 | 电厂→兵营→精炼厂→战工厂 [4850cr, 3.221min] | 电厂→兵营→精炼厂→战工厂 [4850cr, 3.221min] | 电厂→兵营→精炼厂→战工厂 [4850cr, 3.221min] | 电厂→兵营→战工厂 [3100cr, 1.953min] |
| 雷达 | 电厂→精炼厂→心灵探测器 [3350cr, 2.276min] | 电厂→精炼厂→心灵探测器 [3350cr, 2.276min] | 电厂→精炼厂→心灵探测器 [3350cr, 2.276min] | 电厂→兵营→战工厂→心灵探测器 [4100cr, 2.583min] |
| 作战实验室 | 电厂→兵营→精炼厂→心灵探测器→战工厂→实验室 [8450cr, 5.489min] | — | 电厂→兵营→精炼厂→心灵探测器→战工厂→实验室 [8450cr, 5.489min] | 电厂→兵营→战工厂→心灵探测器→实验室 [6700cr, 4.221min] |
| 船厂 | 电厂→精炼厂→船厂 [3350cr, 2.276min] | — | 电厂→精炼厂→船厂 [3350cr, 2.276min] | 电厂→兵营→船厂 [2100cr, 1.323min] |
| 超武-便宜(2500) | 电厂→兵营→精炼厂→心灵探测器→战工厂→实验室→基因突变器 [11550cr, 7.442min] | — | — | 电厂→兵营→战工厂→心灵探测器→实验室→基因突变器 [9800cr, 6.174min] |
| 超武-昂贵(5000) | 电厂→兵营→精炼厂→心灵探测器→战工厂→实验室→心灵支配仪 [14050cr, 9.017min] | — | — | 电厂→兵营→战工厂→心灵探测器→实验室→心灵支配仪 [12300cr, 7.749min] |
| 矿石精炼器/工业工厂 | 电厂→兵营→精炼厂→心灵探测器→战工厂→实验室→复制中心 [11550cr, 7.442min] | — | 电厂→兵营→精炼厂→心灵探测器→战工厂→实验室→复制中心 [11550cr, 7.442min] | 电厂→兵营→战工厂→心灵探测器→实验室→复制中心 [9800cr, 6.174min] |

> 口径：结构队列串行、满电力；总计已补足 `Power` 差额所需的额外电厂（`extra_power_plants` 见 CSV）。不包含建造厂（初始 MCV 部署，0 成本），不包含矿车/工程师/防御；Yuri 精炼厂已含 `BuildTimeMultiplier=1.15`。


### 4.3 mw 前置改写逐项与“无精炼厂怎么满足”

`MPMWMD.ini` 真正改名/改前置的关键项（`&` 表示原逗号；完整列表在 `mw_overrides.csv`）：

| Section | Key | battle 值 | mw 值 | 影响 |
|---|---|---|---|---|
| aboreus | growthpercentage | .06 | 0 | 资源不生长 |
| aboreus | spreadpercentage | .06 | 0 | 资源不扩散 |
| amradr | prerequisite | GAREFN&GACNST | GAPILE&GACNST | 美国雷达/空指部前置改为 GAPILE+GACNST（跳过精炼厂） |
| cmin | techlevel | 1 | 11 | 盟军矿车禁用 |
| engineer | allowedtostartinmultiplayer | no | yes | 工程师允许开局单位（但正式赛 unitCount=0，不改变开局无单位） |
| gaairc | prerequisite | GAREFN&GACNST | GAPILE&GACNST | 盟军雷达前置改为 GAPILE+GACNST（跳过精炼厂） |
| gaorep | techlevel | 10 | 11 | 盟军矿石精炼器禁用 |
| garefn | techlevel | 1 | 11 | 盟军精炼厂禁用（TL 1→11） |
| gaweap | prerequisite | PROC&GAPILE&GACNST | GAPILE&GACNST | 战工厂前置去掉 PROC（精炼厂），只需 GAPILE+GACNST；兵营后直接战工厂 |
| gayard | prerequisite | PROC&POWER&GACNST | POWER&GACNST | 船厂前置改为 POWER+GACNST（无需兵营/精炼厂），开局可最早出船厂 |
| harv | techlevel | 1 | 11 | 苏军矿车禁用 |
| naindp | prerequisite | NATECH&PROC&NACNST | NATECH&NACNST | 工业工厂改为 NATECH+NACNST（无精炼厂仍可造） |
| napsis | prerequisite | YACNST&PROC | YAWEAP&YACNST | 尤里雷达改为 YAWEAP+YACNST（不再直接需 PROC，但需战工厂，雷达反而更晚） |
| naradr | prerequisite | NAREFN&NACNST | NAHAND&NACNST | 苏军雷达前置改为 NAHAND+NACNST（跳过精炼厂） |
| narefn | techlevel | 1 | 11 | 苏军精炼厂禁用 |
| naweap | prerequisite | PROC&NAHAND&NACNST | NAHAND&NACNST | 战工厂前置去掉 PROC；NAHAND+NACNST；跳过精炼厂 |
| nayard | prerequisite | PROC&POWER&NACNST | POWER&NACNST | 船厂前置改为 POWER+NACNST（无需精炼厂/兵营） |
| riparius | growthpercentage | .06 | 0 | 矿石不生长/不扩散（资源四类全为 0） |
| riparius | spreadpercentage | .06 | 0 | 资源不扩散 |
| sengineer | allowedtostartinmultiplayer | no | yes | 允许该工程师作为开局单位（正式赛 unitCount=0 仍无开局单位） |
| smin | techlevel | 1 | 11 | 尤里奴隶矿车禁用 |
| vinifera | growthpercentage | .06 | 0 | 资源不生长 |
| vinifera | spreadpercentage | .06 | 0 | 资源不扩散 |
| yarefn | techlevel | 1 | 11 | 尤里精炼厂禁用 |
| yaweap | prerequisite | PROC&YABRCK&YACNST | YABRCK&YACNST | 战工厂前置改为 YABRCK+YACNST；跳过精炼厂 |
| yayard | prerequisite | YACNST&POWER&PROC | YABRCK&YACNST | 潜艇坞前置改为 YABRCK+YACNST（需兵营，但 YABRCK 自身需 POWER；无需精炼厂） |
| yengineer | allowedtostartinmultiplayer | no | yes | 允许该工程师作为开局单位（正式赛 unitCount=0 仍无开局单位） |


**无精炼厂（PROC）时的满足方式**：
- **战工厂**：`GAWEAP: PROC,GAPILE,GACNST → GAPILE,GACNST`；`NAWEAP: PROC,NAHAND,NACNST → NAHAND,NACNST`；`YAWEAP: PROC,YABRCK,YACNST → YABRCK,YACNST`。即 **电厂→兵营→战工厂**（三族都是这个顺序），不再需要 2000 cr 精炼厂。mw 盟军战工厂 3300 cr / 2.079 min（标准 5300 cr / 3.339 min，省 2000 cr 与 1.260 min）；苏军 3100 / 1.953（标准 5100 / 3.213）；尤里 3100 / 1.953（标准 4850 / 3.221，省 1750 cr / 1.268 min）。
- **雷达**：`GAAIRC/AMRADR: GAREFN,GACNST → GAPILE,GACNST`；`NARADR: NAREFN,NACNST → NAHAND,NACNST`；`NAPSIS: YACNST,PROC → YAWEAP,YACNST`。盟/苏雷达只需兵营，比标准局**提前 0.945 min、省 1500 cr**（盟 2300/1.449 vs 3800/2.394；苏 2100/1.323 vs 3600/2.268）；尤里因为要战工厂，雷达从标准 3350/2.276 变为 4100/2.583（**慢 0.307 min、贵 750 cr**），且实验室拓扑加深到 L5。
- **船厂**：`GAYARD: PROC,POWER,GACNST → POWER,GACNST`；`NAYARD: PROC,POWER,NACNST → POWER,NACNST`；`YAYARD: YACNST,POWER,PROC → YABRCK,YACNST`。盟/苏船厂只需 **电厂（POWER）+建造厂**，连兵营都不需要：盟 1800/1.134（标准 3800/2.394，省 2000/1.260）；苏 1600/1.008（标准 3600/2.268，省 2000/1.260）；尤里需兵营（而兵营自身需 POWER），2100/1.323（标准 3350/2.276，省 1250/0.953）。
- **工业工厂**：`NAINDP: NATECH,PROC,NACNST → NATECH,NACNST`，所以 mw 仍可造工业工厂（造价 2500，需实验室+建造厂）。
- **资源建筑**：`GAREFN/NAREFN/YAREFN`、`HARV/CMIN/SMIN` 全部 TechLevel=11，且 `Riparius/Cruentus/Vinifera/Aboreus` 的 Growth/Spread 全为 0；mw 不再有“精炼厂开局”。

## 5. 国家专属单位与模式可用性矩阵

判定规则：`Owner` 先过滤阵营，再用 `RequiredHouses`（必需国家）/`ForbiddenHouses`（禁止国家）锁国；美国使用 `AMRADR` 时，`RADAR` token 解析为 `AMRADR`（美国不能造 `GAAIRC`）。四种模式中这 9 项全部可用（表中“可/禁”按国家专属 + 完整前置链 + 模式 TechLevel 计算，等价于该国实际可造性）。

| 国家(代码) | 专属项 | 类型 | 规则前置 | battle | meat | naval | mw | 说明 |
|---|---|---|---|:---:|:---:|:---:|:---:|---|
| 美国 (Americans) | AMRADR Allied American Airforce Command Headquarters | building | GAREFN+GACNST | 可 | 可 | 可 | 可 | Owner 字段含全部10国，但 RequiredHouses=Americans；美国用 AMRADR 替代 GAAIRC（GAAIRC ForbiddenHouses=Americans） |
| 韩国 (Alliance) | BEAG Black Eagle | aircraft | RADAR | 可 | 可 | 可 | 可 | RequiredHouses=Alliance(韩国)；ORCA 对韩国 Forbidden |
| 法国 (French) | GTGCAN Allied Grand Cannon | building | RADAR+GACNST | 可 | 可 | 可 | 可 | RequiredHouses=French；前置 RADAR+GACNST |
| 德国 (Germans) | TNKD Tank Destroyer | vehicle | GAWEAP+RADAR | 可 | 可 | 可 | 可 | RequiredHouses=Germans；前置 GAWEAP+RADAR |
| 英国 (British) | SNIPE Sniper | infantry | GAPILE+RADAR | 可 | 可 | 可 | 可 | RequiredHouses=British；TechLevel=1 但需 GAPILE+RADAR |
| 利比亚 (Africans) | DTRUCK Demolitions Truck | vehicle | NAWEAP+RADAR | 可 | 可 | 可 | 可 | RequiredHouses=Africans；TechLevel=10，需 NAWEAP+RADAR |
| 伊拉克 (Arabs) | DESO Desolater | infantry | NAHAND+RADAR | 可 | 可 | 可 | 可 | RequiredHouses=Arabs；TechLevel=8，需 NAHAND+RADAR |
| 古巴 (Confederation) | TERROR Terrorist | infantry | NAHAND+RADAR | 可 | 可 | 可 | 可 | RequiredHouses=Confederation；TechLevel=5，需 NAHAND+RADAR |
| 俄国 (Russians) | TTNK Tesla Tank | vehicle | NAWEAP+NARADR | 可 | 可 | 可 | 可 | RequiredHouses=Russians；TechLevel=10，需 NAWEAP+NARADR |

补充：
- **美国（AMRADR/GAAIRC）**：两建筑 `Owner` 原文均为 `British,French,Germans,Americans,Alliance,Russians,Confederation,Africans,Arabs,YuriCountry`（10 国全含，不能单看 Owner）；`GAAIRC ForbiddenHouses=Americans`，`AMRADR RequiredHouses=Americans`。两者均 Cost=1000、TechLevel=3、提供雷达/机场；AMRADR 是美国伞兵/空降能力载体。标准/meat/naval 前置 `GAREFN,GACNST`；mw 前置 `GAPILE,GACNST`，因此美国在 mw 拿到雷达/伞兵的时间从 2.394 min 提前到 1.449 min。
- **韩国（Alliance）**：`BEAG RequiredHouses=Alliance`，`ORCA ForbiddenHouses=Alliance`；韩国只能造 Black Eagle 不能造 Intruder。其余 Allied 国家相反（`BEAG` 因 `RequiredHouses=Alliance` 而不可造，`ORCA` 可造）。
- **尤里整个阵营（逐模式代表性条目）**：YuriCountry 的有效可造数：battle 34、meat 19、naval 27、mw 32（不含 3 个需窃取科技单位分别为 31/16/24/29）。尤里专属/绑定的 `YURI`、`YURIPR`、`TELE`、`MIND`、`DISK`、`CAOS` 等 Owner 字段写得较宽（部分含全部 10 国），但前置绑定 `YABRCK/NAPSIS/YATECH`（仅 YACNST 链可达），故实际仅尤里可造。逐模式可用性（来自 `buildable_by_mode.csv`）：

| 尤里条目 | battle | meat | naval | mw | 备注 |
|---|:---:|:---:|:---:|:---:|---|
| INIT / BRUTE / VIRUS / YTNK / YAGGUN / YAGRND | 可 | 可 | 可 | 可 | 基础步兵/轻型装甲/防御/回收厂均保留 |
| LTNK（狂风坦克） | 可 | 可 | 禁 | 可 | naval 三族主战坦克全禁 |
| YURI / YURIPR | 可 | 禁 | 可 | 可 | meat TL11；naval 保留（高阶心灵单位未在 naval 覆盖） |
| TELE / MIND / DISK / CAOS | 可 | 禁 | 禁 | 可 | meat/naval 被 TL11 禁用；mw 保留但需 YAWEAP/NAPSIS/YATECH |
| BSUB / YAYARD / YATECH / NACLON / YAPSYT | 可 | 禁 | 可 | 可 | meat 因船厂/实验室 TL11 禁用或间接断链 |

meat 中尤里失去 `YURI/YURIPR/TELE/MIND/DISK/CAOS/PCV/YAYARD/YATECH/YAGNTC/YAPPET/YAPSYT/NACLON`，保留 `INIT/BRUTE/VIRUS/YTNK/LTNK/YAGGUN/YAGRND/NAPSIS` 等；naval 中尤里失去主战 `LTNK` 与高级空军/超武，但保留 `BSUB`、`YURI/YURIPR/BRUTE/VIRUS` 等；mw 中尤里无精炼厂/矿车，实验室前置更深（L5）。
- **专属项在 meat/naval 的可造性没有下降**：9 项没有一项被模式覆盖为 TechLevel=11；meat 里 `RADAR` 仍在、战工厂仍在（`PROC` 仍在）；naval 里 `GAWEAP/NAWEAP`、`GAREFN/NAREFN`、`RADAR/NARADR` 仍在；mw 里 `GAWEAP/NAWEAP/NAPSIS/NARADR` 均可由兵营/战工厂链到达。

## 6. 各模式的战略含义（含数学依据）

### 6.1 基准：battle 的时间标尺（用于与其他模式比较）

按 §1 公式、满电力、无开局单位、MCV 展开时间忽略：
- 首步兵：盟军 GI 0.945 min（56.7 s），苏军 Conscript 0.756 min（45.4 s），尤里 Initiate 0.819 min（49.1 s）；5 人队分别 1.449 / 1.008 / 1.323 min。
- 首主战坦克（需 电厂→兵营→精炼厂→战工厂，再出坦克）：盟军 Grizzly **4.000 min**（6000 cr，含免费矿车科技）、苏军 Rhino **3.950 min**（6000 cr）、尤里 Lasher **3.882 min**（5550 cr）；首台战车（IFV/Flak Track/Gattling）：3.717 / 3.528 / 3.599 min。
- 船厂+首舰：盟军 Destroyer **3.024 min**（4800 cr）；苏军 Typhoon **2.898 min**（4600 cr）；尤里 Boomer 需 NAPSIS，**4.166 min**（6350 cr）。
- 实验室链（含补足电力）：盟军 9100 cr / 5.733 min；苏军 8700 / 5.481；尤里 8450 / 5.489。便宜超武（2500）：12400/7.812、11800/7.434、11550/7.442；昂贵超武（5000）：14900/9.387、14300/9.009、14050/9.017。**battle 全部超武链都超过起手 10000**，必须先靠矿车/精炼厂（`FreeUnit=CMIN/HARV`；尤里 `YAREFN` 自带奴隶）采矿，或油井（CAOILD：启动 1000，之后 180 cr/min）补充收入。

### 6.2 meat（生死斗）：地面肉搏，禁止扩张与高科

- 经济正常：三族精炼厂/矿车、`CAOILD` 油井都未被禁；精炼厂 `FreeUnit`（盟 CMIN、苏 HARV）仍生效。首主战坦克 **3.88–4.00 min**、首步兵 45–57 s、5 人队 60–87 s（见 §6.1），与 battle 同速。
- 战略限制：(1) **无新 MCV**（AMCV/SMCV/PCV TL11），初始 MCV 必须保；`mcvRedeploy` 只能把原建造厂收成 MCV 搬家，不能新建第二基地/分矿；(2) **无船厂→无海军**（12 个海军单位间接不可达）；(3) **无实验室→无 T3/超武**（GATECH/NATECH/YATECH 禁，连带 `NAINDP/ROBO` 断链）；(4) 空军只余 `BEAG`（韩国）与 `SHAD`，`ORCA/JUMPJET/ZEP/SCHP` 被禁；(5) 高阶陆军被砍：`APOC/BFRT/MGTK/SREF/V3/TELE/MIND/DISK/CAOS` 等，但 `TTNK`（TL10，需 NARADR）、`DESO`、`TERROR`、`DTRUCK`、`SNIPE`、`TNKD` 仍可造；(6) `NAFLAK/NASAM` 变为 TL10，默认房间可造但成为后置；`TESLA/ATESLA/YAPSYT` 被禁，盟/苏基地高级防御弱化，尤里 `YAGGUN` 仍在。
- 战术结论：meat 的最优路线是 **电厂→兵营→精炼厂→战工厂→（雷达/维修厂）→基础坦克+步兵混合**；不投资船厂/实验室/超武；以拆建筑（`shortGame=true` 全灭建筑即胜）和保建造厂为核心。油井仍可用工程师抢（CAOILD 未禁；180 cr/min），但正常矿经济的优先级不低于油井。 `NAFLAK/NASAM` 的 TL10 说明：如果房间设置 TechLevel<10 才会锁，正式默认 10 不受影响。

### 6.3 naval（海战）：船厂优先，陆军装甲被削

- 经济/建筑正常：MCV、精炼厂、矿车、实验室全在；超武建筑全禁（`NAMISL/GACSPH/NAIRON/GAWEAT/YAPPET/YAGNTC` TL11），但 `GATECH/NATECH/YATECH` 仍在，所以海军高阶（Aegis 需 RADAR、Carrier 需 TECH、Dreadnought/Giant Squid 需 LAB、Boomer 需 RADAR）是可行的；`NACLON/GASPYSAT` 等也仍在。
- 最快船厂+首舰（从零、无开局单位、满电力；船厂不要求兵营）：
  - 盟军：`电厂→精炼厂→船厂→Destroyer` = 4800 cr，**3.024 min**（船厂本身 3800/2.394，Destroyer 1000/0.630）。
  - 苏军：`电厂→精炼厂→船厂→Typhoon` = 4600 cr，**2.898 min**（船厂 3600/2.268，潜艇 1000/0.630）。
  - 尤里：`电厂→精炼厂→NAPSIS→潜艇坞→Boomer` = 6350 cr，**4.166 min**（若只要船厂/运输，YAYARD 2.276 min；`Boomer` 前置 `YAYARD+RADAR`，需要心灵探测器，比盟苏慢约 1.1–1.3 min）。Yuri 可用 `YHVR` 运输（900，需 YAYARD）更早下水但无武装。
- 陆军削弱：三族主战坦克（MTNK/HTNK/LTNK）与 APOC/MGTK/SREF/V3 全禁；剩余地面主力为 `FV`(600)、`HTK`(500)、`DRON`(500)、`YTNK`(600)、`TNKD`(900，需雷达)、`TTNK`(1200，需雷达，俄国)、`DESO`(600，伊拉克)、`TERROR`(200，古巴)、`DTRUCK`(1500，利比亚)，以及需实验室的 `BFRT`(2000) 与英雄/特种步兵（Tanya/Boris/SEAL/Spy/Ivan/Yuri/Yuri Prime 等仍可造，`CLEG` 被禁）。空军几乎清空（ORCA/JUMPJET/ZEP/SHAD/SCHP 禁），仅 `BEAG` 保留。
- 战略结论：船厂可早于兵营（只需电厂+精炼厂）→ **先船厂抢海权**，用 `DEST/SUB/Boomer` 控海，再补雷达/实验室出 `AEGIS/HYD/DRED/SQD/CARRIER`；陆军只作占点/岸防/反工程师；超武分支关闭，无需为 SW 预留 2500/5000。

### 6.4 mw（巨富）：无矿经济、前置跳精炼厂、10000 精算与油井窗口

- **收入结构**：起手 10000（`Money=10000`）+ 可占领 `CAOILD` 油井（`ProduceCashStartup=1000`，`ProduceCashAmount=20`/`ProduceCashDelay=100` 帧 = **180 cr/min = 3 cr/s/井**）；无精炼厂、无矿车、矿不生长/不扩散。标准局的精炼厂/免费矿车开局被完全删除，因此每一笔支出都是不可再生的，直到抢到油井。
- **前置改写后的开局顺序**：不再有“电厂→兵营→精炼厂→战工厂”的 2000 cr 精炼厂步骤；三族均为 **电厂→兵营→战工厂**（2.079 / 1.953 / 1.953 min；首坦克 2.740 / 2.690 / 2.615 min，比标准局早约 1.26 min）。雷达盟/苏变成 **电厂→兵营→雷达**（1.449 / 1.323 min）；尤里变成 **电厂→兵营→战工厂→NAPSIS**（2.583 min，比标准慢 0.307 min）。船厂盟/苏 **电厂→船厂**（1.134 / 1.008 min）；尤里 **电厂→兵营→潜艇坞**（1.323 min）。实验室链：盟 **6300 cr / 3.969 min**（标准 9100/5.733），苏 **6700 / 4.221**（标准 8700/5.481），尤里 **6700 / 4.221**（标准 8450/5.489，且尤里拓扑 L5）。
- **起手 10000 的示例组合**（满电力，示例非穷举；完整表 `mw_budget_combos.md`）：

#### mw 初始 10000 预算组合（构建时间=结构队列串行+单位队列，满电力）

| 阵营 | 组合（结构 + 单位） | 总花费 | 剩余 | 完成时间(全部) | 关键时间点 |
|---|---|---:|---:|---:|---|
| 盟军 | 快攻装甲：GAPOWR+GAPILE+GAWEAP + 9×MTNK | 9600 | 400 | 8.033 min | 战车工厂 2.079 min；全部 9 辆 Grizzly 8.033 min |
| 盟军 | 科技+超武(便宜)：GAPOWR+GAPILE+GAWEAP+GAAIRC+GATECH+GAPOWR+GACSPH | 9600 | 400 | 6.048 min | 实验室 3.969 min；超武 6.05 min；仅剩 400 |
| 盟军 | 科技+陆军：GAPOWR+GAPILE+GAWEAP+GAAIRC+GATECH + 5×MTNK | 9800 | 200 | 7.277 min | 实验室链 3.969 min；5 坦克 |
| 苏联 | 快攻装甲：NAPOWR+NAHAND+NAWEAP + 7×HTNK | 9400 | 600 | 7.113 min | 战车工厂 1.953 min；全部 7 辆 Rhino 7.113 min |
| 苏联 | 科技+超武(便宜)：NAPOWR+NAHAND+NAWEAP+NARADR+NATECH+NAPOWR+NAPOWR+NAIRON | 9800 | 200 | 6.174 min | 实验室链 4.221 min；超武 6.174 min；仅剩 200 |
| 苏联 | 科技+陆军：NAPOWR+NAHAND+NAWEAP+NARADR+NATECH+NAPOWR + 3×HTNK | 9400 | 600 | 6.432 min | 实验室链 4.221 min；3 坦克 |
| 尤里 | 快攻装甲：YAPOWR+YABRCK+YAWEAP + 9×LTNK | 9400 | 600 | 7.907 min | 战车工厂 1.953 min；全部 9 辆 Lasher 7.907 min |
| 尤里 | 科技+超武(便宜)：YAPOWR+YABRCK+YAWEAP+NAPSIS+YATECH+YAPOWR+YAPOWR+YAGNTC | 9800 | 200 | 6.174 min | 实验室链 4.221 min；超武 6.174 min；仅剩 200 |
| 尤里 | 科技+陆军：YAPOWR+YABRCK+YAWEAP+NAPSIS+YATECH+YAPOWR + 3×LTNK | 8800 | 1200 | 6.206 min | 实验室链 4.221 min；3 坦克 |

#### mw 油井 (CAOILD) 经济窗口

- 规则：`ProduceCashStartup=1000`（占领瞬间）、`ProduceCashAmount=20` 每 `ProduceCashDelay=100` 帧 → **180.0 cr/min = 3 cr/s/井**。
- 工程师成本 500，训练 283.5 f=18.9 s；占领即得 1000，**瞬时净 +500**，纯现金流回收 500/(180.0/60)=166.7 s，但算上启动金已是立即正收益。
- 最早「兵营+工程师」就绪：盟军 1.134 min（68.0 s），苏/尤 1.008 min（60.5 s），再加行军到井的时间（地图距离未知）。
- 5 分钟窗口一口井产出 1000+5×180.0=1900.0 cr，扣工程师 500 净 +1400.0；10 分钟净 +2300.0。

  读法：盟军 9600 可买“科技+便宜超武（超时空球）”仅剩 400，或 9600 买 9 辆 Grizzly；苏/尤 9800 可买“科技+铁幕/基因突变器”仅剩 200；5000 的昂贵超武需要 12100–12300，不靠油井买不起。注意：尤里 `YAPOWR` 有 `InfantryAbsorb=yes, Passengers=5, ExtraPower=100`（按每名乘员 +100 电力计，最多 5 人 +500），可用步兵替代部分额外 `YAPOWR`（但消耗 200 cr/人的 Initiate 与出兵时间）；上表为保守按额外电厂计算。盟军链所需电力最少（mw 实验室链耗 185，单座 GAPOWR 200 正好够），苏/尤单座 150 需第二座或 Bio Reactor 吸收步兵。
- **油井争夺的时间窗口**：工程师 500 cr / 283.5 帧（18.9 s）；最早“兵营+工程师”就绪 = 盟军 **1.134 min（68.0 s）**、苏/尤 **1.008 min（60.5 s）**，再加行军到井的时间（地图距离未知，推断见 §7）。占领瞬间得 1000 → 相对工程师成本**立即净 +500**，且之后 180 cr/min；纯现金流回收 500/3=166.7 s，但含启动金已立即正收益。一口井 5 分钟总收益 1000+900=1900，扣工程师 500 净 +1400；10 分钟净 +2300（相当于起手 10000 的 23%）。由于没有其他收入，**谁先拿到井，谁就获得持续的军工/超武预算**；窗口约在开局 60–90 s 就绪 + 行军时间，且必须同时防对方工程师/早期步兵抢井。若地图井数有限，先到先得；采油井 `NeedsEngineer=yes`，需工程师占领。
- **mw 战术结论**：优先“电厂→兵营→工程师/战工厂”的平衡：若打算抢井，兵营后立刻工程师（苏/尤 60.5 s、盟 68.0 s 就绪）；若打快攻，直接战工厂（1.95–2.08 min）出 3–9 辆基础坦克；若打科技/超武，需精确计算 10000（便宜 SW 可 9600/9800 一次买齐，但会花光预算、无兵防守）。没有矿车，因此**不要造精炼厂/矿车/矿石精炼器**；不要按标准局先造 2000 cr 精炼厂。`superweapons=true` 但昂贵 SW 在 mw 起手不可负担，需先占井。

### 6.5 时间汇总表（完整数值见 `timings.csv`）

| 模式 | 阵营 | 场景 | 组成（结构/单位） | Cost | 帧 | 分钟 | 秒 | 备注 |
|---|---|---|---|---:|---:|---:|---:|---|
| battle | 盟军 | first_infantry_x1 | GAPOWR+GAPILE+E1 | 1500 | 850.5 | 0.945 | 56.70 | structure chain then infantry queue; n=1 |
| battle | 盟军 | first_infantry_x5 | GAPOWR+GAPILE+E1+E1+E1+E1+E1 | 2300 | 1304.1 | 1.449 | 86.94 | structure chain then infantry queue; n=5 |
| battle | 盟军 | first_main_tank | GAPOWR+GAPILE+GAREFN+GAWEAP+MTNK | 6000 | 3600.4 | 4.000 | 240.03 | MTNK |
| battle | 盟军 | first_vehicle | GAPOWR+GAPILE+GAREFN+GAWEAP+FV | 5900 | 3345.3 | 3.717 | 223.02 | FV |
| battle | 盟军 | shipyard_plus_first_warship | GAPOWR+GAREFN+GAYARD+DEST | 4800 | 2721.6 | 3.024 | 181.44 | DEST |
| battle | 盟军 | barracks_plus_engineer | GAPOWR+GAPILE+ENGINEER | 1800 | 1020.6 | 1.134 | 68.04 | CAOILD capture-ready (before travel) |
| battle | 苏联 | first_infantry_x1 | NAPOWR+NAHAND+E2 | 1200 | 680.4 | 0.756 | 45.36 | structure chain then infantry queue; n=1 |
| battle | 苏联 | first_infantry_x5 | NAPOWR+NAHAND+E2+E2+E2+E2+E2 | 1600 | 907.2 | 1.008 | 60.48 | structure chain then infantry queue; n=5 |
| battle | 苏联 | first_main_tank | NAPOWR+NAHAND+NAREFN+NAWEAP+HTNK | 6000 | 3555.1 | 3.950 | 237.01 | HTNK |
| battle | 苏联 | first_vehicle | NAPOWR+NAHAND+NAREFN+NAWEAP+HTK | 5600 | 3175.2 | 3.528 | 211.68 | HTK |
| battle | 苏联 | shipyard_plus_first_warship | NAPOWR+NAREFN+NAYARD+SUB | 4600 | 2608.2 | 2.898 | 173.88 | SUB |
| battle | 苏联 | barracks_plus_engineer | NAPOWR+NAHAND+SENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| battle | 尤里 | first_infantry_x1 | YAPOWR+YABRCK+INIT | 1300 | 737.1 | 0.819 | 49.14 | structure chain then infantry queue; n=1 |
| battle | 尤里 | first_infantry_x5 | YAPOWR+YABRCK+INIT+INIT+INIT+INIT+INIT | 2100 | 1190.7 | 1.323 | 79.38 | structure chain then infantry queue; n=5 |
| battle | 尤里 | first_main_tank | YAPOWR+YABRCK+YAREFN+YAWEAP+LTNK | 5550 | 3494.1 | 3.882 | 232.94 | LTNK |
| battle | 尤里 | first_vehicle | YAPOWR+YABRCK+YAREFN+YAWEAP+YTNK | 5450 | 3239.0 | 3.599 | 215.93 | YTNK |
| battle | 尤里 | shipyard_plus_first_warship | YAPOWR+YAREFN+NAPSIS+YAYARD+BSUB | 6350 | 3749.3 | 4.166 | 249.95 | BSUB |
| battle | 尤里 | barracks_plus_engineer | YAPOWR+YABRCK+YENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| meat | 盟军 | first_infantry_x1 | GAPOWR+GAPILE+E1 | 1500 | 850.5 | 0.945 | 56.70 | structure chain then infantry queue; n=1 |
| meat | 盟军 | first_infantry_x5 | GAPOWR+GAPILE+E1+E1+E1+E1+E1 | 2300 | 1304.1 | 1.449 | 86.94 | structure chain then infantry queue; n=5 |
| meat | 盟军 | first_main_tank | GAPOWR+GAPILE+GAREFN+GAWEAP+MTNK | 6000 | 3600.4 | 4.000 | 240.03 | MTNK |
| meat | 盟军 | first_vehicle | GAPOWR+GAPILE+GAREFN+GAWEAP+FV | 5900 | 3345.3 | 3.717 | 223.02 | FV |
| meat | 盟军 | shipyard_plus_first_warship | DEST |  | — | — | — | unreachable (shipyard disabled) |
| meat | 盟军 | barracks_plus_engineer | GAPOWR+GAPILE+ENGINEER | 1800 | 1020.6 | 1.134 | 68.04 | CAOILD capture-ready (before travel) |
| meat | 苏联 | first_infantry_x1 | NAPOWR+NAHAND+E2 | 1200 | 680.4 | 0.756 | 45.36 | structure chain then infantry queue; n=1 |
| meat | 苏联 | first_infantry_x5 | NAPOWR+NAHAND+E2+E2+E2+E2+E2 | 1600 | 907.2 | 1.008 | 60.48 | structure chain then infantry queue; n=5 |
| meat | 苏联 | first_main_tank | NAPOWR+NAHAND+NAREFN+NAWEAP+HTNK | 6000 | 3555.1 | 3.950 | 237.01 | HTNK |
| meat | 苏联 | first_vehicle | NAPOWR+NAHAND+NAREFN+NAWEAP+HTK | 5600 | 3175.2 | 3.528 | 211.68 | HTK |
| meat | 苏联 | shipyard_plus_first_warship | SUB |  | — | — | — | unreachable (shipyard disabled) |
| meat | 苏联 | barracks_plus_engineer | NAPOWR+NAHAND+SENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| meat | 尤里 | first_infantry_x1 | YAPOWR+YABRCK+INIT | 1300 | 737.1 | 0.819 | 49.14 | structure chain then infantry queue; n=1 |
| meat | 尤里 | first_infantry_x5 | YAPOWR+YABRCK+INIT+INIT+INIT+INIT+INIT | 2100 | 1190.7 | 1.323 | 79.38 | structure chain then infantry queue; n=5 |
| meat | 尤里 | first_main_tank | YAPOWR+YABRCK+YAREFN+YAWEAP+LTNK | 5550 | 3494.1 | 3.882 | 232.94 | LTNK |
| meat | 尤里 | first_vehicle | YAPOWR+YABRCK+YAREFN+YAWEAP+YTNK | 5450 | 3239.0 | 3.599 | 215.93 | YTNK |
| meat | 尤里 | shipyard_plus_first_warship | BSUB |  | — | — | — | unreachable (shipyard disabled) |
| meat | 尤里 | barracks_plus_engineer | YAPOWR+YABRCK+YENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| naval | 盟军 | first_infantry_x1 | GAPOWR+GAPILE+E1 | 1500 | 850.5 | 0.945 | 56.70 | structure chain then infantry queue; n=1 |
| naval | 盟军 | first_infantry_x5 | GAPOWR+GAPILE+E1+E1+E1+E1+E1 | 2300 | 1304.1 | 1.449 | 86.94 | structure chain then infantry queue; n=5 |
| naval | 盟军 | first_main_tank | MTNK |  | — | — | — | TechLevel=11/reachable=false (tank disabled) |
| naval | 盟军 | first_vehicle | GAPOWR+GAPILE+GAREFN+GAWEAP+FV | 5900 | 3345.3 | 3.717 | 223.02 | FV |
| naval | 盟军 | shipyard_plus_first_warship | GAPOWR+GAREFN+GAYARD+DEST | 4800 | 2721.6 | 3.024 | 181.44 | DEST |
| naval | 盟军 | barracks_plus_engineer | GAPOWR+GAPILE+ENGINEER | 1800 | 1020.6 | 1.134 | 68.04 | CAOILD capture-ready (before travel) |
| naval | 苏联 | first_infantry_x1 | NAPOWR+NAHAND+E2 | 1200 | 680.4 | 0.756 | 45.36 | structure chain then infantry queue; n=1 |
| naval | 苏联 | first_infantry_x5 | NAPOWR+NAHAND+E2+E2+E2+E2+E2 | 1600 | 907.2 | 1.008 | 60.48 | structure chain then infantry queue; n=5 |
| naval | 苏联 | first_main_tank | HTNK |  | — | — | — | TechLevel=11/reachable=false (tank disabled) |
| naval | 苏联 | first_vehicle | NAPOWR+NAHAND+NAREFN+NAWEAP+HTK | 5600 | 3175.2 | 3.528 | 211.68 | HTK |
| naval | 苏联 | shipyard_plus_first_warship | NAPOWR+NAREFN+NAYARD+SUB | 4600 | 2608.2 | 2.898 | 173.88 | SUB |
| naval | 苏联 | barracks_plus_engineer | NAPOWR+NAHAND+SENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| naval | 尤里 | first_infantry_x1 | YAPOWR+YABRCK+INIT | 1300 | 737.1 | 0.819 | 49.14 | structure chain then infantry queue; n=1 |
| naval | 尤里 | first_infantry_x5 | YAPOWR+YABRCK+INIT+INIT+INIT+INIT+INIT | 2100 | 1190.7 | 1.323 | 79.38 | structure chain then infantry queue; n=5 |
| naval | 尤里 | first_main_tank | LTNK |  | — | — | — | TechLevel=11/reachable=false (tank disabled) |
| naval | 尤里 | first_vehicle | YAPOWR+YABRCK+YAREFN+YAWEAP+YTNK | 5450 | 3239.0 | 3.599 | 215.93 | YTNK |
| naval | 尤里 | shipyard_plus_first_warship | YAPOWR+YAREFN+NAPSIS+YAYARD+BSUB | 6350 | 3749.3 | 4.166 | 249.95 | BSUB |
| naval | 尤里 | barracks_plus_engineer | YAPOWR+YABRCK+YENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| mw | 盟军 | first_infantry_x1 | GAPOWR+GAPILE+E1 | 1500 | 850.5 | 0.945 | 56.70 | structure chain then infantry queue; n=1 |
| mw | 盟军 | first_infantry_x5 | GAPOWR+GAPILE+E1+E1+E1+E1+E1 | 2300 | 1304.1 | 1.449 | 86.94 | structure chain then infantry queue; n=5 |
| mw | 盟军 | first_main_tank | GAPOWR+GAPILE+GAWEAP+MTNK | 4000 | 2466.4 | 2.740 | 164.43 | MTNK |
| mw | 盟军 | first_vehicle | GAPOWR+GAPILE+GAWEAP+FV | 3900 | 2211.3 | 2.457 | 147.42 | FV |
| mw | 盟军 | shipyard_plus_first_warship | GAPOWR+GAYARD+DEST | 2800 | 1587.6 | 1.764 | 105.84 | DEST |
| mw | 盟军 | barracks_plus_engineer | GAPOWR+GAPILE+ENGINEER | 1800 | 1020.6 | 1.134 | 68.04 | CAOILD capture-ready (before travel) |
| mw | 苏联 | first_infantry_x1 | NAPOWR+NAHAND+E2 | 1200 | 680.4 | 0.756 | 45.36 | structure chain then infantry queue; n=1 |
| mw | 苏联 | first_infantry_x5 | NAPOWR+NAHAND+E2+E2+E2+E2+E2 | 1600 | 907.2 | 1.008 | 60.48 | structure chain then infantry queue; n=5 |
| mw | 苏联 | first_main_tank | NAPOWR+NAHAND+NAWEAP+HTNK | 4000 | 2421.1 | 2.690 | 161.41 | HTNK |
| mw | 苏联 | first_vehicle | NAPOWR+NAHAND+NAWEAP+HTK | 3600 | 2041.2 | 2.268 | 136.08 | HTK |
| mw | 苏联 | shipyard_plus_first_warship | NAPOWR+NAYARD+SUB | 2600 | 1474.2 | 1.638 | 98.28 | SUB |
| mw | 苏联 | barracks_plus_engineer | NAPOWR+NAHAND+SENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |
| mw | 尤里 | first_infantry_x1 | YAPOWR+YABRCK+INIT | 1300 | 737.1 | 0.819 | 49.14 | structure chain then infantry queue; n=1 |
| mw | 尤里 | first_infantry_x5 | YAPOWR+YABRCK+INIT+INIT+INIT+INIT+INIT | 2100 | 1190.7 | 1.323 | 79.38 | structure chain then infantry queue; n=5 |
| mw | 尤里 | first_main_tank | YAPOWR+YABRCK+YAWEAP+LTNK | 3800 | 2353.1 | 2.615 | 156.87 | LTNK |
| mw | 尤里 | first_vehicle | YAPOWR+YABRCK+YAWEAP+YTNK | 3700 | 2097.9 | 2.331 | 139.86 | YTNK |
| mw | 尤里 | shipyard_plus_first_warship | YAPOWR+YABRCK+YAWEAP+YAYARD+NAPSIS+BSUB | 7100 | 4025.7 | 4.473 | 268.38 | BSUB |
| mw | 尤里 | barracks_plus_engineer | YAPOWR+YABRCK+YENGINEER | 1600 | 907.2 | 1.008 | 60.48 | CAOILD capture-ready (before travel) |


## 7. 地图推断与证据边界

**已核实**：`/workspace` 下不存在任何 `.map/.mpr/.yrm/.mmx/.yro` 文件；`docs/` 仅有 `docs/bot-protocol.md`（Bot 协议，无模式/地图规则）；`examples/cpp-sdk/arena.toml` 未见模式/地图覆盖数据。因此无法从文件读取地图尺寸、矿区、油井数量、海岸线/水道、出生点距离。

**仅按文件名推断（均未验证，报告中必须标注为推断）**：

| 地图文件名 | 中文名 | 模式 | 名称推断 | 对策略的推断影响 |
|---|---|---|---|---|
| `XMP32S8.MAP` | 冰天雪地 | battle (`yr:battle`) | `XMP32` 可能指较大尺寸、`S8` 可能 8 人/8 出生点；雪地大地图 | 矿点/分矿距离长，精炼厂→矿车经济与中后期科技/超武重要；工厂开局标准 4:00 首坦，扩张争夺分矿 |
| `TOUROFEGYPT.MAP` | 埃及之旅 | meat (`yr:meatgrind`) | 埃及主题陆战图；`meatgrind` 无海军/无高科 | 陆战近距离肉搏；无船厂/实验室，抢油井与拆建筑为主；推断为陆图，若含水域则船厂仍被 meat 禁 |
| `XTsunami.MAP` | 海啸 | naval (`yr:navalwar`) | 名称强烈暗示水域/海岸线；海战图 | 船厂必须靠水放置；推断海权决定胜负，DEST/SUB/Boomer 3–4 min 窗口关键；陆军仅辅助 |
| `XMP10S4.MAP` | 深水炸弹 | mw (`yr:megawealth`) | `XMP10` 可能比 XMP32 小、`S4` 可能 4 人/4 出生点；名称含“深水”可能多水域/岛屿 | 推断为较小图 → 工程师到油井的行军时间短、油井窗口更早（约 1:00–1:30 就绪+行军）；若水域隔断，尤里船厂/海军与工程师跨水占井受限；井数/位置未知，无法计算精确到达时间 |

**不可推断项**：地图实际宽高、矿石/宝石分布与总量、油井数量/位置/是否被水隔开、出生点间距离、桥梁/悬崖、可放置船厂的海岸长度。故所有绝对行军时间、抢井窗口的秒数、海军到达时间均只给“从 0 建设到可出单位”的公式结果，加上地图距离假设时必须注明推断。报告若引用地图细节，请以实际地图文件/对局观测为准。

## 8. 文件与复现

- 主分析脚本：`/workspace/work/agents/modes/modes.jl`（RA2 合并规则→可建造表、覆盖 diff、禁用表、DAG 链、专属矩阵、timings、mw 预算）。
- Markdown 片段/汇编脚本：`/workspace/work/agents/modes/fragments.jl`、`assemble.jl`；断言验证：`verify.jl`（结果见 `results.txt`）。
- 输出 CSV：`buildable_by_mode.csv`、`counts_by_mode.csv`、`mode_overrides.csv`、`disabled_vs_battle.csv`、`prereq_chains.csv`、`exclusives_matrix.csv`、`timings.csv`。
- 单模式完整表：`buildable_battle.md`、`buildable_meat.md`、`buildable_naval.md`、`buildable_mw.md`；另 `exclusives_matrix.md`、`prereq_summary.md`、`disabled_notes.md`、`mw_overrides.md`、`mw_budget_combos.md`、`timings_summary.md`。
- 运行（Julia 1.11，仅标准库）：`julia /workspace/work/agents/modes/verify.jl`（内部重跑 modes.jl；然后 `julia fragments.jl && julia assemble.jl` 生成 findings.md）。本次已运行通过，`results.txt` 记录全部 PASS 断言（默认参数、四模式 raw/分阵营计数、关键前置改写、专属 Owner/RequiredHouses、油井、首坦克/首舰/超武时间、mw 10000 组合、无地图文件）。
- 摘要口径：可建造表包含墙、狗、需窃取科技单位；如需“正常对局可造”请排除备注含“需窃取科技”的 3 项（`PTROOP/CIVAN/CCOMAND`），并注意 2 项不可达的尤里狗条目。

## 附录 C：建造顺序与生产计划优化（buildorder 子代理）

# RA Arena 建造顺序 / 生产计划优化（buildorder 子代理）

工作目录：`/workspace/work/agents/buildorder/`
复现：`julia experiments.jl > experiment_out.txt` 与 `julia lp.jl > lp_out.txt`
核心文件：`sim.jl`（逐帧仿真器）、`experiments.jl`（全部模式实验 + CSV）、`lp.jl`（稳态 LP）、42 个 `curve_*.csv`。

---

## 1. 假设与模型（自包含）

### 1.1 时钟、造价与建造公式
- 15 帧/秒，900 帧 = 1 分钟；仿真步长 1 帧。
- 可建造性：使用 `merge_rules(mode)` 后的 `prereq / prereq 链 / TechLevel`；`TechLevel=11` 不可造。
- 单件建造帧数：`frames = 0.567 × cost × BuildTimeMultiplier`（与 `RA2.buildframes` 一致）；因此 btm=1 时资金消耗速度 `1587.3 cr/min`，btm=1.3 为 `1221.0`，btm=1.5 为 `1058.2`。
- 开局 MCV 部署：假设 `3.0 s`（45 帧）；建筑完成即可秒放（`place` 无额外延迟），队列换项有 1 帧间隔。
- 多工厂：同类别第 n 座工厂使该队列生产时间乘 `0.8^(n-1)`（`MultipleFactory=0.8`）。
- 低电：当 `drain > production` 时所有队列速度乘 `production/drain`（`LowPowerPenaltyModifier=1`）；在建建筑不计入电力，建成后才计入。

### 1.2 队列与资金优先级（明确假设）
- 队列：`Building`（同时只能 1 项，完成/放置后下一项）、`Infantry`、`Vehicle`、`Naval`（独立队列，需船厂）、`Aircraft`。
- 每帧资金分配优先级：`Building > Infantry > Vehicle > Naval > Aircraft`。建筑队列优先保证建造计划，单位队列消费剩余资金；资金不足时队列按帧暂停。该假设对“同时造兵 + 建筑”的现金分配敏感，见 §6 的 LP 分配建议。
- 起始资金 `10000`、`unitCount=0`、无箱子、无初始建筑（MCV 部署后 1 座建造厂）。
- 单位价值定义：**部队价值 = 已完成非矿车单位造价之和**；`combat value` 再排除工程师，用于“部队总价值/战力价值”。未完成单位的已投入资金既不计入部队价值，也视为沉没成本。

### 1.3 收入模型
- 精炼厂：`GAREFN/NAREFN=2000`、`YAREFN=1750`；建成后赠送 1 辆矿车并增加 1 个 dock。
- 矿车周期/载荷：War Miner `40×25=1000 cr / 60 s`（题设 55~70 s 取中值）；Chrono Miner `500 cr / 35 s`（题设 30~40 s 取中值）；Yuri Slave Miner（假设）`1000 cr / 60 s`。故单矿稳态收入：苏 `1000 cr/min`、盟 `857.1 cr/min`、尤里 `1000 cr/min`。
- **Dock 排队保守模型**：dock 在矿车整个循环中视为被占用；有效矿车数 = `min(矿车数, dock 数)`，多余矿车等待一整轮。真实游戏 dock 只在卸矿瞬间占用，若错峰多矿车可高于此模型；本报告的“单精炼厂收入上限 1000/857 cr/min”是保守下界。
- 矿车到达后一次性入账；CSV 的 `cum_income` 为累计入账（含油井启动金），`income_rate_cr_per_min` 为过去 60 s 经常性收入折算（不含油井一次性 +1000）。
- MW 油井：工程师 `500 cr / 283.5 帧`；完成后假设 `6 s` 行程占井；占井立即 `+1000`，随后每 `100 帧` `+20 cr`（`180 cr/min/井`）。无精炼厂、无矿车、矿不生长。

### 1.4 模式规则核对
- **battle**：标准科技；超级武器开启；本报告为消除低电惩罚，标准/推荐开局均含**第二座电厂**（苏 3 精炼厂的经济最优解净电 -35，需补第二电厂；见 §3 注）。
- **meat**：MCV/战实验室/船厂/高科单位/超级武器不可造；精炼厂、兵营、战工厂、主战坦克可用。
- **naval**：主战坦克（MTNK/HTNK/LTNK/APOC/MGTK/SREF 等）与空军、超武不可造；船厂前置 `PROC+POWER+建造厂`；可用步兵与 IFV/防空履带车等轻装甲。
- **mw**：精炼厂/矿车不可造；战工厂前置仅兵营；初始 10000，仅油井收入。

---

## 2. BATTLE：三种标准开局对比（含第二电厂）

建造序列（盟/苏仅代号不同；均按 `电厂→…→战工厂→第二电厂→雷达→实验室`）：
- **A 单精炼厂·精炼厂优先**：`POW → REF → BARR → WEAP → POW2 → RADAR → LAB`
- **B 单精炼厂·兵营优先（抢战工厂路径）**：`POW → BARR → REF → WEAP → POW2 → RADAR → LAB`
- **C 双精炼厂**：`POW → REF → BARR → REF → WEAP → POW2 → RADAR → LAB`

生产策略：战工厂完成后持续造主战坦克（MTNK/HTNK，队列 30 辆）；步兵队列空。结果：

### 2.1 盟军 battle
| 开局 | 战工厂完成 | 首辆坦克 | 10m 坦克数 | 10m 部队价值 | 5m 现金 | 8m 现金 | 10m 现金 | 10m 累计收入 | J8=现金+部队价值 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A 单精炼·精炼厂优先 | 3:23 | 4:03 | 9 | 6300 | 2942 | 1025 | 911 | 7000 | 5225 |
| B 单精炼·兵营优先 | 3:23 | 4:03 | 9 | 6300 | 2442 | 1025 | 411 | 6500 | 5225 |
| C 双精炼 | 4:39 | 5:19 | 8 | 5600 | 5273 | 3858 | 5744 | 12500 | **7358** |

### 2.2 苏军 battle
| 开局 | 战工厂完成 | 首辆坦克 | 10m 坦克数 | 10m 部队价值 | 5m 现金 | 8m 现金 | 10m 现金 | 10m 累计收入 | J8=现金+部队价值 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A 单精炼·精炼厂优先 | 3:16 | 4:00 | 9 | 8100 | 3028 | 1521 | 1082 | 8000 | 6921 |
| B 单精炼·兵营优先 | 3:16 | 4:00 | 9 | 8100 | 2028 | 521 | 82 | 7000 | 5921 |
| C 双精炼 | 4:31 | 5:16 | 7 | 6300 | 5565 | 5058 | 6619 | 14000 | **8658** |

### 2.3 累计收入（cum_income，5/8/10 分钟）
| 阵营 | 开局 | 5m | 8m | 10m |
|---|---|---:|---:|---:|
| 盟 | A 单精炼·精炼优先 | 2500 | 5000 | 7000 |
| 盟 | B 单精炼·兵营优先 | 2000 | 5000 | 6500 |
| 盟 | C 双精炼 | 3500 | 8500 | 12500 |
| 苏 | A 单精炼·精炼优先 | 3000 | 6000 | 8000 |
| 苏 | B 单精炼·兵营优先 | 2000 | 5000 | 7000 |
| 苏 | C 双精炼 | 4000 | 10000 | 14000 |

**结论**：
- A 与 B 的战工厂/首辆坦克时间**完全相同**（所需建筑集合与总建造时间相同：`POW+BARR+REF+WEAP`）。没有早期步兵需求时 A 严格优于 B（精炼厂早 19 s，苏军 8m 现金多 1000，盟军 5m 现金多 500）。B 唯一价值是兵营早 19 s（早期工程师/步兵快 19 s，见 §4）。
- C 双精炼把战工厂/首辆坦克推迟 **1:16/1:15**，但 10m 现金分别多 4833（盟）/5537（苏），8m `现金+部队价值` 高 2133（盟，+40.8%）/1737（苏，+25.1%）；代价是 10m 部队价值少 700（少 1~2 辆坦克）。**若目标是 8~10m 经济+科技，选 C；若要在 4 分钟就有坦克应对快攻，选 A。**

---

## 3. BATTLE：束搜索（宽度 50，深度 8，建筑须在 6:00 前完成）

搜索字母表：`POW(max2), REF(max3), BARR(max1), WEAP(max1), RADAR(max1), LAB(max1)`；生产策略固定为战工厂完成后持续造主战坦克；目标 `J8 = 现金(8m) + 已完成部队价值(8m)`（共 7200 帧，按 1 帧仿真；非法/超 6:00 的计划剪枝）。非战工厂前缀保留最多 120 个以保证可达性；含战工厂状态保留 top 50。

### 3.1 盟军 battle — J8 经济最优前 6 名
| 排名 | 建筑序列 | 战工厂 | 首辆坦克 | J8 |
|---:|---|---:|---:|---:|
| 1 | GAPOWR → GAREFN → GAREFN → GAREFN → GAPILE → GAWEAP | 5:55 | 6:34 | **12589** |
| 2 | GAPOWR → GAREFN → GAREFN → GAPILE → GAREFN → GAWEAP | 5:55 | 6:34 | 12089 |
| 3 | GAPOWR → GAREFN → GAREFN → GAPILE → GAWEAP | 4:39 | 5:19 | 11658 |
| 4 | GAPOWR → GAREFN → GAPILE → GAREFN → GAREFN → GAWEAP | 5:55 | 6:34 | 11589 |
| 5 | GAPOWR → GAPILE → GAREFN → GAREFN → GAREFN → GAWEAP | 5:55 | 6:34 | 11589 |
| 6 | GAPOWR → GAREFN → GAPILE → GAREFN → GAWEAP | 4:39 | 5:19 | 11158 |

### 3.2 苏军 battle — J8 经济最优前 6 名
| 排名 | 建筑序列 | 战工厂 | 首辆坦克 | J8 |
|---:|---|---:|---:|---:|
| 1 | NAPOWR → NAREFN → NAREFN → NAHAND → NAREFN → NAWEAP | 5:52 | 6:47 | **14591** |
| 2 | NAPOWR → NAREFN → NAREFN → NAREFN → NAHAND → NAWEAP | 5:52 | 6:47 | 14591 |
| 3 | NAPOWR → NAREFN → NAREFN → NAHAND → NAWEAP → NAREFN | 4:31 | 5:16 | 13770 |
| 4 | NAPOWR → NAREFN → NAHAND → NAREFN → NAREFN → NAWEAP | 5:52 | 6:47 | 13591 |
| 5 | NAPOWR → NAREFN → NAREFN → NAHAND → NAWEAP | 4:31 | 5:16 | 13258 |
| 6 | NAPOWR → NAREFN → NAREFN → NAPOWR → NAHAND → NAWEAP | 4:54 | 5:38 | 13121 |

### 3.3 含雷达+实验室、且全部 ≤6:00 的最优计划
| 阵营 | 最优序列 | 战工厂 | 首辆坦克 | J8 |
|---|---|---:|---:|---:|
| 盟军 | GAPOWR → GAPILE → GAREFN → GAWEAP → GAAIRC → GATECH | 3:23 | 4:03 | 6453 |
| 苏军 | NAPOWR → NAREFN → NAHAND → NAWEAP → NARADR → NATECH | 3:16 | 4:00 | 7877 |

**解读与限制**：
- 单纯最大化 8m `现金+部队价值` 会催生“**3 精炼厂 → 兵营 → 战工厂**”：盟军 J8=12589（8m 时 3 辆坦克 + 现金 10489），苏军 J8=14591（8m 时 2 辆坦克 + 现金 12791）。代价是首辆坦克拖到 6:34/6:47；且苏军 3 精炼厂后净电 `150-150-10-25=-35`，低电减速；带第二电厂的苏军变体（第 6 名）J8=13121。盟军 3 精炼厂净电仅 +15，勉强为正。
- 该目标把“现金”与“已完成单位”按 1:1 计值，因此会偏好存钱/投资；若更看重早期战斗力，应加约束“首辆坦克 ≤ 5:30”。在此约束下，**双精炼厂最优**：束搜索第 3 名 `POW→REF→REF→BARR→WEAP`（不造雷达/实验室、净电 +65）WF 4:39、首辆坦克 5:19、J8=11658（盟）/13258（苏）。§8 的推荐表在此基础上保留雷达+实验室+第二电厂（净电为正、可上科技），因多花 2800~3000 cr，8m 的 J8 降为 7358（盟）/8658（苏），但 10m 部队价值/科技完整度更适合实战。
- 科技实验室在 8m 目标下是负收益（花 2000 不直接产生 8m 现金/部队），故经济最优解里没有实验室；要科技就接受 J8 下降。双精炼+雷达+实验室要到 6:32/6:48 才完成，超出 6:00 搜索窗口，故未出现在 3.3。

---

## 4. MEAT：最快形成 6 辆坦克 / 12 名步兵

规则：无 MCV（不可重部署）、无战实验室/船厂、无高科单位；生产队列同时排 12 名基础步兵（盟 E1 200 cr，苏 E2 100 cr）和 30 辆主战坦克（MTNK 700，HTNK 900）。三序列同 §2（A 精炼厂优先、B 兵营优先、C 双精炼）。

### 4.1 盟军 meat
| 开局 | 战工厂 | 首辆坦克 | 第 6 辆坦克 | 首名步兵 | 第 12 名步兵 | 8m 坦克数 | 8m 部队价值 | 8m 现金 | 10m 现金 | J8 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A 单精炼·精炼厂优先 | 3:23 | 4:03 | 7:22 | 2:15 | 3:39 | 6 | 6600 | 2425 | 2311 | 9025 |
| B 单精炼·兵营优先 | 3:23 | 4:03 | 7:22 | **1:00** | **2:23** | 6 | 6600 | 2425 | 1811 | 9025 |
| C 双精炼 | 4:39 | 5:19 | 8:37 | 2:15 | 3:39 | 5 | 5900 | 5258 | 7144 | 11158 |

### 4.2 苏军 meat
| 开局 | 战工厂 | 首辆坦克 | 第 6 辆坦克 | 首名步兵 | 第 12 名步兵 | 8m 坦克数 | 8m 部队价值 | 8m 现金 | 10m 现金 | J8 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A 单精炼·精炼厂优先 | 3:16 | 4:00 | 7:41 | 2:04 | 2:46 | 6 | 6600 | 3921 | 3482 | 10521 |
| B 单精炼·兵营优先 | 3:16 | 4:00 | **7:41** | **0:48** | **1:30** | 6 | 6600 | 2921 | 2482 | 9521 |
| C 双精炼 | 4:31 | 5:16 | 8:57 | 2:04 | 2:46 | 4 | 4800 | 7458 | 9019 | 12258 |

**结论（回答“兵营优先？”）**：
- **最快 6 辆坦克**：A 与 B 并列（盟 7:22、苏 7:41）；C 慢 1:15/1:16（8:37/8:57），因为第二个精炼厂挤占建造队列 75.6 s。初始 10000 足以支持单精炼厂下连续坦克，收入不是首 6 辆的瓶颈，所以 **单精炼厂是坦克速攻最优**。
- **最快 12 名步兵**：B 明显最快（盟 2:23、苏 1:30；A 为 3:39/2:46），因为兵营早 18.9 s 完成；且 B 不推迟坦克（总建筑时间不变）。代价仅是收入到账晚 ~19 s：苏军 8m 现金少 1000，盟军 8m 现金相同（矿车周期对齐）；若纯坦克且不造步兵，A 的现金节奏更好。
- **推荐**：任何需要早期步兵/工程师的 meat 对局选 **B（`电厂→兵营→精炼厂→战工厂`）**；纯坦克且只看 8~10m 现金选 A。双精炼厂适合 10m 后长期战（10m 现金高 4800+），但会牺牲早期坦克timing。

---

## 5. NAVAL：最快首舰与陆军防御取舍

船厂前置 `PROC + POWER + 建造厂`；纯海军最快序列 `POW → REF → YARD`，不需兵营。Soviet 用 NAYARD/SUB，Allied 用 GAYARD/DEST；两者舰船均 1000 cr / 567 帧，差别来自电厂与矿车。

### 5.1 盟军 naval
| 方案（建筑序列） | 船厂完成 | 首舰 | 第二艘 | 5m 舰数 | 10m 舰数 | 10m 陆军单位数 | 10m 部队价值 | 10m 现金 | J10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| N0 纯海军 `POW→REF→YARD` | 2:27 | **3:04** | 3:42 | 4 | **11** | 0 | 11000 | 1205 | 12205 |
| N1 兵营优先 `POW→BARR→REF→YARD`（5 步兵） | 2:46 | 3:23 | 4:01 | 3 | 11 | 5 | 12000 | 45 | 12045 |
| N2 精炼优先+兵营 `POW→REF→BARR→YARD`（5 步兵） | 2:46 | 3:23 | 4:01 | 3 | 11 | 5 | 12000 | 468 | 12468 |
| N3 陆防先战工厂 `POW→REF→BARR→WEAP→YARD`（2 IFV） | 4:01 | 4:39 | 5:17 | 1 | 9 | 2 | 10200 | 468 | 10668 |
| N4 船厂后战工厂 `POW→REF→BARR→YARD→WEAP`（2 IFV） | 2:46 | 3:23 | 4:01 | 3 | 9 | 2 | 10200 | 468 | 10668 |

### 5.2 苏军 naval
| 方案（建筑序列） | 船厂完成 | 首舰 | 第二艘 | 5m 舰数 | 10m 舰数 | 10m 陆军单位数 | 10m 部队价值 | 10m 现金 | J10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| N0 纯海军 `POW→REF→YARD` | 2:19 | **2:57** | 3:35 | 4 | **12** | 0 | 12000 | 2206 | 14206 |
| N1 兵营优先 `POW→BARR→REF→YARD`（5 步兵） | 2:38 | 3:16 | 3:54 | 3 | 11 | 5 | 11500 | 707 | 12207 |
| N2 精炼优先+兵营 `POW→REF→BARR→YARD`（5 步兵） | 2:38 | 3:16 | 3:54 | 3 | 11 | 5 | 11500 | 1707 | 13207 |
| N3 陆防先战工厂 `POW→REF→BARR→WEAP→YARD`（2 轻甲） | 3:54 | 4:31 | 5:09 | 1 | 9 | 2 | 10000 | 1207 | 11207 |
| N4 船厂后战工厂 `POW→REF→BARR→YARD→WEAP`（2 轻甲） | 2:38 | 3:16 | 3:54 | 3 | 10 | 2 | 11000 | 505 | 11505 |

**结论**：
- **最快首舰**：Soviet 潜艇 **2:57**，Allied 驱逐舰 **3:04**；Soviet 快 **7.4 s**，因为 NAPOWR 600/340.2 帧 vs GAPOWR 800/453.6 帧（外加 War Miner 1000/min vs Chrono 500/35s≈857/min，10m 多 1 艘舰）。先造战工厂（N3）会把首舰推迟到 4:31/4:39（+1:35）。兵营若在船厂前，只推迟 18.9 s（首舰 3:16/3:23），但若把精炼厂放在兵营前（N2），首舰时间与兵营优先相同且 10m 现金更高；兵营优先仅让最初 5 名步兵早 ~19 s 出场。
- **是否先出陆军防御**：以“最快首舰/最大舰队”为目标，**不要先出兵营或战工厂，纯 `POW→REF→YARD` 最优**。如果必须防陆，最便宜的是船厂后补兵营（不推迟首舰，但 N4 造战工厂会因建筑队列/资金占用把 10m 舰数从 11 降到 9）；若对手 2 分钟内纯陆军 rush，可接受 19 s 延迟做 `POW→REF→BARR→YARD`（N2，精炼优先优于兵营优先的现金），但仍不建议先造战工厂（+75.6 s 建造成本 + 反坦克单位价值低于舰船）。
- 注意 naval 规则禁主战坦克，战工厂只能出 IFV/防空履带车/恐怖机器人等轻甲，防御性价比低。

---

## 6. MEGA WEALTH：占井 + 初始资金分配 + 20 分钟曲线

无精炼厂/矿车；推荐建筑链 `POW → BARR → WEAP`（电、兵营、战工厂同队列；战工厂只需兵营），并在兵营一完成就连续出工程师占井；战工厂完成后连续出坦克。初始资金分配（k=3 井）：

- 盟军：`GAPOWR 800 + GAPILE 500 + 3×ENGINEER 1500 + GAWEAP 2000 = 4800`；**余 5200**；三井启动金 +3000（1:17/1:36/1:55 占井），战工厂 2:08 完成时现金约 8440，可立即排队约 11 辆 MTNK（但受产能限制）。工程师完成时刻 1:11/1:30/1:49。
- 苏军：`NAPOWR 600 + NAHAND 500 + 3×ENGINEER 1500 + NAWEAP 2000 = 4600`；**余 5400**；三井启动金 +3000（1:10/1:28/1:47 占井），战工厂 2:00 完成时现金约 8640。工程师完成时刻 1:04/1:22/1:41。

### 6.1 k 口井、k 名工程师、20 分钟结果表
| 阵营 | k 井/工程师 | 战工厂 | 首辆坦克 | 第 3 辆坦克 | 5m 坦克 | 10m 坦克 | 20m 坦克 | 20m 部队价值 | 20m 现金 | 20m 累计收入 | J20=现金+部队价值 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 盟 | 0 | 2:08 | 2:47 | 4:07 | 4 | 9 | 9 | 6300 | 0 | 0 | 6300 |
| 盟 | 1 | 2:08 | 2:47 | 4:07 | 4 | 11 | 15 | 10500 | 0 | 4360 | 10500 |
| 盟 | 2 | 2:08 | 2:47 | 4:07 | 4 | 11 | 20 | 14000 | 0 | 8660 | 14000 |
| 盟 | 3 | 2:08 | 2:47 | 4:07 | 4 | 11 | 25 | 17500 | 0 | 12900 | 17500 |
| 盟 | 4 | 2:08 | 2:47 | 4:07 | 4 | 11 | 26 | 18200 | 2889 | 17080 | 21089 |
| 苏 | 0 | 2:00 | 2:44 | 4:13 | 4 | 7 | 7 | 6300 | 0 | 0 | 6300 |
| 苏 | 1 | 2:00 | 2:44 | 4:13 | 4 | 9 | 11 | 9900 | 0 | 4380 | 9900 |
| 苏 | 2 | 2:00 | 2:44 | 4:13 | 4 | 10 | 16 | 14400 | 0 | 8700 | 14400 |
| 苏 | 3 | 2:00 | 2:44 | 4:13 | 4 | 10 | 20 | 18000 | 0 | 12960 | 18000 |
| 苏 | 4 | 2:00 | 2:44 | 4:13 | 4 | 10 | 24 | 21600 | 126 | 17180 | 21726 |

**结论**：
- 每多占 1 口井（多 1 工程师 500 cr）立即给 +1000 启动金（净 +500）并 +180 cr/min；只要井存在且工程师能在战工厂完成前后造出，**占井数 k 越大，20m 总价值越高**（盟 k0→k4：6300→21089；苏：6300→21726）。
- 但**前期现金/坦克数**随 k 增加被工程师（每条 18.9 s）和 500 cr 占用：k=3 时首辆坦克仍在 2:47/2:44，5m 前 4 辆；k=4 时盟军 20m 现金剩余 2889 且只多 1 辆坦克（26 vs 25），因为单车产能见顶（~39.7 s/辆），说明**k≥4/时间长时第二座战工厂（MultipleFactory=0.8）可能值得**；苏军 4 井 24 辆（~44.2 s/辆）也接近产能上限。
- 苏军 HTNK 900 cr/辆、单辆价值更高，虽然首辆/单车周期比盟军慢，20m `现金+部队价值` 在 k≥2 时反超盟军（如 k3：18000 vs 17500；k4：21726 vs 21089）。
- 初始 10000 分配建议（k=3）：**1 电 + 兵营 + 3 工程师 + 战工厂 = 4800（盟）/4600（苏）**，余 5200/5400 全部留给坦克/后续；井启动金到账后可覆盖 9~11 辆坦克首付，之后靠 540 cr/min 井收入滚动。

---

## 7. 稳态生产的 LP / 比值贪心分析

### 7.1 模型
对每个队列 q（建筑 B、步兵 I、战车 V；可加船厂 N）与可造单位 i，设 `y_{q,i}` = 每分钟中该队列用于生产 i 的时间占比（0≤y≤1）。单位 i 的建造成本 `c_i`、时间 `t_i = 0.567 c_i btm_i /900 min`；队列运行时的资金消耗率 `r_i = c_i/t_i = 1587.3/btm_i cr/min`；战力产出率 `s_i = score_i/t_i`（score/分钟），其中定义 `score = Strength × DPS_vs_heavy`，`DPS_vs_heavy = damage×burst×verses[heavy]×15/ROF`。则稳态 LP：

```
max  Σ_{q,i} s_i y_{q,i}
s.t. Σ_i y_{q,i} ≤ 1                  ∀ q          （队列时间上限）
     Σ_{q,i} r_i y_{q,i} ≤ R                       （资金收入率，cr/min）
     y_{q,i} ≥ 0
```

**求解与最优性**：同一队列内，`s_i/r_i = score_i/c_i`（每 cr 战力）最大的单位支配其他单位（因为队列时间固定、按资金约束的影子价格 λ 比较 `s_i - λ r_i = r_i(w_i - λ)`）。选出每队列最优单位后，设队列 j 的 `w_j = score_j/c_j`、资金率 `a_j = r_j`、战力率 `p_j = w_j a_j`；问题化为 `max Σ p_j x_j, s.t. Σ a_j x_j ≤ R, 0≤x_j≤1`。按 `w_j` 降序贪心填满即为精确最优；KKT 条件：存在 λ≥0，`w_j>λ ⇒ x_j=1`，`w_j=λ` 可部分激活，`w_j<λ ⇒ x_j=0`，且资金约束取等（或全部队列满则未花费部分留存/扩张）。这就是“按每 1000 cr 战力产出（等价于每 cr 战力）排序”的比値贪心最优性条件。

### 7.2 代表单位指标（battle 规则，重型装甲基准）
| 阵营/组 | 单位 | 队列 | 造价 | btm | 建造时间(min) | 资金率(cr/min) | HP | DPS_H | score=HP×DPS | score/1000cr | score/min |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 盟 early | E1 GI | 步兵 | 200 | 1.0 | 0.126 | 1587.3 | 125 | 2.81 | 351.6 | 1757.8 | 2790.2 |
| 盟 early | MTNK Grizzly | 战车 | 700 | 1.5 | 0.661 | 1058.2 | 300 | 16.25 | 4875.0 | 6964.3 | 7369.6 |
| 盟 early | FV IFV | 战车 | 600 | 1.0 | 0.378 | 1587.3 | 200 | 5.25 | 1050.0 | 1750.0 | 2777.8 |
| 苏 early | E2 Conscript | 步兵 | 100 | 1.0 | 0.063 | 1587.3 | 125 | 2.25 | 281.2 | 2812.5 | 4464.3 |
| 苏 early | HTNK Rhino | 战车 | 900 | 1.3 | 0.737 | 1221.0 | 400 | 20.77 | 8307.7 | 9230.8 | 11270.8 |
| 苏 early | HTK Flak Track | 战车 | 500 | 1.0 | 0.315 | 1587.3 | 180 | 1.50 | 270.0 | 540.0 | 857.1 |
| 苏 late | SHK Shock Trooper | 步兵 | 500 | 1.0 | 0.315 | 1587.3 | 130 | 12.50 | 1625.0 | 3250.0 | 5158.7 |
| 苏 late | APOC Apocalypse | 战车 | 1750 | 1.0 | 1.102 | 1587.3 | 800 | 37.50 | 30000.0 | 17142.9 | 27210.9 |
| 尤里 early | INIT Initiate | 步兵 | 200 | 1.0 | 0.126 | 1587.3 | 100 | 6.25 | 625.0 | 3125.0 | 4960.3 |
| 尤里 early | LTNK Lasher | 战车 | 700 | 1.5 | 0.661 | 1058.2 | 300 | 16.25 | 4875.0 | 6964.3 | 7369.6 |

### 7.3 最优时间分配（建筑/步兵/战车，建筑队列按 1587.3 cr/min、即时战力 0）
**盟军 early（战车 MTNK w=6.964/1000cr，步兵 E1 w=1.758/1000cr）**
| R (cr/min) | 建筑 x% | 步兵 x% | 战车 x% | 花费(cr/min) | score/min | 留存(cr/min) |
|---:|---:|---:|---:|---:|---:|---:|
| 800 | 0.0 | 0.0 | 75.6 | 800.0 | 5571.4 | 0.0 |
| 1200 | 0.0 | 8.9 | 100.0 | 1200.0 | 7618.9 | 0.0 |
| 1600 | 0.0 | 34.1 | 100.0 | 1600.0 | 8322.0 | 0.0 |
| 2000 | 0.0 | 59.3 | 100.0 | 2000.0 | 9025.1 | 0.0 |
| 3000 | 22.3 | 100.0 | 100.0 | 3000.0 | 10159.8 | 0.0 |
| 4000 | 85.3 | 100.0 | 100.0 | 4000.0 | 10159.8 | 0.0 |

**苏军 early（战车 HTNK w=9.231/1000cr，步兵 E2 w=2.813/1000cr）**
| R (cr/min) | 建筑 x% | 步兵 x% | 战车 x% | 花费(cr/min) | score/min | 留存(cr/min) |
|---:|---:|---:|---:|---:|---:|---:|
| 800 | 0.0 | 0.0 | 65.5 | 800.0 | 7384.6 | 0.0 |
| 1200 | 0.0 | 0.0 | 98.3 | 1200.0 | 11076.9 | 0.0 |
| 1600 | 0.0 | 23.9 | 100.0 | 1600.0 | 12336.7 | 0.0 |
| 2000 | 0.0 | 49.1 | 100.0 | 2000.0 | 13461.7 | 0.0 |
| 3000 | 12.1 | 100.0 | 100.0 | 3000.0 | 15735.1 | 0.0 |
| 4000 | 75.1 | 100.0 | 100.0 | 4000.0 | 15735.1 | 0.0 |

**苏军 late（APOC 可用时，w=17.143/1000cr；步兵仍 E2）**
| R (cr/min) | 建筑 x% | 步兵 x% | 战车 x% | 花费(cr/min) | score/min |
|---:|---:|---:|---:|---:|---:|
| 800 | 0.0 | 0.0 | 50.4 | 800.0 | 13714.3 |
| 1200 | 0.0 | 0.0 | 75.6 | 1200.0 | 20571.4 |
| 1600 | 0.0 | 0.8 | 100.0 | 1600.0 | 27246.6 |
| 2000 | 0.0 | 26.0 | 100.0 | 2000.0 | 28371.6 |
| 3000 | 0.0 | 89.0 | 100.0 | 3000.0 | 31184.1 |
| 4000 | 52.0 | 100.0 | 100.0 | 4000.0 | 31675.2 |

**尤里 early（LTNK w=6.964，INIT w=3.125/1000cr）**：资金分配与盟军相同，score/min 为 R=800/1200/1600/2000/3000/4000 时 `5571.4/7812.7/9062.7/10312.7/12329.9/12329.9`。
**结论**：
- 任何 `R ≤ 约 2645 cr/min`（盟）或 `≤ 2808`（苏）时，**资金全部给战车队列**（不足则战车队列部分激活），步兵只吃溢出；只有 R 超过战车队列满速消耗后才轮到步兵；只有两者都满（盟 > 2645、苏 > 2808）剩余资金才进入建筑队列做扩张/留存。
- 若已解锁高阶单位，苏军 APOC 的每 cr 战力（17.14/1000cr）约为 Rhino 的 1.86 倍、E2 的 6.1 倍，故有实验室后应优先把战车队列切到 APOC；但建实验室/高阶的前置成本需按有限时域回收计算。
- **精炼厂投资回收**：额外矿车收入盟 857.1、苏 1000 cr/min；2000 cr 造价对应资金回收期 2.33/2.00 min，加上 75.6 s 建造时间约 **3.59/3.26 min** 的近似战力盈亏平衡。因此在 8~20 min 对局、且不会错过首辆坦克检查点时，早期精炼厂/第二精炼厂在 8m 目标下即回本（与 §2 C 开局 J8 更高一致）。

---

## 8. 推荐开局完成时间表

格式：`时间(min:s) 建造项 累计建筑花费 完成后现金 净电力`。生产队列检查点另列。CSV 文件名为 `curve_rec_<mode>_<side>.csv`（MW 为 `k3`）。

### 8.1 Battle / 盟军（双精炼厂）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:33 | GAPOWR | 800 | 9200 | 200 |
| 1:49 | GAREFN | 2800 | 7200 | 150 |
| 2:08 | GAPILE | 3300 | 6700 | 140 |
| 3:23 | GAREFN | 5300 | 5700 | 90 |
| 4:39 | GAWEAP | 7300 | 5700 | 65 |
| 5:09 | GAPOWR（第 2 座） | 8100 | 5366 | 265 |
| 5:47 | GAAIRC | 9100 | 4700 | 215 |
| 7:03 | GATECH | 11100 | 3368 | 115 |

生产检查点：首辆 MTNK **5:19**；坦克完成时间 5:19/5:58/6:38/7:18/7:58/8:37/9:17/9:57；10m 8 辆（价值 5600），现金 5m/8m/10m=5273/3858/5744，累计收入 12500，J8=7358。

### 8.2 Battle / 苏军（双精炼厂）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:26 | NAPOWR | 600 | 9400 | 150 |
| 1:41 | NAREFN | 2600 | 7400 | 100 |
| 2:00 | NAHAND | 3100 | 6900 | 90 |
| 3:16 | NAREFN | 5100 | 5900 | 40 |
| 4:31 | NAWEAP | 7100 | 5900 | 15 |
| 4:54 | NAPOWR（第 2 座） | 7700 | 5837 | 165 |
| 5:32 | NARADR | 8700 | 5069 | 115 |
| 6:48 | NATECH | 10700 | 4532 | 15 |

生产检查点：首辆 HTNK **5:16**；坦克完成时间 5:16/6:00/6:44/7:28/8:13/8:57/9:41；10m 7 辆（价值 6300），现金 5m/8m/10m=5565/5058/6619，累计收入 14000，J8=8658。

### 8.3 Meat / 盟军（兵营优先，单精炼厂）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:33 | GAPOWR | 800 | 9200 | 200 |
| 0:52 | GAPILE | 1300 | 8700 | 190 |
| 2:08 | GAREFN | 3300 | 4710 | 140 |
| 3:23 | GAWEAP | 5300 | 3300 | 115 |

生产检查点：首名 E1 **1:00**，第 12 名 E1 **2:23**；首辆 MTNK **4:03**，第 6 辆 **7:22**；8m 部队价值 6600，现金 2425。

### 8.4 Meat / 苏军（兵营优先，单精炼厂）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:26 | NAPOWR | 600 | 9400 | 150 |
| 0:45 | NAHAND | 1100 | 8900 | 140 |
| 2:00 | NAREFN | 3100 | 5700 | 90 |
| 3:16 | NAWEAP | 5100 | 4700 | 65 |

生产检查点：首名 E2 **0:48**，第 12 名 E2 **1:30**；首辆 HTNK **4:00**，第 6 辆 **7:41**；8m 部队价值 6600，现金 2921（精炼优先 A 为 3921）。

### 8.5 Naval / 盟军（纯海军速船）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:33 | GAPOWR | 800 | 9200 | 200 |
| 1:49 | GAREFN | 2800 | 7200 | 150 |
| 2:27 | GAYARD | 3800 | 6700 | 125 |

生产检查点：首艘 DEST **3:04**，第 2/3 艘 3:42/4:20；5m 4 艘、10m 11 艘（价值 11000），10m 现金 1205。

### 8.6 Naval / 苏军（纯海军速艇）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:26 | NAPOWR | 600 | 9400 | 150 |
| 1:41 | NAREFN | 2600 | 7400 | 100 |
| 2:19 | NAYARD | 3600 | 6400 | 80 |

生产检查点：首艘 SUB **2:57**，第 2/3 艘 3:35/4:12；5m 4 艘、10m 12 艘（价值 12000），10m 现金 2206。

### 8.7 MW / 盟军（k=3 井，3 工程师）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:33 | GAPOWR | 800 | 9200 | 200 |
| 0:52 | GAPILE | 1300 | 8700 | 190 |
| 1:11/1:30/1:49 | ENGINEER×3（步兵队列） | — | — | — |
| 1:17/1:36/1:55 | 占 3 口井（+3000 启动金） | — | — | — |
| 2:08 | GAWEAP | 3300 | 8440 | 165 |

生产检查点：首辆 MTNK **2:47**，第 3 辆 **4:07**；5m/10m/20m 坦克数 4/11/25，20m 部队价值 17500、现金 0、累计井收入 12900（`curve_rec_mw_allied_k3.csv`）。

### 8.8 MW / 苏军（k=3 井，3 工程师）
| 时间 (min:s) | 建造项 | 累计建筑花费 | 完成后现金 | 净电力 |
|---|---|---:|---:|---:|
| 0:26 | NAPOWR | 600 | 9400 | 150 |
| 0:45 | NAHAND | 1100 | 8900 | 140 |
| 1:04/1:22/1:41 | ENGINEER×3（步兵队列） | — | — | — |
| 1:10/1:28/1:47 | 占 3 口井（+3000 启动金） | — | — | — |
| 2:00 | NAWEAP | 3100 | 8640 | 115 |

生产检查点：首辆 HTNK **2:44**，第 3 辆 **4:13**；5m/10m/20m 坦克数 4/10/20，20m 部队价值 18000、现金 0、累计井收入 12960（`curve_rec_mw_soviet_k3.csv`）。

---

## 9. 对后续 bot 的可执行检查点与可验证预测

### 9.1 检查点（到点未达即偏慢）
- **Battle 盟**：`1:50` 前完成首个精炼厂；`3:25` 前 2 精炼厂+兵营；`4:45` 前战工厂；`5:25` 前首辆 MTNK；`7:05` 前实验室且净电 ≥0；`8:00` 时 ≥5 辆坦克/现金约 3.8k（C）；`10:00` ≥8 辆（或按 A 路线 ≥9 辆、现金 ~0.9k）。
- **Battle 苏**：`0:30` 电厂、`1:45` 首精炼厂、`3:20` 双精炼+兵营、`4:35` 战工厂、`5:20` 首辆 HTNK、`6:50` 实验室且净电 ≥0；`10:00` ≥7 辆（C）或 A 路线 ≥9 辆。
- **Meat**：`0:55` 兵营（盟）/`0:50` 兵营（苏）；`3:30` 前战工厂；`4:05` 首辆坦克；`7:25`（盟）/`7:45`（苏）前 6 辆坦克；若造 12 步兵，`2:25`（盟）/`1:35`（苏）前完成。
- **Naval**：`2:25`（苏）/`2:35`（盟）前船厂；`3:00`（苏）/`3:10`（盟）前首舰；`5:00` 4 艘；`10:00` 苏 12 艘/盟 11 艘。若 3:20 后仍无首舰，检查是否误先造兵营/战工厂或电力不足。
- **MW（k=3）**：`0:50` 兵营；`1:15`/`1:05` 前第一名工程师并开始占井；`2:10` 前战工厂；`2:50` 前首辆坦克；`5:00` ≥4 辆；`10:00` ≥11（盟）/10（苏）辆；`20:00` 25（盟）/20（苏）辆。20 分钟时若井≥4 且现金仍有剩余，考虑第二战工厂。

### 9.2 可用对局验证的预测
1. **Battle 双精炼 vs 单精炼**：若双方无交战干扰，双精炼方在 `5:00` 现金多约 2300（盟）/2500（苏），`8:00` 现金多约 2800（盟）/3500（苏），但首辆坦克晚 1:15；`10:00` 双精炼方多 1 辆坦克的现金余量约 4800~5500。
2. **Battle A vs B**：两者首辆坦克时间差 <1 s；若没有造步兵，B 在 `8:00` 苏军现金应比 A 少约 1000（盟军 8m 可能相同），但 B 的首名步兵/工程师早 19 s。
3. **Meat**：单精炼厂 B 的 6 辆坦克在 `7:22`（盟）/`7:41`（苏）前完成；双精炼厂同条件 `8:37`/`8:57` 才完成，但 `10:00` 现金多 4800~5500。B 的 12 步兵应比 A 早 1:15~1:16。
4. **Naval**：纯 rush 的 Soviet 首艇应比 Allied 首驱早约 7 s（2:57 vs 3:04）；先造兵营首舰约晚 19 s，先造战工厂约晚 1:35；若 `10:00` 舰数 <10，检查是否先造了战工厂或矿车/精炼厂被打。
5. **MW**：工程师占井一旦到点，现金应立即跳升 +1000；k=3 时 2:00 前后现金应约 8.4~8.6k（已扣建筑/工程师、已收 3 口井启动金）；`20:00` k=3 盟/苏 20m 部队价值应约 17.5k/18k，k=4 约 18.2k/21.6k（若未达，检查是否留给坦克的初始资金不足或工程师被卡）。
6. **LP 预测**：收入 1500 cr/min 以下时，把资金投入战车队列的边际战力最高；2000 cr/min 时战车队列应 100% 运行，剩余约 400~780 cr/min 才可分给步兵；建筑队列只在收入 >2645（盟）/2808（苏）cr/min 或存在 >3.6 min 回收期的精炼厂投资时才有正收益。

---

## 10. 文件清单
- `sim.jl`：逐帧仿真器（建筑/步兵/战车/海军/空军队列、资金、电力、矿车 dock、油井、CSV 输出）。
- `experiments.jl`：battle 三开局/束搜索、meat、naval、mw、推荐开局时间表。
- `lp.jl`：单位战力指标、LP 比值贪心、精炼厂回收期。
- `experiment_out.txt` / `lp_out.txt`：运行输出（含全部表的原始数字）。
- `curve_*.csv`：各方案逐秒资金/累计收入/收入率（trailing 60s）/电力曲线；推荐开局为 `curve_rec_*.csv`；另含 `curve_battle_*_{A_ref_first,B_bar_first,C_double_ref,beam_econ}.csv`、`curve_meat_*_{A,B,C}*.csv`、`curve_naval_*_N0..N4*.csv`、`curve_mw_{allied,soviet}_k0..k4.csv`。

## 附录 D：战斗效能、防御与超级武器（combat 子代理）

# RA Arena 战斗效能与兵种交换比模型（battle / meat / naval / mw）

> 数据源：`/workspace/ini/rulesmd.ini` + 模式覆盖 `ini/MPBattleMD.ini`、`MPMeatMD.ini`、`MPNavalMD.ini`、`MPMWMD.ini`；共享解析器 `/workspace/work/RA2.jl`。所有数字均由本目录 Julia 脚本实际运行生成（Julia 1.11，仅标准库）。

## 0. 文件与复现

- `stats.jl`：各模式/阵营可建造战斗单位成本效能表与 Top8（输出 `efficiency_*.csv`、`rankings_*.md`、`verses_warheads.csv/md`、`weapons_table.md`）。
- `defense.jl`：防御建筑指标（`defense.csv/md`、`defense_garr.txt`）。
- `lanchester.jl`：连续时间 Lanchester 平方律 + 射程先手窗口（`lanchester.csv/md`）。
- `montecarlo.jl`：15 帧/步离散随机对决，2000 次/组（`montecarlo.csv/md`）。
- `superweapons.jl`：超级武器参数、首次就绪时间线、核弹/闪电风暴期望伤害（`superweapons.csv/md`、`superweapon_timeline.csv`、`nuke_radial.csv`）。
- `results.txt`：关键运行输出汇总。

## 1. 假设、变量与公式

- 逻辑时钟 15 帧/秒（1 秒 = 15 帧）。RA2 `ROF` 为帧；`DPS_a = Damage × Burst × Verses(a) / ROF × 15`（每秒伤害）。
- 有效生命 `EHP_AP/SA/HE = Strength / Verses_wh(armor)`；对典型来袭弹头 AP（反装甲）、SA（轻武器）、HE（高爆）。
- 成本效能指数（Lanchester 平方律单项计分）`I = √(EHP_ref × DPS_target)`；`指数/1000cr = I / cost × 1000`；生产时间效能 `I / buildframes`。
  - 对重装甲/轻装甲：`DPS_target = DPS_heavy/light`，`EHP_ref = EHP_AP`；
  - 对步兵：`DPS_inf = (DPS_none + DPS_flak)/2`，`EHP_ref = EHP_SA`；
  - 对建筑：`DPS_bldg = (DPS_wood + DPS_steel)/2`，`EHP_ref = EHP_AP`。
- `buildframes(t) = 0.567 × cost × btm`（RA2.jl 的 `KAPPA=0.9×0.7×900/1000`；含引擎 0.9 系数假设；15fps 下 ÷15 为秒）。
- 可建造：`1 ≤ TechLevel ≤ 10 && cost > 0`。`meat` 额外剔除全部海军单位（`GAYARD/NAYARD/YAYARD` 被覆盖为 TechLevel=11），但依任务说明保留 `ROBO`（严格按建筑前置 `GAROBO` 被禁则不可造，见 §8 注）；`mw` 科技树与 battle 相同，仅经济系数不同（`types_buildable` 中仅 HARV/SMIN 被禁，不影响战斗单位，故 mw 排行同 battle）。
- 排行排除的“非持续直射/特效/自杀/占位武器”单位仍保留在 CSV，但 `rankok=0`：`TERROR, IVAN, CIVAN, DTRUCK`（一次性炸弹/自杀）、`TELE`（磁力束）、`YURI, PTROOP`（心控）、`CLEG`（超时空抹除）、`CAOS`（混乱气体）。`AEGIS` 为纯防空（LandTargeting=1），对海/对地 DPS 记 0。
- 特殊解析（为纠正 RA2.jl 只读 `Primary` 的局限）：
  - `SREF` 读取 `Weapon1=Comet`（D=100, ROF=100, Range=10, CometWH）；
  - `V3` 读取生成火箭 `V3RocketDamage=200, ROF=150, Range=18, V3WH`；
  - `DRED` 读取生成导弹 `DMISL`：`DMislDamage=300`（精英 600）、`ROF=50, Burst=2, Range=25, DMISLWH`；
  - `DLPH` 声波：`IsSonic` 的 `Damage=4` 不结算，`AmbientDamage=10` 沿弹道每帧结算；取 20 帧声波内约 15 帧命中（`150 原始伤害/120帧`），为参数化假设（见 §8，灵敏度高）；
  - `DEST` 对潜：使用 `ASW` 生成的 `ASWBomb`（D=50, 150 帧周期, APSplash）；对水面用 `155mm`；
  - `YTNK/YAGGUN` 加特林：排行用三级稳态 `AGGattling3`（SSA），防空用 `AAGattCann3`；离散仿真中 YTNK 直接用三级稳态，未模拟 600 帧预热；
  - `GGI` 反装甲用副武器 `MissileLauncher`；`E1` 未部署用 `M60`，部署用 `Para`（`DeployFire` + Secondary）；
  - `ZEP`（Kirov）`Armor=medium` 不在 RA2.jl `ARMORS` 列表内，按 `heavy` 映射（战斗单位中仅 Kirov 用 medium）。

## 2. 主要武器与弹头 Verses 表（rulesmd.ini）


| Weapon | Damage | ROF(f) | Range | Burst | Warhead | Projectile |
|---|---:|---:|---:|---:|---|---|
| M60 | 15 | 20 | 4 | 1 | SA | InvisibleLow |
| M1Carbine | 15 | 25 | 4 | 1 | SA | InvisibleLow |
| Para | 25 | 15 | 5 | 1 | SSA | InvisibleLow |
| MissileLauncher | 40 | 40 | 8 | 1 | GUARDWH | AAHeatSeeker2 |
| 105mm | 65 | 60 | 5 | 1 | AP | Cannon |
| 120mm | 90 | 65 | 5.75 | 1 | AP | Cannon |
| 120mmx | 100 | 80 | 5.75 | 2 | ApocAP | Cannon |
| MammothTusk | 50 | 80 | 8 | 2 | HE | AAHeatSeeker |
| TankBolt | 135 | 75 | 4 | 1 | Electric | InvisibleLow |
| SABOT | 150 | 70 | 5 | 1 | UltraAP | Cannon |
| ATGUN | 65 | 60 | 5 | 1 | AP | Cannon |
| HoverMissile | 25 | 50 | 6 | 2 | HE | AAHeatSeeker2 |
| AGGattling | 25 | 16 | 6 | 2 | GattWH | Invisiblelow |
| AGGattling2 | 25 | 16 | 6 | 2 | SA | Invisiblelow |
| AGGattling3 | 25 | 16 | 6 | 2 | SSA | Invisiblelow |
| AAGattling | 25 | 16 | 8 | 2 | GattWH | Invisible4 |
| FlakTrackGun | 25 | 25 | 5 | 1 | FlakTWH | FlakTProj |
| FlakTrackAAGun | 35 | 25 | 10 | 1 | FlakWH | FlakProj |
| FlakGuyGun | 20 | 20 | 5 | 1 | FlakTWH | FlakTProj |
| 20mmRapid | 30 | 20 | 5.5 | 1 | HARVWH | InvisibleLow |
| Robogun | 65 | 60 | 5 | 1 | AP | Cannon |
| DroneJump | 50 | 60 | 1.83 | 1 | Parasite | JUMP |
| MirageGun | 100 | 70 | 7 | 1 | MirageWH | InvisibleLow |
| CoilBolt | 200 | 80 | 7 | 1 | Electric | Invisible |
| OPCoilBolt | 300 | 80 | 8 | 1 | Electric | InvisibleHigh |
| PrismShot | 120 | 45 | 8 | 1 | PrismWarhead | InvisibleHigh |
| GrandCannonWeapon | 150 | 120 | 15 | 1 | GrandCannonWH | GrandCannonBall |
| Vulcan | 50 | 26 | 5.5 | 1 | SA | InvisibleLow |
| Vulcan2 | 50 | 26 | 5.5 | 1 | SA | InvisibleLow |
| RedEye2 | 75 | 55 | 12 | 1 | SAMWH | AAHeatSeeker |
| FlakWeapon | 40 | 20 | 12 | 1 | FlakWH | FlakProj |
| Medusa | 100 | 15 | 12 | 1 | SAMWH | MedusaProjectile |
| 155mm | 60 | 110 | 8 | 1 | ARTYHE | Ballistic |
| ASWLauncher | 1 | 150 | -2 | 1 | Special | ASWVirt |
| SubTorpedo | 100 | 120 | 7 | 1 | APSplash | Torpedo |
| BoomerTorpedo | 60 | 120 | 7 | 2 | APSplash2 | Torpedo |
| CruiseLauncher | 25 | 50 | 20 | 2 | Special | InvisibleHigh |
| SonicZap | 4 | 120 | 6 | 1 | SonicWarhead | Sonic |
| BlackHawkCannon | 35 | 40 | 6 | 1 | SA | QuadShell |
| Maverick | 150 | 10 | 6 | 1 | ORCAAP | AirToGroundMissile |
| Maverick2 | 200 | 10 | 6 | 1 | ORCAAP | AirToGroundMissile |
| DredLauncher | 50 | 50 | 25 | 2 | Special | InvisibleHigh |


### 弹头 Verses（列为护甲类，单位 %；数据来自 `verses_warheads.csv`）


| 弹头 | none | flak | plate | wood | light | heavy | steel | concrete | special_1 | special_2 | special_3 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| AP | 25 | 25 | 15 | 75 | 100 | 100 | 65 | 45 | 60 | 60 | 100 |
| SA | 100 | 80 | 80 | 50 | 25 | 25 | 75 | 50 | 25 | 100 | 100 |
| HE | 100 | 100 | 100 | 70 | 70 | 35 | 75 | 40 | 20 | 80 | 100 |
| HollowPoint | 200 | 100 | 100 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 100 |
| Fire | 600 | 500 | 200 | 60 | 30 | 5 | 150 | 100 | 2 | 200 | 100 |
| PrismWarhead | 200 | 100 | 100 | 100 | 100 | 100 | 50 | 50 | 50 | 200 | 100 |
| CometWH | 100 | 100 | 100 | 75 | 50 | 50 | 200 | 200 | 200 | 100 | 100 |
| MirageWH | 100 | 100 | 80 | 100 | 100 | 100 | 30 | 20 | 20 | 100 | 100 |
| ApocAP | 25 | 25 | 25 | 75 | 100 | 100 | 100 | 100 | 70 | 60 | 100 |
| UltraAP | 2 | 2 | 2 | 100 | 40 | 100 | 2 | 2 | 2 | 2 | 100 |
| SSA | 100 | 100 | 100 | 60 | 40 | 40 | 75 | 50 | 25 | 100 | 100 |
| Electric | 100 | 100 | 100 | 85 | 100 | 100 | 50 | 50 | 50 | 200 | 100 |
| FlakWH | 150 | 80 | 50 | 100 | 100 | 20 | 0 | 0 | 0 | 100 | 100 |
| Super | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 |
| FlakTWH | 150 | 125 | 100 | 60 | 10 | 10 | 30 | 20 | 10 | 100 | 100 |
| APSplash | 25 | 25 | 25 | 75 | 100 | 100 | 65 | 65 | 60 | 25 | 100 |
| APSplash2 | 100 | 100 | 100 | 75 | 100 | 100 | 65 | 65 | 60 | 25 | 100 |
| DMISLWH | 100 | 90 | 80 | 100 | 80 | 80 | 85 | 65 | 28 | 80 | 0 |
| SAMWH | 100 | 100 | 100 | 100 | 100 | 100 | 0 | 0 | 0 | 100 | 100 |
| GattWH | 100 | 80 | 70 | 50 | 30 | 10 | 10 | 5 | 3 | 200 | 50 |
| HARVWH | 100 | 80 | 70 | 50 | 20 | 20 | 20 | 15 | 10 | 400 | 100 |
| ARTYHE | 100 | 80 | 60 | 100 | 60 | 60 | 100 | 100 | 60 | 100 | 100 |
| GrandCannonWH | 100 | 100 | 100 | 100 | 100 | 100 | 50 | 100 | 50 | 100 | 100 |
| IonWH | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 2 | 100 | 100 |
| NUKE | 100 | 100 | 100 | 200 | 100 | 100 | 60 | 100 | 8 | 100 | 100 |
| RadSite | 100 | 100 | 100 | 50 | 10 | 10 | 0 | 0 | 0 | 100 | 100 |
| SonicWarhead | 100 | 100 | 100 | 100 | 80 | 80 | 100 | 60 | 60 | 100 | 100 |
| Mutate | 100 | 100 | 100 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Parasite | 100 | 100 | 100 | 100 | 100 | 100 | 0 | 0 | 0 | 0 | 0 |


补充：`Spectre`、`Sark` 在 rulesmd.ini 中不存在；`Prism` 对应弹头实际名为 `PrismWarhead`，`Comet` 对应 `CometWH`。`Fire` 对 none/flak/plate/wood/light/heavy/steel/concrete = 600/500/200/60/30/5/150/100%。`NUKE` = 100/100/100/200/100/100/60/100（另见 §7）；`RadSite` = 100/100/100/50/10/10/0/0%。`AP` 对 steel 仅 65%，`UltraAP` 对 steel 仅 2%（坦歼拆建筑极差）。

## 3. 各模式可建造战斗单位与成本效能排行

CSV 中各模式逐阵营列出**全部**可建造战斗单位（含 `rankok=0` 特殊单位及全部指标列）：`efficiency_battle.csv`、`efficiency_meat.csv`、`efficiency_naval.csv`、`efficiency_mw.csv`。下列排行按可建造单位（`rankok=1`）给出每模式/每阵营 Top8；`mw` 与 battle 科技相同，排行同 `rankings_battle.md`（仅经济收益不同）。

### 3.0 名册规模

| 模式 | 唯一战斗单位数 | 阵营-单位行数 | Allied | Soviet | Yuri | 说明 |
|---|---:|---:|---:|---:|---:|---|
| battle | 64 | 87 | 33 (19步/12车/2机) | 31 (18/13/0) | 23 (16/7/0) | 全科技 |
| meat | 34 | 55 | 19 (13/5/1) | 20 (15/5/0) | 16 (14/2/0) | 禁海军/超武/高级单位；保留 ROBO |
| naval | 47 | 70 | 26 (17/8/1) | 26 (18/8/0) | 18 (16/2/0) | 禁 HTNK/MTNK/LTNK/APOC/MGTK/V3/SREF 等 |
| mw | 64 | 87 | 33 | 31 | 23 | 与 battle 同科技树，仅经济（`GrowthPercentage=0` 等） |

### 3.1 battle 各阵营 Top8


# 成本效能排行 — battle 模式

## Allied（29 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 2 | Guardian GI (GGI) | 400 | 100 | none | 15.00 | 400.0 | 193.65 | 0.3415 |
| 3 | GI (E1) | 200 | 125 | none | 2.81 | 500.0 | 187.50 | 0.3307 |
| 4 | Intruder (ORCA) | 1200 | 150 | light | 225.00 | 150.0 | 153.09 | 0.2700 |
| 5 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 32.14 | 400.0 | 125.99 | 0.2222 |
| 6 | Dolphin (DLPH) | 500 | 200 | light | 15.00 | 200.0 | 109.54 | 0.1932 |
| 7 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 8 | Robot Tank (ROBO) | 600 | 180 | heavy | 16.25 | 180.0 | 90.14 | 0.1223 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 2 | GI (E1) | 200 | 125 | none | 2.81 | 500.0 | 187.50 | 0.3307 |
| 3 | Intruder (ORCA) | 1200 | 150 | light | 225.00 | 150.0 | 153.09 | 0.2700 |
| 4 | Guardian GI (GGI) | 400 | 100 | none | 7.50 | 400.0 | 136.93 | 0.2415 |
| 5 | Dolphin (DLPH) | 500 | 200 | light | 15.00 | 200.0 | 109.54 | 0.1932 |
| 6 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 7 | Robot Tank (ROBO) | 600 | 180 | heavy | 16.25 | 180.0 | 90.14 | 0.1223 |
| 8 | Rocketeer (JUMPJET) | 600 | 125 | none | 5.00 | 500.0 | 83.33 | 0.1470 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 800.0 | 408.25 | 0.7200 |
| 2 | Intruder (ORCA) | 1200 | 150 | light | 225.00 | 600.0 | 306.19 | 0.5400 |
| 3 | Dolphin (DLPH) | 500 | 200 | light | 18.75 | 800.0 | 244.95 | 0.4320 |
| 4 | SEAL (GHOST) | 1000 | 125 | flak | 281.25 | 156.2 | 209.63 | 0.3697 |
| 5 | Tanya (TANY) | 1500 | 200 | flak | 375.00 | 250.0 | 204.12 | 0.3600 |
| 6 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 8 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | GI (E1) | 200 | 125 | none | 7.03 | 500.0 | 296.46 | 0.5229 |
| 2 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 3 | Intruder (ORCA) | 1200 | 150 | light | 225.00 | 150.0 | 153.09 | 0.2700 |
| 4 | Guardian GI (GGI) | 400 | 100 | none | 8.25 | 400.0 | 143.61 | 0.2533 |
| 5 | Dolphin (DLPH) | 500 | 200 | light | 18.75 | 200.0 | 122.47 | 0.2160 |
| 6 | Rocketeer (JUMPJET) | 600 | 125 | none | 8.44 | 500.0 | 108.25 | 0.1909 |
| 7 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 16.39 | 400.0 | 89.97 | 0.1587 |
| 8 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 11.38 | 300.0 | 83.45 | 0.0981 |

## Soviet（25 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 2.25 | 500.0 | 335.41 | 0.5916 |
| 2 | Shock Trooper (SHK) | 500 | 130 | plate | 12.50 | 866.7 | 208.17 | 0.3671 |
| 3 | Kirov Airship (ZEP) | 2000 | 2000 | medium | 26.25 | 2000.0 | 114.56 | 0.2021 |
| 4 | Desolater (DESO) | 600 | 150 | plate | 3.75 | 1000.0 | 102.06 | 0.1800 |
| 5 | Rhino Heavy Tank (HTNK) | 900 | 400 | heavy | 20.77 | 400.0 | 101.27 | 0.1374 |
| 6 | Apocalypse (APOC) | 1750 | 800 | heavy | 37.50 | 800.0 | 98.97 | 0.1746 |
| 7 | Dreadnought (DRED) | 2000 | 800 | heavy | 45.00 | 800.0 | 94.87 | 0.1673 |
| 8 | Boris (BORIS) | 1500 | 200 | flak | 24.38 | 800.0 | 93.09 | 0.1642 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 2.25 | 500.0 | 335.41 | 0.5916 |
| 2 | Shock Trooper (SHK) | 500 | 130 | plate | 12.50 | 866.7 | 208.17 | 0.3671 |
| 3 | Desolater (DESO) | 600 | 150 | plate | 5.62 | 1000.0 | 125.00 | 0.2205 |
| 4 | Kirov Airship (ZEP) | 2000 | 2000 | medium | 26.25 | 2000.0 | 114.56 | 0.2021 |
| 5 | Rhino Heavy Tank (HTNK) | 900 | 400 | heavy | 20.77 | 400.0 | 101.27 | 0.1374 |
| 6 | Apocalypse (APOC) | 1750 | 800 | heavy | 37.50 | 800.0 | 98.97 | 0.1746 |
| 7 | Dreadnought (DRED) | 2000 | 800 | heavy | 45.00 | 800.0 | 94.87 | 0.1673 |
| 8 | Boris (BORIS) | 1500 | 200 | flak | 24.38 | 800.0 | 93.09 | 0.1642 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Kirov Airship (ZEP) | 2000 | 2000 | medium | 75.00 | 8000.0 | 387.30 | 0.6831 |
| 2 | Dreadnought (DRED) | 2000 | 800 | heavy | 162.00 | 3200.0 | 360.00 | 0.6349 |
| 3 | Conscript (E2) | 100 | 125 | flak | 8.10 | 156.2 | 355.76 | 0.6274 |
| 4 | Sea Scorpion (HYD) | 600 | 400 | heavy | 20.62 | 1600.0 | 302.77 | 0.5340 |
| 5 | Flak Track (HTK) | 500 | 180 | heavy | 20.62 | 720.0 | 243.72 | 0.4298 |
| 6 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 8 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 5.62 | 500.0 | 530.33 | 0.9353 |
| 2 | Flak Trooper (FLAKT) | 300 | 100 | none | 6.75 | 400.0 | 173.21 | 0.3055 |
| 3 | Shock Trooper (SHK) | 500 | 130 | plate | 8.44 | 866.7 | 171.03 | 0.3016 |
| 4 | Kirov Airship (ZEP) | 2000 | 2000 | medium | 58.12 | 2000.0 | 170.48 | 0.3007 |
| 5 | Dreadnought (DRED) | 2000 | 800 | heavy | 112.50 | 800.0 | 150.00 | 0.2646 |
| 6 | Desolater (DESO) | 600 | 150 | plate | 3.75 | 1000.0 | 102.06 | 0.1800 |
| 7 | Apocalypse (APOC) | 1750 | 800 | heavy | 32.81 | 800.0 | 92.58 | 0.1633 |
| 8 | Sea Scorpion (HYD) | 600 | 400 | heavy | 6.75 | 400.0 | 86.60 | 0.1527 |

## Yuri（18 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 6.25 | 400.0 | 250.00 | 0.4409 |
| 2 | Gattling Tank (YTNK) | 600 | 210 | light | 18.75 | 210.0 | 104.58 | 0.1844 |
| 3 | Lasher Light Tank (LTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 4 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 5 | Yuri Boomer (BSUB) | 2000 | 1200 | heavy | 15.00 | 1200.0 | 67.08 | 0.1183 |
| 6 | Floating Disk (DISK) | 1750 | 600 | light | 8.44 | 600.0 | 40.66 | 0.0717 |
| 7 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 6.25 | 400.0 | 250.00 | 0.4409 |
| 2 | Gattling Tank (YTNK) | 600 | 210 | light | 18.75 | 210.0 | 104.58 | 0.1844 |
| 3 | Lasher Light Tank (LTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 4 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 5 | Yuri Boomer (BSUB) | 2000 | 1200 | heavy | 15.00 | 1200.0 | 67.08 | 0.1183 |
| 6 | Floating Disk (DISK) | 1750 | 600 | light | 8.44 | 600.0 | 40.66 | 0.0717 |
| 7 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Gattling Tank (YTNK) | 600 | 210 | light | 46.88 | 840.0 | 330.72 | 0.5833 |
| 2 | Yuri Initiate (INIT) | 200 | 100 | none | 22.50 | 100.0 | 237.17 | 0.4183 |
| 3 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 4 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 5 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Yuri Brute (BRUTE) | 500 | 200 | plate | 25.00 | 250.0 | 158.11 | 0.2789 |
| 8 | Flak Trooper (FLAKT) | 300 | 100 | none | 20.62 | 100.0 | 151.38 | 0.2670 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 15.62 | 400.0 | 395.28 | 0.6972 |
| 2 | Flak Trooper (FLAKT) | 300 | 100 | none | 6.75 | 400.0 | 173.21 | 0.3055 |
| 3 | Yuri Brute (BRUTE) | 500 | 200 | plate | 3.75 | 1333.3 | 141.42 | 0.2494 |
| 4 | Gattling Tank (YTNK) | 600 | 210 | light | 31.64 | 210.0 | 135.86 | 0.2396 |
| 5 | Lasher Light Tank (LTNK) | 700 | 300 | heavy | 11.38 | 300.0 | 83.45 | 0.0981 |
| 6 | Yuri Boomer (BSUB) | 2000 | 1200 | heavy | 10.50 | 1200.0 | 56.12 | 0.0990 |
| 7 | Floating Disk (DISK) | 1750 | 600 | light | 12.66 | 600.0 | 49.80 | 0.0878 |
| 8 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |



### 3.2 meat 各阵营 Top8


# 成本效能排行 — meat 模式

## Allied（17 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 2 | Guardian GI (GGI) | 400 | 100 | none | 15.00 | 400.0 | 193.65 | 0.3415 |
| 3 | GI (E1) | 200 | 125 | none | 2.81 | 500.0 | 187.50 | 0.3307 |
| 4 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 32.14 | 400.0 | 125.99 | 0.2222 |
| 5 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 6 | Robot Tank (ROBO) | 600 | 180 | heavy | 16.25 | 180.0 | 90.14 | 0.1223 |
| 7 | IFV (FV) | 600 | 200 | light | 5.25 | 200.0 | 54.01 | 0.0952 |
| 8 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 2 | GI (E1) | 200 | 125 | none | 2.81 | 500.0 | 187.50 | 0.3307 |
| 3 | Guardian GI (GGI) | 400 | 100 | none | 7.50 | 400.0 | 136.93 | 0.2415 |
| 4 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 5 | Robot Tank (ROBO) | 600 | 180 | heavy | 16.25 | 180.0 | 90.14 | 0.1223 |
| 6 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 12.86 | 400.0 | 79.68 | 0.1405 |
| 7 | IFV (FV) | 600 | 200 | light | 10.50 | 200.0 | 76.38 | 0.1347 |
| 8 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 800.0 | 408.25 | 0.7200 |
| 2 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 3 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 4 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 5 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | IFV (FV) | 600 | 200 | light | 15.00 | 800.0 | 182.57 | 0.3220 |
| 7 | GI (E1) | 200 | 125 | none | 10.12 | 125.0 | 177.88 | 0.3137 |
| 8 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 4.06 | 1200.0 | 99.74 | 0.1173 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | GI (E1) | 200 | 125 | none | 7.03 | 500.0 | 296.46 | 0.5229 |
| 2 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 3 | Guardian GI (GGI) | 400 | 100 | none | 8.25 | 400.0 | 143.61 | 0.2533 |
| 4 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 16.39 | 400.0 | 89.97 | 0.1587 |
| 5 | Grizzly Battle Tank (MTNK) | 700 | 300 | heavy | 11.38 | 300.0 | 83.45 | 0.0981 |
| 6 | IFV (FV) | 600 | 200 | light | 10.88 | 200.0 | 77.73 | 0.1371 |
| 7 | Robot Tank (ROBO) | 600 | 180 | heavy | 11.38 | 180.0 | 75.42 | 0.1023 |
| 8 | BlackHawk Transport (SHAD) | 1000 | 175 | light | 8.20 | 175.0 | 37.89 | 0.0668 |

## Soviet（16 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 2.25 | 500.0 | 335.41 | 0.5916 |
| 2 | Shock Trooper (SHK) | 500 | 130 | plate | 12.50 | 866.7 | 208.17 | 0.3671 |
| 3 | Desolater (DESO) | 600 | 150 | plate | 3.75 | 1000.0 | 102.06 | 0.1800 |
| 4 | Rhino Heavy Tank (HTNK) | 900 | 400 | heavy | 20.77 | 400.0 | 101.27 | 0.1374 |
| 5 | Terror Drone (DRON) | 500 | 100 | special_1 | 12.50 | 166.7 | 91.29 | 0.1610 |
| 6 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 7 | Tesla Tank (TTNK) | 1200 | 300 | heavy | 27.00 | 300.0 | 75.00 | 0.1102 |
| 8 | Flak Track (HTK) | 500 | 180 | heavy | 1.50 | 180.0 | 32.86 | 0.0580 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 2.25 | 500.0 | 335.41 | 0.5916 |
| 2 | Shock Trooper (SHK) | 500 | 130 | plate | 12.50 | 866.7 | 208.17 | 0.3671 |
| 3 | Desolater (DESO) | 600 | 150 | plate | 5.62 | 1000.0 | 125.00 | 0.2205 |
| 4 | Rhino Heavy Tank (HTNK) | 900 | 400 | heavy | 20.77 | 400.0 | 101.27 | 0.1374 |
| 5 | Terror Drone (DRON) | 500 | 100 | special_1 | 12.50 | 166.7 | 91.29 | 0.1610 |
| 6 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 7 | Tesla Tank (TTNK) | 1200 | 300 | heavy | 27.00 | 300.0 | 75.00 | 0.1102 |
| 8 | Flak Track (HTK) | 500 | 180 | heavy | 1.50 | 180.0 | 32.86 | 0.0580 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 8.10 | 156.2 | 355.76 | 0.6274 |
| 2 | Flak Track (HTK) | 500 | 180 | heavy | 20.62 | 720.0 | 243.72 | 0.4298 |
| 3 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 4 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 5 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Flak Trooper (FLAKT) | 300 | 100 | none | 20.62 | 100.0 | 151.38 | 0.2670 |
| 8 | Tesla Tank (TTNK) | 1200 | 300 | heavy | 27.00 | 1200.0 | 150.00 | 0.2205 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 5.62 | 500.0 | 530.33 | 0.9353 |
| 2 | Flak Trooper (FLAKT) | 300 | 100 | none | 6.75 | 400.0 | 173.21 | 0.3055 |
| 3 | Shock Trooper (SHK) | 500 | 130 | plate | 8.44 | 866.7 | 171.03 | 0.3016 |
| 4 | Desolater (DESO) | 600 | 150 | plate | 3.75 | 1000.0 | 102.06 | 0.1800 |
| 5 | Rhino Heavy Tank (HTNK) | 900 | 400 | heavy | 14.54 | 400.0 | 84.73 | 0.1150 |
| 6 | Flak Track (HTK) | 500 | 180 | heavy | 6.75 | 180.0 | 69.71 | 0.1230 |
| 7 | Terror Drone (DRON) | 500 | 100 | special_1 | 6.25 | 166.7 | 64.55 | 0.1138 |
| 8 | Tesla Tank (TTNK) | 1200 | 300 | heavy | 18.23 | 300.0 | 61.62 | 0.0906 |

## Yuri（14 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 6.25 | 400.0 | 250.00 | 0.4409 |
| 2 | Gattling Tank (YTNK) | 600 | 210 | light | 18.75 | 210.0 | 104.58 | 0.1844 |
| 3 | Lasher Light Tank (LTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 4 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 5 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 6 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 7 | Yuri Engineer (YENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Chrono Commando (CCOMAND) | 2000 | 100 | none | 1.88 | 400.0 | 13.69 | 0.0242 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 6.25 | 400.0 | 250.00 | 0.4409 |
| 2 | Gattling Tank (YTNK) | 600 | 210 | light | 18.75 | 210.0 | 104.58 | 0.1844 |
| 3 | Lasher Light Tank (LTNK) | 700 | 300 | heavy | 16.25 | 300.0 | 99.74 | 0.1173 |
| 4 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 5 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 6 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 7 | Yuri Engineer (YENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Chrono Commando (CCOMAND) | 2000 | 100 | none | 1.88 | 400.0 | 13.69 | 0.0242 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Gattling Tank (YTNK) | 600 | 210 | light | 46.88 | 840.0 | 330.72 | 0.5833 |
| 2 | Yuri Initiate (INIT) | 200 | 100 | none | 22.50 | 100.0 | 237.17 | 0.4183 |
| 3 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 4 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 5 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Yuri Brute (BRUTE) | 500 | 200 | plate | 25.00 | 250.0 | 158.11 | 0.2789 |
| 8 | Flak Trooper (FLAKT) | 300 | 100 | none | 20.62 | 100.0 | 151.38 | 0.2670 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 15.62 | 400.0 | 395.28 | 0.6972 |
| 2 | Flak Trooper (FLAKT) | 300 | 100 | none | 6.75 | 400.0 | 173.21 | 0.3055 |
| 3 | Yuri Brute (BRUTE) | 500 | 200 | plate | 3.75 | 1333.3 | 141.42 | 0.2494 |
| 4 | Gattling Tank (YTNK) | 600 | 210 | light | 31.64 | 210.0 | 135.86 | 0.2396 |
| 5 | Lasher Light Tank (LTNK) | 700 | 300 | heavy | 11.38 | 300.0 | 83.45 | 0.0981 |
| 6 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 7 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Yuri Engineer (YENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |



### 3.3 naval 各阵营 Top8


# 成本效能排行 — naval 模式

## Allied（23 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 2 | Guardian GI (GGI) | 400 | 100 | none | 15.00 | 400.0 | 193.65 | 0.3415 |
| 3 | GI (E1) | 200 | 125 | none | 2.81 | 500.0 | 187.50 | 0.3307 |
| 4 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 32.14 | 400.0 | 125.99 | 0.2222 |
| 5 | Dolphin (DLPH) | 500 | 200 | light | 15.00 | 200.0 | 109.54 | 0.1932 |
| 6 | Robot Tank (ROBO) | 600 | 180 | heavy | 16.25 | 180.0 | 90.14 | 0.1223 |
| 7 | Destroyer (DEST) | 1000 | 600 | heavy | 4.91 | 600.0 | 54.27 | 0.0957 |
| 8 | IFV (FV) | 600 | 200 | light | 5.25 | 200.0 | 54.01 | 0.0952 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 2 | GI (E1) | 200 | 125 | none | 2.81 | 500.0 | 187.50 | 0.3307 |
| 3 | Guardian GI (GGI) | 400 | 100 | none | 7.50 | 400.0 | 136.93 | 0.2415 |
| 4 | Dolphin (DLPH) | 500 | 200 | light | 15.00 | 200.0 | 109.54 | 0.1932 |
| 5 | Robot Tank (ROBO) | 600 | 180 | heavy | 16.25 | 180.0 | 90.14 | 0.1223 |
| 6 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 12.86 | 400.0 | 79.68 | 0.1405 |
| 7 | IFV (FV) | 600 | 200 | light | 10.50 | 200.0 | 76.38 | 0.1347 |
| 8 | Destroyer (DEST) | 1000 | 600 | heavy | 4.91 | 600.0 | 54.27 | 0.0957 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 800.0 | 408.25 | 0.7200 |
| 2 | Dolphin (DLPH) | 500 | 200 | light | 18.75 | 800.0 | 244.95 | 0.4320 |
| 3 | SEAL (GHOST) | 1000 | 125 | flak | 281.25 | 156.2 | 209.63 | 0.3697 |
| 4 | Tanya (TANY) | 1500 | 200 | flak | 375.00 | 250.0 | 204.12 | 0.3600 |
| 5 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 8 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | GI (E1) | 200 | 125 | none | 7.03 | 500.0 | 296.46 | 0.5229 |
| 2 | Black Eagle (BEAG) | 1200 | 200 | light | 300.00 | 200.0 | 204.12 | 0.3600 |
| 3 | Guardian GI (GGI) | 400 | 100 | none | 8.25 | 400.0 | 143.61 | 0.2533 |
| 4 | Dolphin (DLPH) | 500 | 200 | light | 18.75 | 200.0 | 122.47 | 0.2160 |
| 5 | Tank Destroyer (TNKD) | 900 | 400 | heavy | 16.39 | 400.0 | 89.97 | 0.1587 |
| 6 | IFV (FV) | 600 | 200 | light | 10.88 | 200.0 | 77.73 | 0.1371 |
| 7 | Robot Tank (ROBO) | 600 | 180 | heavy | 11.38 | 180.0 | 75.42 | 0.1023 |
| 8 | Destroyer (DEST) | 1000 | 600 | heavy | 8.18 | 600.0 | 70.06 | 0.1236 |

## Soviet（20 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 2.25 | 500.0 | 335.41 | 0.5916 |
| 2 | Shock Trooper (SHK) | 500 | 130 | plate | 12.50 | 866.7 | 208.17 | 0.3671 |
| 3 | Desolater (DESO) | 600 | 150 | plate | 3.75 | 1000.0 | 102.06 | 0.1800 |
| 4 | Dreadnought (DRED) | 2000 | 800 | heavy | 45.00 | 800.0 | 94.87 | 0.1673 |
| 5 | Boris (BORIS) | 1500 | 200 | flak | 24.38 | 800.0 | 93.09 | 0.1642 |
| 6 | Terror Drone (DRON) | 500 | 100 | special_1 | 12.50 | 166.7 | 91.29 | 0.1610 |
| 7 | Typhoon Attack Sub (SUB) | 1000 | 600 | heavy | 12.50 | 600.0 | 86.60 | 0.1527 |
| 8 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 2.25 | 500.0 | 335.41 | 0.5916 |
| 2 | Shock Trooper (SHK) | 500 | 130 | plate | 12.50 | 866.7 | 208.17 | 0.3671 |
| 3 | Desolater (DESO) | 600 | 150 | plate | 5.62 | 1000.0 | 125.00 | 0.2205 |
| 4 | Dreadnought (DRED) | 2000 | 800 | heavy | 45.00 | 800.0 | 94.87 | 0.1673 |
| 5 | Boris (BORIS) | 1500 | 200 | flak | 24.38 | 800.0 | 93.09 | 0.1642 |
| 6 | Terror Drone (DRON) | 500 | 100 | special_1 | 12.50 | 166.7 | 91.29 | 0.1610 |
| 7 | Typhoon Attack Sub (SUB) | 1000 | 600 | heavy | 12.50 | 600.0 | 86.60 | 0.1527 |
| 8 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Dreadnought (DRED) | 2000 | 800 | heavy | 162.00 | 3200.0 | 360.00 | 0.6349 |
| 2 | Conscript (E2) | 100 | 125 | flak | 8.10 | 156.2 | 355.76 | 0.6274 |
| 3 | Sea Scorpion (HYD) | 600 | 400 | heavy | 20.62 | 1600.0 | 302.77 | 0.5340 |
| 4 | Flak Track (HTK) | 500 | 180 | heavy | 20.62 | 720.0 | 243.72 | 0.4298 |
| 5 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 8 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Conscript (E2) | 100 | 125 | flak | 5.62 | 500.0 | 530.33 | 0.9353 |
| 2 | Flak Trooper (FLAKT) | 300 | 100 | none | 6.75 | 400.0 | 173.21 | 0.3055 |
| 3 | Shock Trooper (SHK) | 500 | 130 | plate | 8.44 | 866.7 | 171.03 | 0.3016 |
| 4 | Dreadnought (DRED) | 2000 | 800 | heavy | 112.50 | 800.0 | 150.00 | 0.2646 |
| 5 | Desolater (DESO) | 600 | 150 | plate | 3.75 | 1000.0 | 102.06 | 0.1800 |
| 6 | Sea Scorpion (HYD) | 600 | 400 | heavy | 6.75 | 400.0 | 86.60 | 0.1527 |
| 7 | Typhoon Attack Sub (SUB) | 1000 | 600 | heavy | 8.75 | 600.0 | 72.46 | 0.1278 |
| 8 | Flak Track (HTK) | 500 | 180 | heavy | 6.75 | 180.0 | 69.71 | 0.1230 |

## Yuri（15 个可建造战斗单位）

### 对重装甲(heavy) Top 8（按 √(EHP_AP×DPS_HEAVY) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_heavy | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 6.25 | 400.0 | 250.00 | 0.4409 |
| 2 | Gattling Tank (YTNK) | 600 | 210 | light | 18.75 | 210.0 | 104.58 | 0.1844 |
| 3 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 4 | Yuri Boomer (BSUB) | 2000 | 1200 | heavy | 15.00 | 1200.0 | 67.08 | 0.1183 |
| 5 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 6 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 7 | Yuri Engineer (YENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Chrono Commando (CCOMAND) | 2000 | 100 | none | 1.88 | 400.0 | 13.69 | 0.0242 |

### 对轻装甲(light) Top 8（按 √(EHP_AP×DPS_LIGHT) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_light | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 6.25 | 400.0 | 250.00 | 0.4409 |
| 2 | Gattling Tank (YTNK) | 600 | 210 | light | 18.75 | 210.0 | 104.58 | 0.1844 |
| 3 | Flak Trooper (FLAKT) | 300 | 100 | none | 1.50 | 400.0 | 81.65 | 0.1440 |
| 4 | Yuri Boomer (BSUB) | 2000 | 1200 | heavy | 15.00 | 1200.0 | 67.08 | 0.1183 |
| 5 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 6 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 7 | Yuri Engineer (YENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Chrono Commando (CCOMAND) | 2000 | 100 | none | 1.88 | 400.0 | 13.69 | 0.0242 |

### 对步兵(none/flak) Top 8（按 √(EHP_SA×DPS_INF) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_inf | ehp_sa | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Gattling Tank (YTNK) | 600 | 210 | light | 46.88 | 840.0 | 330.72 | 0.5833 |
| 2 | Yuri Initiate (INIT) | 200 | 100 | none | 22.50 | 100.0 | 237.17 | 0.4183 |
| 3 | Attack Dog (DOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 4 | Allied Attack Dog (ADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 5 | Attack Dog (Yuri version) (YDOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 6 | Allied Attack Dog (Yuri version) (YADOG) | 200 | 100 | none | 15.00 | 100.0 | 193.65 | 0.3415 |
| 7 | Yuri Brute (BRUTE) | 500 | 200 | plate | 25.00 | 250.0 | 158.11 | 0.2789 |
| 8 | Flak Trooper (FLAKT) | 300 | 100 | none | 20.62 | 100.0 | 151.38 | 0.2670 |

### 对建筑(wood/steel) Top 8（按 √(EHP_AP×DPS_BLDG) / 1000cr）

| # | 单位 | 成本 | HP | 装甲 | dps_bldg | ehp_ap | 指数/1000cr | 生产时间效能(指数/帧) |
|---:|---|---:|---:|---|---:|---:|---:|---:|
| 1 | Yuri Initiate (INIT) | 200 | 100 | none | 15.62 | 400.0 | 395.28 | 0.6972 |
| 2 | Flak Trooper (FLAKT) | 300 | 100 | none | 6.75 | 400.0 | 173.21 | 0.3055 |
| 3 | Yuri Brute (BRUTE) | 500 | 200 | plate | 3.75 | 1333.3 | 141.42 | 0.2494 |
| 4 | Gattling Tank (YTNK) | 600 | 210 | light | 31.64 | 210.0 | 135.86 | 0.2396 |
| 5 | Yuri Boomer (BSUB) | 2000 | 1200 | heavy | 10.50 | 1200.0 | 56.12 | 0.0990 |
| 6 | Engineer (ENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 7 | Soviet Engineer (SENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |
| 8 | Yuri Engineer (YENGINEER) | 500 | 75 | none | 0.75 | 300.0 | 30.00 | 0.0529 |



> 读表提示：指数/1000cr 会奖励低价单位（如 100cr 的 Conscript 因 `EHP_AP=500`（flak 甲对 AP 仅 25%）且成本极低而居首），并不代表实战单体强度；它衡量“每 1000cr 的平方律战力密度”。防空/海军/空军定位差异见后文。

## 4. 防御建筑成本效能与拆除时间

公式同上（建筑 steel 甲；对空 DPS 取对 light 甲；`EHP_AP = HP/0.65`，`EHP_HE = HP/0.75`）。拆除时间参考 **Grizzly（MTNK）**：105mm AP 对 steel 0.65，DPS = 65×0.65/60×15 = 10.5625；`3 Grizzly=2100cr`、`7 Grizzly=4900cr`；“10秒拆除需Grizzly金额” = `EHP_AP / (10×10.5625) × 700`。


| 建筑 | 成本 | 电力 | HP(steel) | EHP_AP | 对重甲DPS | 对步兵DPS | 对建筑DPS(木/钢) | 对空DPS | 指数/1000cr(重甲) | 指数/1000cr(对空) | 3 Grizzly(2100cr)拆除秒 | 7 Grizzly(4900cr)拆除秒 | 10秒拆除需Grizzly金额 | battle/meat/naval/mw |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| Allied Pill Box (GAPILL) | 500 | 0 | 400 | 615.4 | 7.21 | 25.96 | 14.42/21.63 | 0.00 | 133.2 | 0.0 | 19.4 | 8.3 | 4078 | yes/yes/yes/yes |
| Soviet Sentry Gun (NALASR) | 500 | 0 | 400 | 615.4 | 7.21 | 25.96 | 14.42/21.63 | 0.00 | 133.2 | 0.0 | 19.4 | 8.3 | 4078 | yes/yes/yes/yes |
| Soviet Flak Cannon (NAFLAK) | 1000 | -50 | 900 | 1384.6 | 6.00 | 34.50 | 30.00/0.00 | 30.00 | 91.1 | 203.8 | 43.7 | 18.7 | 9176 | yes/yes/yes/yes |
| Allied Patriot Missile (NASAM) | 1000 | -50 | 900 | 1384.6 | 0.00 | 0.00 | 0.00/0.00 | 20.45 | 0.0 | 168.3 | 43.7 | 18.7 | 9176 | yes/yes/yes/yes |
| Soviet Tesla Coil (TESLA) | 1500 | -75 | 600 | 923.1 | 37.50 | 37.50 | 31.88/18.75 | 0.00 | 124.0 | 0.0 | 29.1 | 12.5 | 6117 | yes/no/yes/yes |
| Allied Prism Cannon (ATESLA) | 1500 | -75 | 600 | 923.1 | 40.00 | 60.00 | 40.00/20.00 | 0.00 | 128.1 | 0.0 | 29.1 | 12.5 | 6117 | yes/no/yes/yes |
| Yuri Gattling Cannon (YAGGUN) | 1000 | -50 | 810 | 1246.2 | 18.75 | 46.88 | 28.12/35.16 | 67.50 | 152.9 | 290.0 | 39.3 | 16.9 | 8259 | yes/yes/yes/yes |
| Allied Grand Cannon (GTGCAN) | 2000 | -100 | 900 | 1384.6 | 18.75 | 18.75 | 18.75/9.38 | 0.00 | 80.6 | 0.0 | 43.7 | 18.7 | 9176 | yes/yes/yes/yes |
| Soviet Battle Bunker + 5 Conscripts (NABNKR) | 1000 | 0 | 600 | 923.1 | 11.25 | 40.50 | 22.50/33.75 | 0.00 | 101.9 | 0.0 | 29.1 | 12.5 | 6117 | yes/yes/yes/yes |
| Yuri Tank Bunker + 1 Lasher (NATBNK) | 1100 | 0 | 1000 | 1538.5 | 16.25 | 4.06 | 12.19/10.56 | 0.00 | 143.7 | 0.0 | 48.6 | 20.8 | 10196 | yes/yes/yes/yes |


驻军变体（独立计算；`defense_garr.txt`）：

```

NABNKR+5 GI cost=1500 ehp=923.1 dps_h=14.06 dps_i=50.62 wood/steel=28.12/42.19 idx_h1000=75.96
NABNKR+5 Conscript cost=1000 ehp=923.1 dps_h=11.25 dps_i=40.5 wood/steel=22.5/33.75 idx_h1000=101.9
NABNKR+5 ShockTrooper cost=3000 ehp=923.1 dps_h=62.5 dps_i=62.5 wood/steel=53.12/31.25 idx_h1000=80.06
NATBNK+1 Lasher cost=1100 ehp=1538.5 dps_h=16.25 dps_i=4.06 wood/steel=12.19/10.56 idx_h1000=143.74
NATBNK+1 Rhino cost=1300 ehp=1538.5 dps_h=20.77 dps_i=5.19 wood/steel=15.58/13.5 idx_h1000=137.5
defense done

```

要点：
- 对地性价比最高是 Sentry/Pillbox（500cr，对步兵 25.96 DPS，指数 133.2/1000cr）；对空最高是 Yuri Gattling Cannon 三级（对空 67.5 DPS，指数 290/1000cr），其次 Flak Cannon（203.8）与 Patriot（168.3，但对地 0）。
- Tesla Coil（37.5 对重甲 DPS，指数 124.0）与 Prism Cannon（40.0，指数 128.1）单体更强但 1500cr，且 meat 禁用。Grand Cannon 射程 15、对建筑 18.75 但 2000cr/40.5s 建造，指数仅 80.6。
- 驻军：NABNKR+5 Conscript 总价 1000cr、对步兵 40.5 DPS、指数 101.9；NABNKR+5 GI 总价 1500cr、对步兵 50.6；NATBNK+1 Lasher 总价 1100cr、对重甲指数 143.7，但 1000HP steel 需 3 Grizzly 48.6s / 7 Grizzly 20.8s 才能拆掉。
- 3 Grizzly（2100cr）拆 Pillbox/Sentry 约 19.4s、拆 Flak/Patriot 约 43.7s、拆 Tesla/Prism 29.1s、拆 Grand Cannon 43.7s；10 秒强拆 Pillbox 约需 4078cr，拆 Flak/Patriot 约需 9176cr。

## 5. 连续时间 Lanchester 平方律（等预算 5000cr，含射程先手窗口）

模型：`dx/dt = -β y, dy/dt = -α x`，`α = raw_DPS_A / EHP_B`，`β = raw_DPS_B / EHP_A`（raw_DPS 不计 Verses，EHP 已含 Verses，避免重复计入）。先手窗口 `t0 = (R_long - R_short)/v`，`v=1 格/秒`，长射程方在窗口内免费输出，折算为对方单位损失后再用平方律解析解。等预算按 `5000/cost` 取小数单位数（连续近似）。


| 对局 | A数量 | B数量 | A DPS→B | B DPS→A | A EHP | B EHP | 射程A/B | 先手窗口 | 胜者 | 时间(s) | A剩余% | B剩余% |
|---|---:|---:|---:|---:|---:|---:|---|---|---|---:|---:|---:|
| Grizzly vs Rhino | 7.14 | 5.56 | 16.25 | 20.77 | 300 | 400 | 5.0/5.8 | B先手 0.75s (杀 0.29 A) | Rhino Heavy Tank | 33.6 | 0.0 | 32.7 |
| Rhino vs Tesla Tank | 5.56 | 4.17 | 20.77 | 27.00 | 400 | 300 | 5.8/4.0 | A先手 1.75s (杀 0.67 B) | Rhino Heavy Tank | 10.6 | 78.4 | 0.0 |
| Grizzly vs Tank Destroyer | 7.14 | 5.56 | 16.25 | 32.14 | 300 | 400 | 5.0/5.0 | none | Tank Destroyer | 16.3 | 0.0 | 61.1 |
| IFV vs Rhino | 8.33 | 5.56 | 5.25 | 20.77 | 200 | 1.14e+03 | 6.0/5.8 | A先手 0.25s (杀 0.03 B) | Rhino Heavy Tank | 16.2 | 0.0 | 84.0 |
| Gattling Tank vs Grizzly | 8.33 | 7.14 | 18.75 | 16.25 | 210 | 750 | 6.0/5.0 | A先手 1.00s (杀 0.52 B) | Gattling Tank(stage3) | 20.1 | 46.7 | 0.0 |
| Lasher vs Grizzly | 7.14 | 7.14 | 16.25 | 16.25 | 300 | 300 | 5.0/5.0 | none | mutual | Inf | 0.0 | 0.0 |
| GI vs Conscript | 25.00 | 50.00 | 9.00 | 9.00 | 125 | 156 | 4.0/4.0 | none | Conscript | 7.6 | 0.0 | 86.6 |
| GI deployed vs Rhino | 25.00 | 5.56 | 10.00 | 5.19 | 500 | 1e+03 | 5.0/5.8 | B先手 0.75s (杀 0.17 A) | GI deployed | 9.2 | 95.1 | 0.0 |
| Apocalypse vs Rhino | 2.86 | 5.56 | 37.50 | 20.77 | 800 | 400 | 5.8/5.8 | none | Rhino Heavy Tank | 45.3 | 0.0 | 21.2 |
| Battle Fortress vs Apocalypse | 2.50 | 2.86 | 4.50 | 37.50 | 600 | 4e+03 | 5.5/5.8 | B先手 0.25s (杀 0.04 A) | Apocalypse | 14.1 | 0.0 | 96.6 |
| Battle Fortress+5GI vs Apocalypse | 1.67 | 2.86 | 64.50 | 37.50 | 600 | 4e+03 | 7.0/5.8 | A先手 1.25s (杀 0.09 B) | Apocalypse | 10.6 | 0.0 | 83.9 |
| Tesla Tank vs Mirage | 4.17 | 5.00 | 27.00 | 21.43 | 300 | 200 | 4.0/7.0 | B先手 3.00s (杀 1.07 A) | Mirage Tank | 12.8 | 0.0 | 52.5 |
| Destroyer(ASW) vs Typhoon Sub | 5.00 | 5.00 | 5.00 | 12.50 | 600 | 600 | 8.0/7.0 | A先手 1.00s (杀 0.04 B) | Typhoon Attack Sub | 57.3 | 0.0 | 76.4 |
| Sea Scorpion vs Destroyer | 8.33 | 5.00 | 1.50 | 4.91 | 667 | 6e+03 | 5.0/8.0 | B先手 3.00s (杀 0.18 A) | Destroyer | 169.9 | 0.0 | 67.7 |
| Aegis vs Dreadnought | 4.17 | 2.50 | 0.00 | 144.00 | 1e+03 | 800 | 12.0/25.0 | B先手 13.00s (杀 5.85 A) | Dreadnought | 0.0 | 0.0 | 100.0 |
| Boomer vs Destroyer | 2.50 | 5.00 | 15.00 | 4.91 | 2e+03 | 600 | 7.0/8.0 | B先手 1.00s (杀 0.02 A) | Yuri Boomer | 113.1 | 57.4 | 0.0 |
| Dolphin vs Typhoon Sub | 10.00 | 5.00 | 15.00 | 12.50 | 200 | 750 | 6.0/7.0 | B先手 1.00s (杀 0.31 A) | Dolphin(eff 15tick) | 29.0 | 56.0 | 0.0 |


关键预测：
- 同价重坦对拼：Rhino 胜 Grizzly（剩余 32.7%）；Rhino 胜 Tesla Tank（78.4%，射程 5.75 vs 4 先手 1.75s）；Tank Destroyer 胜 Grizzly（61.1%）。
- 步兵：Conscript 以半价同 DPS 碾压 GI（剩余 86.6%）；部署 GI（Para，SSA）因 AP 对 none 仅 25% 而极耐打，胜 Rhino（剩余 95.1%，射程 5 先手 0.75s）。
- 装甲：Gattling Tank 三级稳态在平方律下胜 Grizzly（剩余 46.7%）；但注意其需 600 帧预热且真实离散战更差（§6）。Apocalypse 对 Rhino 在连续平方律下略负（Rhino 剩 21.2%），因 2.86 辆 Apoc 总 DPS 107 vs 5.56 辆 Rhino 115；离散首轮齐射会反转（§6）。
- 海军：Typhoon 胜 Destroyer（ASW 仅 5 DPS，剩余 76.4%）；Destroyer 胜 Sea Scorpion（剩余 67.7%，射程 8 vs 5）；Boomer 胜 Destroyer（57.4%）；Dolphin 胜 Typhoon（剩余 56.0%，依赖声波 15 帧命中假设）；Aegis 对 Dreadnought 无对海伤害且射程 12 vs 25，被先手 13s 全灭。

## 6. 离散时间随机对决（2000 次蒙特卡洛/组）

规则：每步 15 帧；单位按 ROF 在步内计算应发射弹数（首轮 t=0 全部就绪）；双方同一 15 帧步内**同时**结算伤害池；每发随机选存活敌方目标，超杀伤害溢出到随机下一目标；射程差以 `(R1-R2)×15` 帧延迟对方开火；预算取 `lcm(costA,costB)` 最接近 5000 的整数倍（保证双方花费严格相等、单位数为整数）；上限 600s。剩余价值比例 = 剩余 HP / 初始总 HP。


| 对局 | 可用模式 | 预算 | A/B数量 | 胜率A | 胜率B | 平局 | A剩余% | B剩余% | 平均结束(s) |
|---|---|---:|---|---:|---:|---:|---:|---:|---:|
| Grizzly vs Rhino | battle/meat/naval/mw | 6300 | 9/7 | 3.6% | 96.4% | 0.0% | 0.3% | 21.9% | 25.3 |
| Rhino vs Tesla Tank | battle/meat/mw | 3600 | 4/3 | 100.0% | 0.0% | 0.0% | 74.7% | 0.0% | 9.0 |
| Grizzly vs Tank Destroyer | battle/meat/mw | 6300 | 9/7 | 0.0% | 100.0% | 0.0% | 0.0% | 58.2% | 10.0 |
| IFV vs Rhino | battle/meat/mw | 5400 | 9/6 | 0.0% | 100.0% | 0.0% | 0.0% | 83.0% | 14.0 |
| Gattling Tank(stage3) vs Grizzly | battle/meat/mw | 4200 | 7/6 | 13.6% | 85.5% | 1.0% | 1.3% | 15.4% | 19.1 |
| GI vs Conscript | battle/meat/naval/mw | 5000 | 25/50 | 0.0% | 100.0% | 0.0% | 0.0% | 85.0% | 7.0 |
| GI deployed vs Rhino | battle/meat/mw | 5400 | 27/6 | 100.0% | 0.0% | 0.0% | 90.9% | 0.0% | 10.0 |
| Flak Track vs GI | battle/meat/naval/mw | 5000 | 10/25 | 100.0% | 0.0% | 0.0% | 75.2% | 0.0% | 14.0 |
| Terror Drone vs Rhino | battle/meat/mw | 4500 | 9/5 | 0.0% | 100.0% | 0.0% | 0.0% | 67.1% | 14.0 |
| Robot Tank vs Rhino | battle/meat/mw | 5400 | 9/6 | 0.0% | 100.0% | 0.0% | 0.0% | 44.8% | 14.0 |
| Tesla Tank vs Tank Destroyer | battle/meat/mw | 3600 | 3/4 | 0.0% | 100.0% | 0.0% | 0.0% | 91.6% | 5.0 |
| Apocalypse vs Rhino | battle/mw | 31500 | 18/35 | 100.0% | 0.0% | 0.0% | 20.0% | 0.0% | 35.9 |
| Destroyer(ASW) vs Typhoon | battle/meat/naval/mw | 5000 | 5/5 | 0.0% | 100.0% | 0.0% | 0.0% | 66.7% | 43.4 |
| Sea Scorpion vs Destroyer | battle/meat/naval/mw | 6000 | 10/6 | 0.0% | 100.0% | 0.0% | 0.0% | 63.9% | 133.0 |
| Aegis vs Dreadnought | battle/meat/naval/mw | 6000 | 5/3 | 0.0% | 100.0% | 0.0% | 0.0% | 100.0% | 7.0 |
| Boomer vs Destroyer | battle/meat/naval/mw | 6000 | 3/6 | 100.0% | 0.0% | 0.0% | 53.0% | 0.0% | 74.4 |
| Dolphin vs Typhoon | battle/meat/naval/mw | 5000 | 10/5 | 92.2% | 7.8% | 0.0% | 19.5% | 0.6% | 37.0 |


结果解读与 Lanchester 对照：
- 方向一致：Rhino>Grizzly（MC 96.4% 胜，平均剩 21.9%；连续 32.7%）、Rhino>Tesla（100%，74.7% vs 78.4%）、TNKD>Grizzly（100%，58.2% vs 61.1%）、Conscript>GI（100%，85.0% vs 86.6%）、部署 GI>Rhino（100%，90.9% vs 95.1%）、Destroyer>HYD（100%，63.9% vs 67.7%）、Dolphin>Typhoon（92.2% 胜，平均剩 19.5% vs 连续 56.0%）、Boomer>Destroyer（100%，53.0% vs 57.4%）。MC 的剩余比例通常低于连续解（随机分配目标降低集火效率，且离散超杀）。
- 离散/首轮效应导致分歧：
  - Apocalypse vs Rhino：连续平方律预测 Rhino 剩 21.2%，MC 却 Apocalypse 100% 胜（平均剩 20.0%）。原因：Apocalypse `120mmx` 为 Burst=2、200 伤害/80 帧，首轮 18 辆齐射 3600 伤害直接击杀 9 辆 Rhino（35 辆中 26%），而 Rhino 首轮 35×90=3150 仅杀 3.94 辆 Apoc（17%）；150 帧后节奏差被放大，说明平方律对“高单发/高爆发”单位会低估。
  - Gattling Tank 三级 vs Grizzly：连续预测 Gattling 胜剩 46.7%，MC 中 Grizzly 85.5% 胜（Gattling 仅 13.6%）。原因是 Grizzly 首轮 65×6=390 立即击杀 1.8 辆 210HP 的 Gattling，而 Gattling 首轮 7×20=140 不足以击杀 300HP Grizzly；且真实 Gattling 需 600 帧预热，MC 已给三级稳态仍败，实战更偏 Grizzly。
  - Grizzly vs Rhino：连续 B 全胜，MC Rhino 96.4% 胜，3.6% 随机翻盘（小样本/目标分配波动）。
- 特殊能力未建模：Terror Drone 的寄生瘫痪（MC 仅按 D=50/60f Parasite 伤害，故 Rhino 100% 胜，剩余 67.1%）、蜘蛛/磁暴/心控/超时空/自爆/碾压/掩体等；相关对局需结合机制修正。

## 7. 超级武器（battle/mw 可用；meat/naval 将 SW 建筑 TechLevel 置 11）

规则核实：
- `[General] AtomDamage=1000`；`NukePayload Damage=600, RadLevel=500`；`[NUKE] CellSpread=10, PercentAtMax=0.02, Verses=100/100/100/200/100/100/60/100`；`NukeSpecial RechargeTime=10`（10 分钟=600s）；`[Radiation] RadApplicationDelay=16, RadLevelMax=500, RadLevelFactor=0.2, RadDurationMultiple=1`；注释“核弹布置约 2000 单位辐射”。按恒定 RadLevel=500 估算：每 16 帧结算 100 名义伤害，持续 500 帧约 31 次 → 对 none/flak 3100、plate3100、wood1550、light310、heavy310、steel0（上界，忽略衰减与辐射叠加）。
- `LightningDamage=250`、`LightningStormDuration=180` 帧（12s）、`LightningHitDelay=10`（直击 18 次=4500）、`LightningScatterDelay=5`（36 个散射弹）、`LightningCellSpread=10`、`LightningWarhead=IonWH`（对 wood/steel/concrete 100%）。
- `IronCurtainDuration=750` 帧（50s）；Chrono Sphere 传送；Psychic Dominator 心控；Genetic Mutator 步兵变异（`MutateExplosion=yes`, CellSpread=5）；Paradrop：`AmerParaDropInf=E1/8`、Ally 6×E1、Sov 9×E2、Yuri 6×INIT（rulesmd 中无“Tank Paratroopers”条目；仅有步兵空降）。`NATECH/GATECH/YATECH` 附带 `ForceShieldSpecial`（5min，500 帧护盾），但 meat/naval 因实验室/超武全禁不可用；另有 `SpyPlaneSpecial`（雷达）等支援技能。
- 模式可用性：battle/mw 全部可用；meat/naval 的 `NAMISL/GAWEAT/NAIRON/GACSPH/YAPPET/YAGNTC` 均 TechLevel=11。注意：`AMRADR`（美国空降）在覆盖文件中未被禁且 TechLevel=3，严格按文件在 meat/naval 仍可建（与“全禁”口径冲突，已标注）；如按赛制精神禁用空降，可将其视为禁用。


## 超级武器参数与首次就绪（battle/mw；meat/naval 将 SW 建筑 TechLevel 设为 11）

| SW建筑 | 特殊武器 | 阵营 | 成本 | 电力 | 充能(min) | 充能(s) | SW建筑建造(s) | 首次可用(s) | 效果摘要 |
|---|---|---|---:|---:|---:|---:|---:|---:|---|
| Soviet Nuclear Missile Silo (NAMISL) | NukeSpecial | Soviet | 5000 | -200 | 10.0 | 600 | 189.0 | 789.0 | Nuke: 1000 atom dmg / 600 payload, R=10, rad 500 |
| Allied Weather Controller (GAWEAT) | LightningStormSpecial | Allied | 5000 | -200 | 10.0 | 600 | 189.0 | 789.0 | Lightning: 250/hit x18 direct + 36 scatter bolts, 12s |
| Soviet Iron Curtain Device (NAIRON) | IronCurtainSpecial | Soviet | 2500 | -200 | 5.0 | 300 | 94.5 | 394.5 | Iron Curtain: invulnerable 750 frames (50s) |
| Allied Chrono Sphere (GACSPH) | ChronoSphereSpecial | Allied | 2500 | -200 | 7.0 | 420 | 94.5 | 514.5 | Chrono Sphere: teleport force |
| Yuri Puppet Master (YAPPET) | PsychicDominatorSpecial | Yuri | 5000 | -200 | 10.0 | 600 | 189.0 | 789.0 | Psychic Dominator: mind-control area |
| Yuri Genetic Mutator Device (YAGNTC) | GeneticConverterSpecial | Yuri | 2500 | -200 | 5.0 | 300 | 94.5 | 394.5 | Genetic Mutator: infantry -> Brute / kills |
| Allied American Airforce Command Headquarters (AMRADR) | AmericanParaDropSpecial | Allied(America) | 1000 | -50 | 4.0 | 240 | 37.8 | 277.8 | Paradrop 8 GI (Ally 6 E1, Sov 9 E2, Yuri 6 INIT) |

### 串行建造链时间线（从已部署基地车开始，含电力/矿场/兵营/战工/雷达/实验室；未计采矿等待）

| 超级武器 | 建造链 | 链总成本 | 链建造时间(s) | SW建筑时间(s) | 充能(s) | 首次可用(s) |
|---|---|---:|---:|---:|---:|---:|
| Allied Weather (GAWEAT) | GAPOWR→GAREFN→GAPILE→GAWEAP→GAAIRC→GATECH→GAWEAT | 13300 | 502.7 | 189.0 | 600 | 1102.7 |
| Soviet Nuke (NAMISL) | NAPOWR→NAREFN→NAHAND→NAWEAP→NARADR→NATECH→NAMISL | 13100 | 495.2 | 189.0 | 600 | 1095.2 |
| Soviet IronCurtain (NAIRON) | NAPOWR→NAREFN→NAHAND→NAWEAP→NARADR→NATECH→NAIRON | 10600 | 400.7 | 94.5 | 300 | 700.7 |
| Allied Chrono (GACSPH) | GAPOWR→GAREFN→GAPILE→GAWEAP→GAAIRC→GATECH→GACSPH | 10800 | 408.2 | 94.5 | 420 | 828.2 |
| Yuri PsychicDominator (YAPPET) | YAPOWR→YAREFN→YABRCK→YAWEAP→YAPSYT→YATECH→YAPPET | 13350 | 514.6 | 189.0 | 600 | 1114.6 |
| Yuri Genetic (YAGNTC) | YAPOWR→YAREFN→YABRCK→YAWEAP→YAPSYT→YATECH→YAGNTC | 10850 | 420.1 | 94.5 | 300 | 720.1 |
| America Paradrop (AMRADR) | GAPOWR→GAREFN→GAAIRC→AMRADR | 4800 | 181.4 | 37.8 | 240 | 421.4 |

### 核弹径向期望伤害（AtomDamage=1000，线性衰减至 PercentAtMax=2%，不加辐射）

| 半径(格) | none | flak | plate | wood | light | heavy | steel | concrete |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.0 | 1000.0 | 1000.0 | 1000.0 | 2000.0 | 1000.0 | 1000.0 | 600.0 | 1000.0 |
| 2.0 | 804.0 | 804.0 | 804.0 | 1608.0 | 804.0 | 804.0 | 482.4 | 804.0 |
| 4.0 | 608.0 | 608.0 | 608.0 | 1216.0 | 608.0 | 608.0 | 364.8 | 608.0 |
| 6.0 | 412.0 | 412.0 | 412.0 | 824.0 | 412.0 | 412.0 | 247.2 | 412.0 |
| 8.0 | 216.0 | 216.0 | 216.0 | 432.0 | 216.0 | 216.0 | 129.6 | 216.0 |
| 10.0 | 20.0 | 20.0 | 20.0 | 40.0 | 20.0 | 20.0 | 12.0 | 20.0 |

### 核弹/闪电风暴对建筑群期望摧毁价值（10座建筑，每座 HP1000、价值1500cr，随机分布于半径 R 圆盘；核弹线性衰减 p=1；闪电直击18×250 + 36个散射弹，2×2格足迹）

| 场景 | 核弹钢甲 | 核弹木甲 | 核弹混凝土 | 核弹钢甲(px2) | 核弹钢甲(D0=600) | 核弹钢甲(R=5) | 闪电钢甲(R=10) | 闪电钢甲(R=5) | 闪电木甲(R=10) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 期望摧毁价值(cr) | 0 | 3887 | 0 | 0 | 0 | 0 | 1514 | 2682 | 1513 |
| 相对总价值15000cr | 0.0% | 25.9% | 0.0% | 0.0% | 0.0% | 0.0% | 10.1% | 17.9% | 10.1% |

### 补充集群场景（均10个单位/建筑，R=10格）

| 目标集群 | 总价值 | 核弹期望摧毁价值 | 核弹摧毁比例 | 闪电风暴期望摧毁价值 | 闪电摧毁比例 |
|---|---:|---:|---:|---:|---:|
| 10×Rhino(HP400 heavy, 900cr) | 9000 | 3373 | 37.5% | 1468 | 16.3% |
| 10×GI(HP125 none, 200cr) | 2000 | 1593 | 79.7% | - | - |
| 10×建筑(HP600 steel, 1000cr) | 10000 | 0 | 0.0% | - | - |
| 10×建筑(HP750 steel, 1500cr) | 15000 | - | - | 1635 | 10.9% |


### 7.1 超级武器经济性（按 10 座建筑/单位集群、R=10 格、每座 HP/价值见上）

- 直接成本：Nuke/Weather 5000cr、Iron/Chrono/Genetic 2500cr、Psychic Dominator 5000cr，且均 `Power=-200`（等价需 1 座 GAPOWR 800cr/200 电，或 2 座 NAPOWR 1200cr/300 电；故核弹/闪电实际投入约 5800cr）。
- 对 10×Rhino 集群（9000cr，R=10）：核弹期望摧毁 3373cr（37.5%），闪电 1468cr（16.3%）；对 10×GI（2000cr）核弹 1593cr（79.7%）。对 10 座 HP1000 建筑：wood 甲核弹 3887cr（25.9%）；steel HP1000 核弹单体中心伤害仅 600（<1000HP）故期望摧毁 0cr；HP600 steel 也因中心正好 600 不触发击杀记 0（临界；若 HP<600 或已有损伤则显著上升）；闪电对 HP1000 steel 集群期望 1514cr（10.1%），R=5 密集时 2682cr（17.9%）。
- 结论：核弹/闪电对**部队集群**的期望摧毁价值（3.4k–4.5k/次）接近建筑成本但需 10 分钟充能，单次使用经济性一般；真正价值在打掉高价值单位/关键建筑（或配合铁幕/超时空保存己方）。Iron Curtain（2500cr，50s 无敌）：保护 10 辆 Apocalypse（17500cr）即等价保值 17500cr，远高于成本，属最高性价比 SW；Chrono Sphere/Genetic 同理偏战术价值。
- 首次就绪时间线（串行 `buildframes` 链，从已部署基地车起，不含采矿等待）：Soviet Nuke 链 495.2s + SW 189.0s + 充能 600s = **1095.2s（18.25min）**；Allied Weather 502.7+189+600=**1102.7s**；Iron Curtain 400.7+94.5+300=**700.7s（11.68min）**；Chrono 408.2+94.5+420=**828.2s**；Yuri Psychic Dominator 514.6+189+600=**1114.6s**；Genetic 420.1+94.5+300=**720.1s**；America Paradrop 181.4+37.8+240=**421.4s（7.02min）**。SW 建筑单独完成时间：Nuke/Weather/Psychic 189.0s，Iron/Chrono/Genetic 94.5s，AMRADR 37.8s。

## 8. 各模式兵种梯队结论与验证预测

- **battle（全科技）**：性价比榜前列多为廉价步兵（Conscript/Initiate/Shock）与高爆发空军（Black Eagle）；反装甲单体效率最高为 Tank Destroyer（对重甲 32.14 DPS，但 UltraAP 对建筑仅 2%）；主战坦克中 Rhino 单挑压 Grizzly（96.4% MC 胜率），Grizzly 需靠机动/数量；Apocalypse 对 Rhino 在离散首轮爆发下占优（MC 100%），但连续模型略负，说明混编/先手重要。Aegis 对海 0 伤害，仅防空；Dreadnought 射程 25 可在 Aegis 射程外无伤清场。Battle Fortress 空载极弱（20mmRapid HARVWH 对重甲 20%，4.5 DPS），必须载 5 GI/步兵才有一战之力（但 3000cr 对 1750cr Apocalypse 仍亏，MC/连续均 Apocalypse 胜）。
- **meat（步坦+防空，无海军/无实验室/无超武；Tesla/Prism 禁，NASAM/NAFLAK 可造 TL10）**：顶级性价比仍是 Conscript/Initiate/Shock 步兵与 Black Eagle；坦克线 Rhino 最强（TNKD 反装甲强但打步兵/建筑差；TTNK 被 TNKD 完克，MC TNKD 100% 胜剩 91.6%）；YTNK 对步兵/空军强、对重坦需三级预热且 MC 负于 Grizzly；HTK 是高效反步兵/防空车（对 GI MC 100% 胜剩 75.2%）；ROBO 与 Grizzly 同 DPS 但少 40% HP，MC 负于 Rhino。注意 ROBO 依任务口径保留（严格前置 GAROBO 被禁应不可造）。
- **naval（海战+陆基可用，禁 APOC/MGTK/HTNK/MTNK/LTNK/V3 等）**：主力舰梯队为 Boomer（最全面，胜 Destroyer）、Dreadnought（射程 25，碾压 Aegis 等短手）、Typhoon（胜 Destroyer ASW 与 Dolphin 之外的舰）、Destroyer（反舰/反潜均衡但 ASW 仅 5 DPS 对 Typhoon 吃亏，胜 Sea Scorpion）、Dolphin（声波 15 帧模型下胜 Typhoon，但结果对声波命中帧数敏感）；Aegis 纯防空、Sea Scorpion 反步兵/防空而非反舰；陆基部队在 naval 仍可造，故 Black Eagle/Conscript/坦克在榜单仍强，但海战应优先海军单位。
- **mw**：与 battle 兵种/科技相同，仅经济（矿生长=0、无矿场科技/经济建筑被禁），因此兵种梯队同 battle；经济差异由经济子模型解释，战斗交换比表可直接复用 `rankings_battle.md`。
- **可验证预测（供实机/回放检验）**：
  1. Rhino 5000–6300cr 对 Grizzly 应稳定胜（MC 96.4%，剩约 22% 价值）；若实机 Grizzly 方靠操作/掩体/先手可翻盘（模型未含操作）。
  2. TNKD 对 MTNK/TTNK 应碾压（对重甲 DPS 32.1；MC 对 MTNK 100%、剩 58.2%，对 TTNK 100%、剩 91.6%）。
  3. Conscript 对 GI 同预算应碾压（MC 100%，剩 85.0%）；部署 GI/GGI 对 Rhino 应大优（MC 100%，剩 90.9%）——验证“部署+反坦克步兵克制纯坦克”。
  4. Apocalypse 对 Rhino 实机应至少不亏（模型 MC 100%，剩 20.0%），但连续 Lanchester 预测 Rhino 略优，故若实机 Rhino 靠集火/不送首轮可验证“先手/集火”假说。
  5. 海上：Boomer 对 Destroyer 应大优（MC 100%，剩 53.0%）；Typhoon 对 Destroyer 应大优（MC 100%，剩 66.7%）；HYD 对 Destroyer 应完败（对舰仅 1.5 DPS，MC 0% 胜）；Aegis 对 Dreadnought 应 0 伤害（纯防空）。
  6. 超级武器：核弹对 10×Rhino 集群约 37.5% 价值摧毁（3373/9000cr），对 1000HP steel 建筑单发难以直接击杀（中心 600 伤害）；闪电单次对密集建筑约 10–18% 价值，首次可用约 18 分钟（核弹/闪电） vs 铁幕 11.7 分钟。
- **模型局限与待校准**：未含单位碾压、碰撞/地形/墙、弹道飞行与溅射、隐身/探测、心控/混乱/寄生/超时空、驻军/掩体交互（除 §4 静态）、老练度、多工厂并行、矿车经济；`DLPH` 声波命中帧数（本模型 15 帧）、`medium` 护甲映射、`Dreadnought` 导弹 300 伤害、`ASW` 150 帧周期均对结果敏感，实机校验时优先校准这些参数。

## 附录 E：国家选择量化评估（country 子代理）

# RA Arena 国家选择量化评估（findings.md）

- 复现：`cd /workspace/work/agents/country && /usr/local/bin/julia country_analysis.jl`（Julia 1.11，仅用标准库与 `/workspace/work/RA2.jl`）。
- 完整原始输出：同目录 `results.txt`；脚本：`country_analysis.jl`。
- 模式：`battle`=冰天雪地，`meat`=埃及之旅，`naval`=海啸，`mw`=深水炸弹；四模式等权 `1/4`。正式赛设定：基地车开局、10000 起始、无箱子、超级武器开启、shortGame、mcvRedeploy。

## 0. 结论摘要

**推荐国家：韩国（Alliance，亚洲联盟）**。四模式等权综合分 **0.8823，排名第 1**；分模式名次为 **battle 2 / meat 1 / naval 1 / mw 2**。核心原因：

1. **黑鹰（BEAG）四模式全部可造**：`Owner` 盟军，`RequiredHouses=Alliance`，`TechLevel=3`，`Prerequisite=RADAR`，四模式合并后均为 `Y`。`meat` 只禁了 JUMPJET/ORCA/ZEP 而漏禁 BEAG；`naval` 只禁了 JUMPJET/ORCA/SHAD/ZEP 而漏禁 BEAG；`mw` 重写了雷达/机场前置，GAAIRC 与 BEAG 仍可造。这是规则层面的稳定优势。
2. **韩国同时拥有盟军海军与盟军科技树**：海战禁用 MTNK/HTNK/LTNK/APOC/MGTK/V3/SREF 后，韩国仍有 BEAG + ROBO/FV/GGI/Tanya + Destroyer/Aegis/Dolphin/Carrier；盟军舰艇体系评分 1.092（Aegis 0.51、Carrier 0.312、Destroyer 0.21、Dolphin 0.059）。
3. **BEAG 数据**：cost 1200，HP 200，armor=light，speed 14，`Maverick2` D=200 / ROF=10 / Range=6 / Burst=1，`ORCAAP` 对全部 11 类装甲 100%（special_1 75%），`Ammo=1`（每次出击 1 发）；单价/爆发对空对地都强，且仅需 RADAR 即可解锁。
4. **短板**：盟军矿车 `CMIN` 只有 20 包（苏军 `HARV` 40 包），经济分 0.85（苏 1.00、尤里 0.68）；meat 中盟军丢失 GATECH/Prism/Mirage/ROBO 等，科技完整度 E3 仅 0.437（苏 0.501）。因此韩国靠 E1/E4 与专属单位补足，而非经济/科技数量。

综合前 5：**1 韩国 0.8823 > 2 尤里 0.8360 > 3 法国 0.8045 > 4 伊拉克 0.7831 > 5 美国 0.7653**。

## 1. 规则核查

### 1.1 `[Countries]` 无生效被动加成

脚本检查四模式合并后的 10 个国家 section，除 `uiname/name/suffix/prefix/color/multiplay/side/smartai` 外 **active keys 全为空**。源码中所有相关行均被 `;` 注释，例如：

- Americans：`;VeteranInfantry=E1`、`;CostUnitsMult=.85`
- Alliance：`;VeteranInfantry=E1`、`;CostInfantryMult=.8`
- French：`;BuildTimeDefensesMult=.75`
- Germans：`;VeteranUnits=MTNK`
- British：`;VeteranAircraft=SHAD`、`;VeteranInfantry=GHOST,SNIPE`
- Africans：`;VeteranInfantry=SHK`、`;BuildTimeInfantryMult=.75`
- Arabs：`;VeteranUnits=HTNK`、`;IncomeMult=1.2`
- Confederation：`;VeteranInfantry=IVAN`、`;SpeedUnitsMult=1.15`
- Russians：`;VeteranInfantry=YURI`、`;CostUnitsMult=.85`

结论：国家差异只来自专属单位/建筑/能力与阵营科技树，不存在生效的成本/建造时间/速度/收入/老兵加成。

### 1.2 美国 AMRADR 伞兵超武

- `[AMRADR]`：`SuperWeapon=AmericanParaDropSpecial`，`RequiredHouses=Americans`，`TechLevel=3`，`Cost=1000`，`Strength=600`，`Prerequisite=GAREFN,GACNST`，`Radar=yes`；四模式均 `Y/Y/Y/Y`（`mw` 中前置被重写为 `GAPILE,GACNST`）。
- `[AmericanParaDropSpecial]`：`RechargeTime=4`，`Type=AmerParaDrop`，`Action=AmerParaDrop`；`[General] AmerParaDropInf=E1`，`AmerParaDropNum=8` → **每 4 分钟空投 8 个 E1（GI）**。
- `[GAAIRC]` **没有 `SuperWeapon` 字段**（只有 `Radar=yes`、`Factory=AircraftType`），所以除美国外其他盟军**没有伞兵**。`[ParaDropSpecial]` 虽存在（`RechargeTime=4`，`AllyParaDropNum=6`），但仅挂在 `TechLevel=-1` 的中立科技机场 `[CAAIRP]`，不是国家可造建筑。`[NARADR]` 有 `SuperWeapon=SpyPlaneSpecial`（苏联阵营通用的侦察机）。
- 其他超武 `RechargeTime`：Nuke 10、IronCurtain 5、LightningStorm 10、ChronoSphere 7、ChronoWarp 1、PsychicDominator 10。

### 1.3 四模式禁用要点（TechLevel 1..10 → 11 统计）

| 模式 | 被改为 11 的类型数 | 关键禁用/保留 |
|---|---:|---|
| battle | 0 | 全科技；超级武器开启 |
| meat | 45 | 禁 GATECH/NATECH/YATECH、GAYARD/NAYARD/YAYARD、ATESLA/TESLA/GAROBO/YAPSYT、超武建筑；**未禁 BEAG、SHAD、GTGCAN、TNKD/TTNK/DESO/TERROR/DTRUCK/SNIPE**；NAFLAK/NASAM 设为 TechLevel=10 可造；NAPOWR、YACNST 等保留 |
| naval | 23 | 禁 MTNK/HTNK/LTNK/APOC/MGTK/SREF/V3、JUMPJET/ORCA/SHAD/ZEP、CLEG/TELE/MIND/DISK/CAOS/SCHP、超武建筑；**未禁 BEAG、TNKD、TTNK、YTNK、ROBO、GTGCAN、TESLA/ATESLA** |
| mw | 7 | 禁 HARV/CMIN/SMIN/GAREFN/NAREFN/YAREFN/GAOREP，停止矿石生长；重设 NARADR/GAAIRC/AMRADR/NAYARD/GAYARD/YAYARD/YAWEAP 等前置，**雷达、机场、美国伞兵仍可造** |

重要规则漏洞（影响评估）：`meat` 的“全地面”并未禁 BEAG 与 SHAD（仍可造，SHAD 为武装运输直升机）；`naval` 禁了 JUMPJET/ORCA/SHAD/ZEP 但漏禁 BEAG；`meat/naval` 禁了超武建筑但未禁 AMRADR，故美国伞兵在两个模式仍可用。

## 2. 各国专属单位/建筑/能力数据

说明：`Verses` 顺序为 `none/flak/plate/wood/light/heavy/steel/concrete/special_1/special_2/special_3`；`buildable` 顺序为 `battle/meat/naval/mw`，由 `RA2.jl` 解析后按 **techlevel 1..10 + cost>0 + Owner/RequiredHouses/ForbiddenHouses + 前置建筑闭包（含 POWER/BARRACKS/PROC/RADAR/TECH 别名）** 判定。全量逐行数据见 `results.txt` 第 3 节。

### 2.1 非尤里国家专属资产（一国的全部可用专属项）

| 国家 | 资产 | 类型 | Cost | HP | Armor | Speed | Tech | Prereq | 武器 Dmg/ROF/Range/Burst/Warhead | Verses（11 类） | 可造 B/M/N/W | 能力/备注 |
|---|---|---|---:|---:|---|---:|---:|---|---|---|---|---|
| 美国 | AMRADR | building | 1000 | 600 | steel | 0 | 3 | GAREFN,GACNST | 无武器 | — | Y/Y/Y/Y | `AmericanParaDropSpecial` RechargeTime=4，8×E1；仅美国可造 |
| 韩国 | BEAG | aircraft | 1200 | 200 | light | 14 | 3 | RADAR | `Maverick2` 200/10/6/1 `ORCAAP` | 100/100/100/100/100/100/100/100/75/100/100 | Y/Y/Y/Y | `Ammo=1`，每次出击 1 发；cost 低、仅需 RADAR |
| 法国 | GTGCAN | building | 2000 | 900 | steel | 0 | 7 | RADAR,GACNST | `GrandCannonWeapon` 150/120/15/1 `GrandCannonWH` | 100/100/100/100/100/100/50/100/50/100/100 | Y/Y/Y/Y | CellSpread=2，Range=15；不依赖 GATECH，meat 仍可造 |
| 德国 | TNKD | vehicle | 900 | 400 | heavy | 5 | 2 | GAWEAP,RADAR | `SABOT` 150/70/5/1 `UltraAP` | 2/2/2/100/40/100/2/2/2/2/100 | Y/Y/Y/Y | 对 heavy 100% 反装甲，对步兵 2% |
| 英国 | SNIPE | infantry | 600 | 125 | none | 4 | 1 | GAPILE,RADAR | `AWP` 125/150/14/1 `HollowPoint` | 200/100/100/1/1/1/1/1/1/1/100 | Y/Y/Y/Y | 对步兵 100%~200%，对装甲 1%；超远射程 |
| 利比亚 | DTRUCK | vehicle | 1500 | 150 | light | 5 | 10 | NAWEAP,RADAR | `Demobomb` 300/80/1/1 `DemobombWH`（Suicide，CellSpread=8） | 100/100/100/100/50/50/80/150/10/100/100 | Y/Y/Y/Y | 一次性自爆，对建筑 80%、concrete 150% |
| 伊拉克 | DESO | infantry | 600 | 150 | plate | 4 | 8 | NAHAND,RADAR | `RadBeamWeapon` 125/50/6/1 `RadBeamWarhead`；副 `RadEruptionWeapon` 1/60/4/1 | 100/100/100/20/15/10/0/0/0/100/100 | Y/Y/Y/Y | 225 有效 DPS 对步兵，对装甲 10~20%；可部署辐射区 |
| 古巴 | TERROR | infantry | 200 | 75 | flak | 6 | 5 | NAHAND,RADAR | `TerrorBomb` 225/10/1.5/1 `TerrorBombWH`（Suicide，CellSpread=2） | 150/100/100/90/50/50/100/150/30/100/100 | Y/Y/Y/Y | 200cr 廉价自爆，对步兵/建筑高效 |
| 俄国 | TTNK | vehicle | 1200 | 300 | heavy | 6 | 10 | NAWEAP,NARADR | `TankBolt` 135/75/4/1 `Electric` | 100/100/100/85/100/100/50/50/50/200/100 | Y/Y/Y/Y | 对 heavy/light 100%，对 steel 50% |
| 尤里 | 见 2.2 | — | — | — | — | — | — | — | — | — | — | 整个尤里阵营均为 Owner/科技树独占 |

未列入上表的规则残留：韩国 `HOWI`（Howitzer，cost 750，HP 200，armor=light，TechLevel=-1，Prerequisite=GAWEAP，RequiredHouses=Alliance）与古巴 `HIND`（cost 1000，HP 300，armor=light，TechLevel=-1，RequiredHouses=Confederation）均 **TechLevel=-1，四模式不可造**。

### 2.2 尤里专属单位（`Owner=YuriCountry` 或仅尤里科技树可造；完整 Verses 见 `results.txt`）

| ID | 名称 | Cost | HP | Armor | Speed | Tech | Prereq | 主武器（D/ROF/Rng/Burst/WH） | 关键 Verses | 可造 B/M/N/W |
|---|---|---:|---:|---|---:|---:|---|---|---|---|
| INIT | Yuri Initiate | 200 | 100 | none | 4 | 1 | YABRCK | PsychicJab 25/15/4.5/1 SAFlame | soft≈100%，anti-veh≈25% | Y/Y/Y/Y |
| BRUTE | Yuri Brute | 500 | 200 | plate | 6 | 5 | YABRCK | Punch 100/60/1.4/1 Battering；Smash 100/60/1.1/1 | 对步兵 100%，对装甲 0~30% | Y/Y/Y/Y |
| VIRUS | Yuri Virus | 700 | 100 | none | 4 | 1 | YABRCK,RADAR | Virusgun 125/100/10/1 Virus | 步兵 100%，装甲 1% | Y/Y/Y/Y |
| YURI | Yuri Clone | 800 | 100 | none | 4 | 10 | YABRCK,NAPSIS | MindControl 1/200/7/1 Controller | 心灵控制 | Y/N/Y/Y |
| YURIPR | Yuri Prime | 1500 | 150 | flak | 6 | 10 | YABRCK,YATECH | SuperMindControl 1/200/7/1；SuperPsiWave 250/50/1/1 | 心灵控制+范围波 | Y/N/Y/Y |
| LTNK | Lasher Light Tank | 700 | 300 | heavy | 7 | 2 | YAWEAP | ATGUN 65/60/5/1 AP | 对 heavy 100%，对步兵 25% | Y/Y/N/Y |
| YTNK | Gattling Tank | 600 | 210 | light | 6 | 4 | YAWEAP | AGGattling 25/16/6/2 GattWH；副 AAGattling 25/16/8/2 | 步兵 100%/80%/70%，对 heavy 30%/10% | Y/Y/Y/Y |
| TELE | Magnetron | 1000 | 150 | light | 5 | 2 | YAWEAP,NAPSIS | MagneticBeam 5000/20/12/1 LocomotorBeam；副 MagneShake 80/110/10 | 瘫痪/搬运车辆 | Y/N/N/Y |
| CAOS | Chaos Drone | 1000 | 130 | light | 8 | 4 | YAWEAP | ChaosAttack 600/45/3/1 PsychGasCreate | 混乱毒气，非直接伤害 | Y/N/N/Y |
| DISK | Floating Disk | 1750 | 600 | light | 15 | 2 | YAWEAP,YATECH | DiskLaser 90/80/7/1 DiskWH；副 DiskDrain 1/50/1.5 | 步兵100%，heavy 50%，steel 100% | Y/N/N/Y |
| MIND | Master Mind | 1750 | 500 | heavy | 4 | 2 | YAWEAP,YATECH | MultipleMindControlTank 3/10/6/1 Controller | 范围心灵控制 | Y/N/N/Y |
| BSUB | Yuri Boomer | 2000 | 1200 | heavy | 5 | 2 | YAYARD,RADAR | BoomerTorpedo 60/120/7/2 APSplash2；副 CruiseLauncher 25/50/20/2 Special | 鱼雷对 heavy 100%，CellSpread；巡航导弹射程 20 | Y/N/Y/Y |
| SMIN | Slave Miner | 1750 | 2000 | medium | 3 | 1 | YAWEAP | 20mmRapid 30/20/5.5/1 HARVWH | 采矿 20 包，2000HP | Y/Y/Y/N |
| YHVR | Hover Transport | 900 | 300 | heavy | 6 | 2 | YAYARD | 无武器 | 运输 | Y/N/Y/Y |
| PCV | Yuri Construction Vehicle | 3000 | 1000 | heavy | 4 | 10 | YAWEAP,YAGRND | 无武器 | 基地车 | Y/N/Y/Y |
| YDOG/YADOG | Yuri Attack Dogs | 200 | 100 | none | 8 | 2 | NAHAND/GAPILE | BadTeeth/GoodTeeth 30/30/1.5/1 | 规则残留；前置非尤里建筑，实际不可造 | N/N/N/N |

### 2.3 尤里专属建筑（仅尤里可造；B/M/N/W 可造性）

| ID | 名称 | Cost | HP | Armor | Tech | Prereq | 作用/武器 | 可造 B/M/N/W |
|---|---|---:|---:|---|---:|---|---|---|
| YACNST | Yuri Construction Yard | 3000 | 1000 | concrete | -1 | 开局基地车 | 基地 | 起始 |
| YAPOWR | Bio Reactor | 600 | 700 | wood | 1 | YACNST | +150 电 | Y/Y/Y/Y |
| YAREFN | Yuri Ore Refinery | 1750 | 2000 | medium | 1 | POWER,YACNST | 精炼厂，附带 20mmRapid | Y/Y/Y/N |
| YABRCK | Yuri Barracks | 500 | 500 | steel | 2 | POWER,YACNST | 步兵 | Y/Y/Y/Y |
| YAWEAP | Yuri War Factory | 2000 | 1000 | wood | 2 | PROC,YABRCK,YACNST | 车辆 | Y/Y/Y/Y |
| YAYARD | Yuri Submarine Pen | 1000 | 1500 | concrete | 4 | YACNST,POWER,PROC | 船厂 | Y/N/Y/Y |
| YATECH | Yuri Battle Lab | 2000 | 500 | wood | 8 | YAWEAP,YACNST,RADAR | 高科 | Y/N/Y/Y |
| NAPSIS | Psychic Sensor | 1000 | 750 | wood | 3 | YACNST,PROC | 雷达/探测 | Y/Y/Y/Y |
| NATBNK | Tank Bunker | 400 | 1000 | steel | 3 | YACNST | 坦克掩体 | Y/Y/Y/Y |
| YAGGUN | Gattling Cannon | 1000 | 810 | steel | 4 | BARRACKS,YACNST | Weapon1-6：AGGattling/AAGattCann 三阶段（非 Primary 字段） | Y/Y/Y/Y |
| YAPSYT | Psychic Tower | 1500 | 455 | steel | 7 | NAPSIS,YACNST | MultipleMindControlTower 3/100/7/1 Controller | Y/N/Y/Y |
| YAGRND | Grinder | 600 | 900 | wood | 9 | YAWEAP,YACNST | 回收单位换钱 | Y/Y/Y/Y |
| NACLON | Cloning Vats | 2500 | 1000 | wood | 9 | YATECH,YACNST | 克隆步兵 | Y/N/Y/Y |
| YAGNTC | Genetic Mutator | 2500 | 1000 | concrete | 10 | YATECH,YACNST | 超武（基因突变） | Y/N/N/Y |
| YAPPET | Puppet Master | 5000 | 1000 | concrete | 10 | YATECH,YACNST | 超武（心灵控制） | Y/N/N/Y |
| GAFWLL | Citadel Wall | 100 | 300 | concrete | 2 | YABRCK | 城墙 | Y/Y/Y/Y |

## 3. 可造数量与科技完整度 E3

按前置闭包统计（排除起始建筑厂）。`E3 = 0.5*(mode_count/44) + 0.5*(mode_count/battle_count)`，44 为 battle 最大可造数：

| 国家 | battle | meat | naval | mw | battle/44 | meat 保留率 | naval 保留率 | mw 保留率 | E3[battle/meat/naval/mw] |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 美国 Americans | 43 | 18 | 34 | 40 | 0.977 | 0.419 | 0.791 | 0.930 | 0.989 / 0.414 / 0.782 / 0.920 |
| 韩国 Alliance | 43 | 19 | 35 | 40 | 0.977 | 0.442 | 0.814 | 0.930 | 0.989 / 0.437 / 0.805 / 0.920 |
| 法国 French | 44 | 19 | 35 | 41 | 1.000 | 0.432 | 0.795 | 0.932 | 1.000 / 0.432 / 0.795 / 0.932 |
| 德国 Germans | 44 | 19 | 35 | 41 | 1.000 | 0.432 | 0.795 | 0.932 | 1.000 / 0.432 / 0.795 / 0.932 |
| 英国 British | 44 | 19 | 35 | 41 | 1.000 | 0.432 | 0.795 | 0.932 | 1.000 / 0.432 / 0.795 / 0.932 |
| 利比亚 Africans | 40 | 21 | 33 | 38 | 0.909 | 0.525 | 0.825 | 0.950 | 0.955 / 0.501 / 0.788 / 0.907 |
| 伊拉克 Arabs | 40 | 21 | 33 | 38 | 0.909 | 0.525 | 0.825 | 0.950 | 0.955 / 0.501 / 0.788 / 0.907 |
| 古巴 Confederation | 40 | 21 | 33 | 38 | 0.909 | 0.525 | 0.825 | 0.950 | 0.955 / 0.501 / 0.788 / 0.907 |
| 俄国 Russians | 40 | 21 | 33 | 38 | 0.909 | 0.525 | 0.825 | 0.950 | 0.955 / 0.501 / 0.788 / 0.907 |
| 尤里 YuriCountry | 33 | 18 | 26 | 31 | 0.750 | 0.545 | 0.788 | 0.939 | 0.875 / 0.477 / 0.689 / 0.822 |

## 4. 经济分 E2

| 阵营 | 矿车 | Cost | HP | Armor | Speed | Storage | 特性 | E2(battle/meat/naval) | E2(mw) |
|---|---|---:|---:|---|---:|---:|---|---:|---:|
| 苏联 | HARV War Miner | 1400 | 1000 | medium | 4 | 40 | 20mmRapid 90dps 自卫 | 1.00 | 1.00 |
| 盟军 | CMIN Chrono Miner | 1400 | 1000 | medium | 4 | 20 | Teleporter=yes，无武器 | 0.85 | 1.00 |
| 尤里 | SMIN Slave Miner | 1750 | 2000 | medium | 3 | 20 | 奴隶采矿，2000HP，20mmRapid | 0.68 | 1.00 |

计算：`Storage/Cost` 归一（HARV 基准 1.00）；CMIN 给瞬移回收系数 1.7，SMIN 给奴隶/高耐久系数 1.5，得到 1.00 / 0.85 / 0.68。`mw` 中 HARV/CMIN/SMIN 与三族精炼厂全被禁用且矿石不生长（巨富），E2 全部取 1.00。

## 5. 评分模型与计算过程

### 5.1 四维定义

`S(c,m) = w1*E1 + w2*E2 + w3*E3 + w4*E4`，基础权重 `(w1,w2,w3,w4)=(0.35,0.20,0.15,0.30)`；四模式等权 `1/4`。

- **E1 专属/特色战力**：对每个国家专属资产按 `asset_rating` 打分后，按模式取所有国家最大值归一化到 0..1。尤里无单一“国家额外单位”，其 `Owner=YuriCountry` 的整个独有 roster 即国家专属，故取该模式下可造尤里独有**战斗单位评分前 3 均值**（体现 roster 深度）。美国 AMRADR 按每 4 分钟 8 个 E1、折合 `8*200/4/1000*0.6 = 0.24` 计。
- **E2 经济**：见第 4 节（苏联 1.00、盟军 0.85、尤里 0.68；mw 全 1.00）。
- **E3 科技完整度**：见第 3 节。
- **E4 防御/反制**：`D = min(1, E1 * DFACT[c,m])`，`F =` 该模式下可造、非专属、非经济/工程/战役特殊单位（排除 CCOMAND/PTROOP/CIVAN/HARV/CMIN/SMIN/MCV/工程师）的 `asset_rating` 前 6 均值，`F_norm` 为按模式除以国家最大 F；`E4 = 0.55*D + 0.45*F_norm`。
- **DFACT（模式反制系数）**：法国 1.15/1.20/1.20/1.15（巨炮为四模式可造最强静态防御，meat 无 ATESLA/TESLA，naval 可用）；德国 1.00/1.15/1.20/1.00（meat/naval 坦克被禁后 TNKD 反装甲稀缺）；英国 0.90/1.15/1.10/0.90；伊拉克 1.10/1.30/0.95/1.10（DESO 对步兵海/矿车，meat 最强）；古巴 1.00/1.15/0.90/1.00；利比亚 0.85/0.95/0.80/0.85；俄国 0.95/1.05/1.15/0.95（TTNK 在海战禁 HTNK 后补位）；韩国 1.00/1.05/1.15/1.00；美国 0.90/1.00/1.00/0.90；尤里 1.05/0.85/1.05/1.05（meat 丢高科，naval 仍有 YTNK/Boomer/YURI）。

### 5.2 `asset_rating` 公式（Julia 实现，全部从规则字段读取）

- 装甲组减伤：`soft = 0.5*v[none]+0.3*v[flak]+0.2*v[plate]`；`veh = 0.7*v[heavy]+0.2*v[steel]+0.1*v[light]`；`air = v[light]`。
- 模式目标权重 `(soft,veh,air)`：battle `(0.35,0.55,0.10)`；meat `(0.45,0.55,0.00)`；naval `(0.15,0.45,0.40)`；mw `(0.30,0.55,0.15)`。
- 常规单位：`off = 60/ROF * Dmg * Burst * pv`（副武器有效时加 `0.5 * 副武器DPS`），`HP_eff = HP * armor_factor`（none/flak/plate 0.9，light 1.0，medium 1.15，heavy 1.25，steel/concrete 1.4），`rating = sqrt(HP_eff*off) * (1+min(range,14)/35) * (0.9+min(speed,10)/50) / cost`。
- 建筑：`rating = sqrt(HP_eff*off) * (1+min(range,15)/30)/cost * 1.10`。
- 空军（BEAG）：按 `Ammo=1` 每架次 1 发，`off = 200*1.5*pv`，`rating = sqrt(HP_eff*off)*(1+range/35)/cost*1.2`；naval ×1.25，meat ×1.10。
- 自爆（DTRUCK/TERROR）：`off = Dmg*Burst*pv*(1+CellSpread*0.15)`，`rating = sqrt(HP_eff*off)*(1+range/40)/cost*0.35`（消耗品折扣）。
- 特殊：AEGIS 只按 air 权重计；CARRIER/DRED/V3 生成物固定 0.25/0.24/0.14；控制类 MIND=0.30、TELE=0.32、CAOS=0.18、YURI=0.26、YURIPR=0.32；DESO ×1.25（辐射区）；BSUB ×1.15（副巡航导弹）；海军单位 naval ×1.30、非 naval 模式 ×0.80（meat 不可造）。

### 5.3 专属资产 raw 评分与 E1 归一值

| 国家 | battle raw(E1) | meat raw(E1) | naval raw(E1) | mw raw(E1) |
|---|---|---|---|---|
| 美国 | 0.240 (0.702) | 0.240 (0.731) | 0.240 (0.669) | 0.240 (0.712) |
| 韩国 | 0.287 (0.839) | 0.316 (0.961) | 0.359 (1.000) | 0.287 (0.851) |
| 法国 | 0.247 (0.721) | 0.247 (0.751) | 0.248 (0.691) | 0.247 (0.732) |
| 德国 | 0.217 (0.636) | 0.208 (0.634) | 0.227 (0.633) | 0.222 (0.659) |
| 英国 | 0.125 (0.366) | 0.141 (0.431) | 0.083 (0.231) | 0.116 (0.344) |
| 利比亚 | 0.043 (0.125) | 0.044 (0.134) | 0.039 (0.110) | 0.042 (0.124) |
| 伊拉克 | 0.219 (0.640) | 0.240 (0.731) | 0.170 (0.473) | 0.207 (0.615) |
| 古巴 | 0.202 (0.592) | 0.211 (0.644) | 0.181 (0.506) | 0.198 (0.586) |
| 俄国 | 0.185 (0.542) | 0.185 (0.564) | 0.186 (0.519) | 0.185 (0.550) |
| 尤里 | 0.342 (1.000) | 0.328 (1.000) | 0.319 (0.890) | 0.337 (1.000) |

尤里 top3 明细：battle `INIT=0.383, YTNK=0.323, YURIPR=0.320`；meat `INIT=0.406, YTNK=0.345, BRUTE=0.235`；naval `INIT=0.329, YURIPR=0.320, BSUB=0.309`；mw `INIT=0.371, YURIPR=0.320, TELE=0.320`。注意 `INIT` 是 200cr 高性价比步兵，导致尤里 E1 在 battle/mw 达满分；这是尤里阵营“整体独有”口径的结果。

### 5.4 F / D / E4 原始值示例（完整四模式见 results.txt 第 7 节）

| 模式 | 阵营 Fraw（美/韩/法/德/英/利/伊/古/俄/尤） | Fnorm 最大国 |
|---|---|---|
| battle | 0.295 / 0.295 / 0.295 / 0.295 / 0.295 / 0.363 / 0.363 / 0.363 / 0.363 / 0.251 | 苏联（利/伊/古/俄）1.000，盟军 0.812~0.814，尤里 0.693 |
| meat | 0.230 / 0.230 / 0.230 / 0.230 / 0.230 / 0.281 / 0.281 / 0.281 / 0.281 / 0.154 | 苏联 1.000，盟军 0.820，尤里 0.548 |
| naval | 0.348 / 0.348 / 0.348 / 0.348 / 0.348 / 0.368 / 0.368 / 0.368 / 0.368 / 0.159 | 苏联 1.000，盟军 0.946，尤里 0.432 |
| mw | 0.293 / 0.293 / 0.293 / 0.293 / 0.293 / 0.355 / 0.355 / 0.355 / 0.355 / 0.250 | 苏联 1.000，盟军 0.826~0.827，尤里 0.703 |

## 6. 评分结果

### 6.1 分模式得分（S / E1 / E2 / E3 / E4）

**battle（冰天雪地）**

| 排名 | 国家 | S | E1 | E2 | E3 | E4 |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 尤里 | 0.876 | 1.000 | 0.680 | 0.875 | 0.862 |
| 2 | 韩国 | 0.860 | 0.839 | 0.850 | 0.989 | 0.827 |
| 3 | 法国 | 0.819 | 0.721 | 0.850 | 1.000 | 0.822 |
| 4 | 伊拉克 | 0.818 | 0.640 | 1.000 | 0.955 | 0.837 |
| 5 | 古巴 | 0.783 | 0.592 | 1.000 | 0.955 | 0.776 |
| 6 | 美国 | 0.778 | 0.702 | 0.850 | 0.989 | 0.714 |
| 7 | 德国 | 0.758 | 0.636 | 0.850 | 1.000 | 0.716 |
| 8 | 俄国 | 0.753 | 0.542 | 1.000 | 0.955 | 0.733 |
| 9 | 英国 | 0.612 | 0.366 | 0.850 | 1.000 | 0.547 |
| 10 | 利比亚 | 0.539 | 0.125 | 1.000 | 0.955 | 0.508 |

**meat（埃及之旅）**

| 排名 | 国家 | S | E1 | E2 | E3 | E4 |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 韩国 | 0.848 | 0.961 | 0.850 | 0.437 | 0.919 |
| 2 | 伊拉克 | 0.823 | 0.731 | 1.000 | 0.501 | 0.973 |
| 3 | 尤里 | 0.772 | 1.000 | 0.680 | 0.477 | 0.714 |
| 4 | 古巴 | 0.758 | 0.644 | 1.000 | 0.501 | 0.857 |
| 5 | 法国 | 0.757 | 0.751 | 0.850 | 0.432 | 0.864 |
| 6 | 美国 | 0.719 | 0.731 | 0.850 | 0.414 | 0.771 |
| 7 | 俄国 | 0.705 | 0.564 | 1.000 | 0.501 | 0.776 |
| 8 | 德国 | 0.688 | 0.634 | 0.850 | 0.432 | 0.770 |
| 9 | 英国 | 0.578 | 0.431 | 0.850 | 0.432 | 0.641 |
| 10 | 利比亚 | 0.478 | 0.134 | 1.000 | 0.501 | 0.520 |

**naval（海啸）**

| 排名 | 国家 | S | E1 | E2 | E3 | E4 |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 韩国 | 0.933 | 1.000 | 0.850 | 0.805 | 0.976 |
| 2 | 法国 | 0.796 | 0.691 | 0.850 | 0.795 | 0.882 |
| 3 | 德国 | 0.764 | 0.633 | 0.850 | 0.795 | 0.844 |
| 4 | 尤里 | 0.763 | 0.890 | 0.680 | 0.689 | 0.708 |
| 5 | 美国 | 0.760 | 0.669 | 0.850 | 0.782 | 0.794 |
| 6 | 俄国 | 0.733 | 0.519 | 1.000 | 0.788 | 0.778 |
| 7 | 古巴 | 0.705 | 0.506 | 1.000 | 0.788 | 0.700 |
| 8 | 伊拉克 | 0.693 | 0.473 | 1.000 | 0.788 | 0.697 |
| 9 | 英国 | 0.540 | 0.231 | 0.850 | 0.795 | 0.565 |
| 10 | 利比亚 | 0.506 | 0.110 | 1.000 | 0.788 | 0.498 |

**mw（深水炸弹）**

| 排名 | 国家 | S | E1 | E2 | E3 | E4 |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 尤里 | 0.933 | 1.000 | 1.000 | 0.822 | 0.866 |
| 2 | 韩国 | 0.888 | 0.851 | 1.000 | 0.920 | 0.840 |
| 3 | 法国 | 0.846 | 0.732 | 1.000 | 0.932 | 0.835 |
| 4 | 美国 | 0.805 | 0.712 | 1.000 | 0.920 | 0.725 |
| 5 | 伊拉克 | 0.798 | 0.615 | 1.000 | 0.907 | 0.822 |
| 6 | 德国 | 0.791 | 0.659 | 1.000 | 0.932 | 0.734 |
| 7 | 古巴 | 0.773 | 0.586 | 1.000 | 0.907 | 0.773 |
| 8 | 俄国 | 0.750 | 0.550 | 1.000 | 0.907 | 0.737 |
| 9 | 英国 | 0.623 | 0.344 | 1.000 | 0.932 | 0.542 |
| 10 | 利比亚 | 0.532 | 0.124 | 1.000 | 0.907 | 0.508 |

### 6.2 四模式等权总排名

| 排名 | 国家 | 平均 S | battle | meat | naval | mw |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 韩国 Alliance | **0.8823** | 0.860 | 0.848 | 0.933 | 0.888 |
| 2 | 尤里 YuriCountry | 0.8360 | 0.876 | 0.772 | 0.763 | 0.933 |
| 3 | 法国 French | 0.8045 | 0.819 | 0.757 | 0.796 | 0.846 |
| 4 | 伊拉克 Arabs | 0.7831 | 0.818 | 0.823 | 0.693 | 0.798 |
| 5 | 美国 Americans | 0.7653 | 0.778 | 0.719 | 0.760 | 0.805 |
| 6 | 古巴 Confederation | 0.7547 | 0.783 | 0.758 | 0.705 | 0.773 |
| 7 | 德国 Germans | 0.7499 | 0.758 | 0.688 | 0.764 | 0.791 |
| 8 | 俄国 Russians | 0.7353 | 0.753 | 0.705 | 0.733 | 0.750 |
| 9 | 英国 British | 0.5882 | 0.612 | 0.578 | 0.540 | 0.623 |
| 10 | 利比亚 Africans | 0.5139 | 0.539 | 0.478 | 0.506 | 0.532 |

## 7. 敏感性分析

情景：基础；等权 `(0.25,0.25,0.25,0.25)`；四个权重各自单独 ×1.5 / ×0.5（不重归一化，仅等价于相对权重变化）：

| 情景 | 第 1 | 前 3 | 韩国/法国/尤里/德国名次 |
|---|---|---|---|
| 基础 0.35/0.20/0.15/0.30 | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 7 |
| 等权 0.25/0.25/0.25/0.25 | 韩国 | 韩国, 法国, 尤里 | 1 / 2 / 3 / 8 |
| w1 ×1.5 (0.525/0.2/0.15/0.3) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 6 |
| w1 ×0.5 (0.175/0.2/0.15/0.3) | 韩国 | 韩国, 法国, **伊拉克** | 1 / 2 / 4 / 8 |
| w2 ×1.5 (0.35/0.3/0.15/0.3) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 7 |
| w2 ×0.5 (0.35/0.1/0.15/0.3) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 6 |
| w3 ×1.5 (0.35/0.2/0.225/0.3) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 7 |
| w3 ×0.5 (0.35/0.2/0.075/0.3) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 7 |
| w4 ×1.5 (0.35/0.2/0.15/0.45) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 7 |
| w4 ×0.5 (0.35/0.2/0.15/0.15) | 韩国 | 韩国, 尤里, 法国 | 1 / 3 / 2 / 7 |

**稳定性**：8 个权重扰动 + 基础 + 等权共 10 个情景中，韩国 **第 1 名 10/10**；韩国与法国 **前 3 名 10/10**；尤里前 3 名 9/10（仅 w1 ×0.5 时被伊拉克挤到第 4）。德国最高只到第 6，模型下未进前 3。结论：**韩国第一稳健**；法国第 2/3 稳健；尤里第 2/3 在“专属权重不砍半”时稳健。

## 8. 前三名细化（韩国 / 尤里 / 法国）与模式对策

### 8.1 韩国 Alliance（综合第一；battle 2 / meat 1 / naval 1 / mw 2）

- **battle**：核心 = BEAG（200 伤害/架次、全装甲 100%）+ Grizzly(MTNK) + Prism(SREF)/Mirage(MGTK) + Aegis/Destroyer/Carrier + Tanya；经济 CMIN 瞬移。若 BEAG 被禁（规则未禁）：改用 SREF/MGTK + MTNK + Aegis/Carrier。
- **meat**：核心 = **BEAG** + MTNK + GGI + FV + SHAD（BlackHawk 仍可造）；ROBO/GAROBO、SREF、MGTK、GATECH、ATESLA 均被禁。若 BEAG 被禁：MTNK + GGI + FV + SHAD 平推，靠 Ally 维修/GGI 防空。
- **naval**：核心 = **BEAG** + Destroyer/Aegis/Dolphin/Carrier + ROBO/FV/GGI/Tanya；MTNK/SREF/MGTK 被禁但 BEAG、ROBO、Tanya 保留。若 BEAG 被禁：Aegis + Carrier + Destroyer + Dolphin + ROBO/FV。
- **mw**：核心 = **BEAG** + SREF/MGTK + Tanya/BFRT + Carrier/Aegis + Chrono Legion（CLEG 可用）；无矿工/精炼厂但巨富，直接攀科技；注意尤里心灵控制与核武/超武。

### 8.2 尤里 YuriCountry（综合第二；battle 1 / meat 3 / naval 4 / mw 1）

- **battle**：核心 = YTNK（对步兵/空军）+ YURI/YURIPR 心灵控制 + TELE 磁电 + MIND 范围控制 + DISK 飞盘 + BSUB Boomer + BRUTE/VIRUS/INIT；建筑 YAGGUN（Gattling 三阶段）/YAPSYT 心灵塔。若 YTNK 被禁（未禁）：LTNK + BRUTE + YURI 控场。弱点：CMIN/HARV 对比下 SMIN 经济 0.68，tech 完整度 0.875。
- **meat**：核心 = **YTNK + BRUTE + VIRUS + INIT + LTNK + SMIN**；YURI/YURIPR/TELE/MIND/DISK/CAOS、YATECH/YAYARD/YAPSYT/NACLON、Navy/Air 全被禁（超武建筑也禁）。若 YTNK 被禁：LTNK + BRUTE + VIRUS/INIT 人海。Yuri 在 meat 仍靠苏联底子（LTNK 300HP heavy、YTNK 反步/防空）但缺高科与海军。
- **naval**：核心 = **BSUB Boomer**（1200HP、鱼雷 Burst=2、巡航导弹 Range=20）+ YTNK + YURI/YURIPR + BRUTE/VIRUS/INIT；LTNK/TELE/MIND/DISK/CAOS 被禁，YATECH 仍可造但对应高阶单位多被禁。若 Boomer 被禁（未禁）：只能靠 YURI 心灵控制 + YTNK + 陆军，海军没有第二船种，海军体系最薄（舰队评分 0.309，只有 Boomer 一型）。
- **mw**：核心 = YTNK + TELE + MIND + DISK + BSUB + YURI/YURIPR + BRUTE/VIRUS + 超武（Genetic Mutator/Puppet Master）；无矿工/精炼厂，经济无差别，全 roster 独有优势最大，模型第一 0.933。

### 8.3 法国 French（综合第三；battle 3 / meat 5 / naval 2 / mw 3）

- **battle**：核心 = **GTGCAN（150/120/15，CellSpread=2，900HP steel）** + SREF/MGTK + MTNK + Aegis/Carrier + ORCA；GTGCAN 仅需 RADAR+GACNST。若 GTGCAN 被禁（未禁）：ATESLA Prism Cannon + SREF + MTNK。
- **meat**：核心 = **GTGCAN** + MTNK + GGI + FV + SHAD；meat 禁 ATESLA/TESLA，GTGCAN 是全场最强静态防御（900HP steel，range15），但法国仍只有盟军 20 包矿车且高科/海军全禁，模型 meat 仅第 5（0.757）。若 GTGCAN 被禁：Pillbox + MTNK/GGI/FV。
- **naval**：核心 = **GTGCAN** + Aegis/Carrier/Destroyer/Dolphin + **ROBO/FV/GGI/Tanya**（ROBO 可用，填补 MTNK/SREF/MGTK 禁用）；GTGCAN 在 naval 仍可造，ATESLA/TESLA 也未被禁。若 GTGCAN 被禁：Aegis/Carrier + ROBO/FV。
- **mw**：核心 = **GTGCAN** + SREF/MGTK + Tanya/BFRT + Carrier/Aegis + CLEG；超武开启；模型 mw 第 3（0.846）。

### 8.4 海战（naval）禁用后的陆战/防空与海军对比

海战禁 MTNK/HTNK/LTNK/APOC/MGTK/V3/SREF 后的剩余陆战/防空核心（由脚本 `AV["naval"]` 生成）：

| 国家 | 剩余陆战/防空核心 |
|---|---|
| 韩国 Alliance | ROBO, BEAG, FV, GGI |
| 法国 French | ROBO, GTGCAN, FV, GGI |
| 德国 Germans | **TNKD**, ROBO, FV, GGI |
| 俄国 Russians | **TTNK**, SHK（另有 FLAKT 对空；TTNK 对 heavy 100%/steel 50%、108 DPS） |
| 尤里 YuriCountry | YTNK, YURI, YURIPR, BRUTE, VIRUS, INIT（LTNK 被禁） |
| 伊拉克 Arabs | DESO, SHK（DESO 对装甲仅 10~20%，海战价值下降） |
| 英国 British | ROBO, FV, GGI, SNIPE（SNIPE 对装甲 1%） |
| 古巴 Confederation | TERROR, SHK |
| 美国 Americans | ROBO, FV, GGI（另有伞兵 8 E1/4min） |
| 利比亚 Africans | DTRUCK, SHK |

说明：德国 TNKD（900cr，400HP heavy，SABOT 对 heavy 100%，128.6 DPS）是海战禁坦克后最强反装甲陆战单位，且德国有盟军海军；俄国 TTNK（1200cr，300HP heavy，TankBolt 对 heavy 100%、steel 50%）是苏军唯一重型反装甲，配合 Typhoon/Sea Scorpion/Dreadnought；尤里 YTNK（600cr，Gattling 对步兵/空军）仍在但失去 LTNK/TELE/MIND/DISK/CAOS，海军只剩 Boomer。**ROBO（Robot Tank，600cr，180HP heavy，Robogun 对 heavy 100%）不是尤里单位**，是盟军单位，韩国/法国/德国/英国/美国均可用；尤里没有 ROBO。

海军单位规则数据与 `naval` 评分（`asset_rating`）：

| 阵营 | 单位 | Cost | HP | Armor | Speed | 主武器 D/ROF/Rng/Burst/WH | naval rating |
|---|---|---:|---:|---|---:|---|---|---:|
| 盟军 | DEST Destroyer | 1000 | 600 | heavy | 6 | 155mm 60/110/8/1 ARTYHE | 0.210 |
| 盟军 | AEGIS Aegis Cruiser | 1200 | 800 | light | 4 | Medusa 100/15/12/1 SAMWH（对空） | **0.510** |
| 盟军 | DLPH Dolphin | 500 | 200 | light | 8 | SonicZap 4/120/6/1 SonicWarhead | 0.059 |
| 盟军 | CARRIER Aircraft Carrier | 2000 | 800 | heavy | 4 | HornetLauncher 1/150/25/1 Special（生成 Hornet） | 0.312 |
| 苏联 | SUB Typhoon Attack Sub | 1000 | 600 | heavy | 4 | SubTorpedo 100/120/7/1 APSplash | 0.274 |
| 苏联 | HYD Sea Scorpion | 600 | 400 | heavy | 8 | FlakTrackGun 25/25/5/1；副 FlakWeapon 40/20/12 | **0.527** |
| 苏联 | DRED Dreadnought | 2000 | 800 | heavy | 4 | DredLauncher 50/50/25/2 Special | 0.300 |
| 苏联 | SQD Giant Squid | 1000 | 200 | light | 8 | SquidGrab 15/99/1.5/1 ParasitePlus | 0.170 |
| 尤里 | BSUB Yuri Boomer | 2000 | 1200 | heavy | 5 | BoomerTorpedo 60/120/7/2 APSplash2；副 CruiseLauncher 25/50/20/2 | **0.309** |

舰队体系评分（同阵营可造船种求和）：**苏联 1.271 > 盟军 1.092 > 尤里 0.309**。解读：苏联因 4 种船（HYD 廉价防空/反步 0.527 + DRED 远程 0.300 + SUB 0.274 + SQD 0.170）总量略高；盟军 Aegis 单项防空最高 0.510、Carrier 射程 25、Destroyer ASW，体系最全；尤里只有 Boomer 一型（单舰最肉 1200HP、单舰评分 0.309 很高），无廉价护航/防空船，海军体系最薄。韩国/法国/德国是“盟军海军 + 强力国家陆/空单位”，故 naval 分列 1/2/3；俄国 TTNK 补陆军但海军 0.733 排第 6；尤里 naval 0.763 排第 4（经济 0.68 + E3 0.689 拖累）。

### 8.5 生死斗（meat）低科技部队可造性与强度

| 兵种 | battle tech | meat 可造 | 可造国家 | 说明 |
|---|---:|---|---|---|
| DESO Desolater | 8 | **是** | 伊拉克 | 对步兵 100% 且辐射区，meat 最强反步兵/矿车；对装甲仅 10~20% |
| TERROR Terrorist | 5 | **是** | 古巴 | 200cr 自爆 225 dmg CellSpread2，最高性价比反步兵/拆建筑 |
| DTRUCK Demo Truck | 10 | **是** | 利比亚 | 1500cr 自爆 300 dmg CellSpread8，对 concrete 150%，但太贵/脆 |
| SNIPE Sniper | 1 | **是** | 英国 | 125 dmg/150f，射程 14，对步兵 100~200%，对装甲 1% |
| TTNK Tesla Tank | 10 | **是** | 俄国 | 300HP heavy，对 heavy 100%/steel 50%，108 DPS |
| TNKD Tank Destroyer | 2 | **是** | 德国 | 400HP heavy，150 dmg/70f，对 heavy 100%，128.6 DPS |
| BEAG Black Eagle | 3 | **是（规则漏洞）** | 韩国 | 200 dmg 全装甲 100%，Ammo=1；meat 未禁 BEAG |
| GTGCAN Grand Cannon | 7 | **是** | 法国 | 900HP steel，Range15 溅射；meat 禁 ATESLA/TESLA 后最强防御 |
| SHAD BlackHawk | 7 | **是** | 盟军五国 | meat 未禁 SHAD（武装运输/炮艇） |
| ROBO Robot Tank | 2 | 否 | — | GAROBO 被 meat 禁 |
| YURI Yuri Clone | 10 | 否 | — | TechLevel 改 11 |
| APOC / SREF / V3 / TESLA / ATESLA | — | 否 | — | meat 全部禁用 |

**meat 低科技强度结论**：按规则文本，六种被点名的低科技资产全部可造，且韩国还保留 BEAG（外挂级空中单位）。模型 meat 排名：韩国 0.848 > 伊拉克 0.823 > 尤里 0.772 > 古巴 0.758 > 法国 0.757 > 美国 0.719 > 俄国 0.705 > 德国 0.688 > 英国 0.578 > 利比亚 0.478。纯地面（不用 BEAG）时：**德国 TNKD 是最强反装甲坦克**，**伊拉克 DESO 是最强反步兵/区域封锁**，**古巴 TERROR 是最高性价比自爆**；德国因盟军 20 包经济（E2 0.85）与 meat 科技保留率（19/44=0.432，低于苏军 21/40=0.525）在模型总分上被伊拉克/古巴/俄国超过，并非 TNKD 单兵弱。实战 meat 选择：想打坦克决战选德国，打步兵海/矿车骚扰选伊拉克，利用规则漏洞选韩国 BEAG，纯防御龟缩选法国 GTGCAN。

## 9. 推荐与开局要点

**推荐：韩国（Alliance）**。四模式综合第一且对权重扰动稳健（10/10 情景第 1）。下面是正式赛（基地车开局/10000/无箱/超武开/shortGame/mcvRedeploy）下的开局与核心兵种：

### battle（冰天雪地）
- 开局：基地车展开 → 电厂 → 矿车 + 精炼厂（CMIN 20 包靠瞬移缩短回合）→ 兵营 → 战车厂 → **雷达（GAAIRC）** → 空指部造 BEAG；同时补 GGI 防空/守矿。
- 核心：**BEAG + Grizzly(MTNK) + Prism(SREF)/Mirage(MGTK) + Aegis/Destroyer/Carrier + Tanya**；BEAG 专杀矿车/炮兵/落单坦克，正面用盟军装甲与光棱推进；超武开启，注意核弹/铁幕/闪电风暴计时，用 Aegis/防空与分散阵型应对。
- 若对手大量防空：BEAG 改打侧翼/矿车，正面换 SREF+MGTK+MTNK；若 BEAG 被禁（规则未禁），用 SREF/MGTK+MTNK+Aegis/Carrier。

### meat（埃及之旅）
- 开局：电厂 → 精炼厂（仍可造 CMIN）→ 兵营（GGI）→ 战车厂（MTNK/FV）→ **雷达/GAAIRC → BEAG**；meat 无高科/无海军/无超武建筑，不用投资 GATECH/船厂。
- 核心：**BEAG + MTNK + GGI + FV + SHAD**；BEAG 200 伤害全装甲 100%，对 meat 的 HTNK/MTNK/TNKD 都是降维打击；GGI 防对手可能的 SHAD/BEAG（对手若也盟军）并守家。
- 应对：对苏军 HTNK/Deso 海，BEAG 先点杀 Deso/矿车，GGI+FV 清步兵，MTNK 顶线；对伊拉克 DESO 辐射区不要用纯步兵冲，改用 MTNK/FV+BEAG。没有 BEAG 时（假想）用 MTNK+GGI+FV+SHAD 打消耗，靠盟军维修与矿车效率。

### naval（海啸）
- 开局：电厂 → 矿车/精炼厂 → 兵营/战车厂（ROBO/FV/GGI）→ **船厂（GAYARD）** → 雷达/GAAIRC → **BEAG**；船厂优先出 Destroyer（反潜）+ Aegis（防空/反导），再补 Dolphin/Carrier。
- 核心：**BEAG + Destroyer + Aegis + Dolphin + Carrier + ROBO/FV/GGI/Tanya**；BEAG 是全场唯一可用固定翼（对手无 JUMPJET/ORCA/SHAD/ZEP），专打落单船/矿车/基地；Aegis 400 DPS 对空/拦截导弹，Carrier 射程 25 攻城，Destroyer 反潜/对地。
- 应对：对苏联 Dreadnought 远程，用 Aegis/Carrier 反制并用 BEAG/ROBO 拆岸；对 Typhoon/Sea Scorpion，Destroyer+Carrier+Dolphin 配 BEAG 点杀；对尤里 Boomer（1200HP 单舰）用 Aegis/Carrier 集火 + BEAG，尤里无第二船种，打掉 Boomer 船厂即失去海军。禁区：MTNK/SREF/MGTK 不可造，陆战用 ROBO/FV/GGI/Tanya/BEAG。

### mw（深水炸弹）
- 开局：巨富/无矿工/无精炼厂/矿石不生长 → 直接电厂 → 兵营 → 战车厂（前置已简化，无需 PROC）→ 雷达/GAAIRC → 空指部 BEAG → 高科（GATECH）；超级武器开启（Chrono Sphere/Weather/Chrono Warp），经济无差别。
- 核心：**BEAG + SREF/MGTK + Tanya/BFRT + Carrier/Aegis + CLEG**；BEAG 点杀矿车/超武建筑/落单高科单位，SREF/MGTK 远程推进，Tanya 炸建筑/占油井，Carrier 攻城。
- 应对：尤里 Mastermind/Yuri Prime 心灵控制 + Magnetron/Disk 是最大威胁，优先用 BEAG/CLEG 点杀控制单位，避免坦克集群被 Yuri 控；盟军内战时 Aegis/防空与 BEAG 制空；超武开启下分散基地/关键建筑，防核弹/闪电风暴/心灵控制器。无矿工意味着不能靠矿车经济滚雪球，速战速决或直接攀高科+超武。

## 10. 产物

- `/workspace/work/agents/country/country_analysis.jl`：解析、前置闭包、四模式可造判定、asset_rating、评分、敏感性、细化的完整 Julia 脚本。
- `/workspace/work/agents/country/results.txt`：全量逐行输出（含每国专属资产完整 11 项 Verses、评分中间量、四模式及敏感性表）。
- `/workspace/work/agents/country/findings.md`：本文件。

## 附录 F：工程约束与 Bot 落地（bot 子代理）

# RA Arena Bot 工程约束与落地边界（C++ v2 / 四模式）

来源：`docs/bot-protocol.md`（61 行）、`examples/cpp-sdk/arena.toml`（516 行，完整阅读）、`ini/rulesmd.ini` 与四个模式覆盖 INI（用 `work/RA2.jl` 的 `merge_rules` 核实）、`work/data/types_buildable.csv`（426 行数据）。
Glob 全 `/workspace`：未找到协议中引用的 `cpp-submission.md`、`bot-api.md`、`README.md`、`tests/protocol/view4.json`；仅有 `work/agents/modes/explore_out.txt`（其他子代理的模式差异输出）、`work/data/types_all.csv`、`work/extract.jl`、`clock.py/.clock.json`。本文件自包含。

---

## 1. 协议硬约束（每一条都是 bot 必须满足的边界）

### 1.1 消息与生命周期
- 状态机：启动发送 `BOOT`，只等 `ready` 或 `error`；决策态发送 `BotView` 观测，只等 `act` 或 `error`；`error` 为终态。
- 握手 `ready` 必含 `protocolVersion`；允许字段仅 `type/protocolVersion/name/version/observationFormat/capability`；`ready` ≤ 4096 B。可选能力：`match-info-v1`、`match-info-chunks-v1`（以及二进制选项 `binary_grid/binary_view/binary_veterancy/binary_map_knowledge/binary_superweapon_timers/binary_visuals`）。
- 元数据：`name` 匹配 `^[A-Za-z0-9_-]{1,32}$`；`version` UTF-16 1..64、UTF-8 ≤256、无控制字符。
- 发送用 LF 分隔；接收接受 LF/CRLF；长度不含 LF；stdout 只写协议并刷新；正常 EOF 可退出（pending EOF = `crashed`；未终止行 = `protocol_error`）。
- JSON 深度上限 64；未知观测字段忽略；未知回复字段 = `protocol_error`。

### 1.2 回复 `act` 形状与最大指令
- 允许字段仅 `type,tick,actionId,actionIds,log`；`actionId` 与 `actionIds` **互斥**（同时出现 = `protocol_error`：`both_order_fields`）。
- `actionId=null` = `invalid_action`（`single_null`）；`actionIds=null` = `protocol_error`（`batch_null`）；`actionIds` 非数组 = `protocol_error`（`non_array_batch`）；`actionIds=[]` 或单个 `actionId` 为 wait = 等待（`empty_array`/`single_wait` = wait）。
- 指令数量上限 `maxOrdersPerStep`（正式 128；每步从观测读取，不硬编码）；`tick` 必须等于当前观测的 `tick`（决策序号，不是 `frame`）。
- `log` 必须是 `string[]`，计入 16384 B 回复大小与 CPU；格式错 = `protocol_error:malformed_log`。日志尽量 ≤5 条、每条 ≤120 B 且仅 ASCII。
- 请求 ID：`r:{tick}:{kind}:{actor}`；单元格后缀 `:{x}:{y}`；对象后缀 `:{target}`；超武 actor 是 `type`；总长 ≤96 字符（`request_chars`）。
- 对象别名与动作 ID **仅本观测 tick 有效**（`alias_lifetime=current_tick`）；下一 tick 必须用新观测里的 `actions[].id` 或重新构造参数化请求。不能缓存候选 ID 跨步使用。

### 1.3 动作目录、形状、前置守卫（guard）与通道
候选动作（`candidates`，由本步观测 `actions` 给出合法 ID，一次消耗）：

| 动作 | shape | guard | channel | 说明 |
|---|---|---|---|---|
| `wait` | none | - | none | 空向量/空数组等价等待 |
| `move` | cell | mobile | object | 单位移动 |
| `attack_move` | cell | mobile | object | 移动交战 |
| `harvest` | cell | mobile_sample | object | 矿点须有地形样本/地图 |
| `force_attack` | cell | fire_sample | object | 对地格强制攻击 |
| `attack` | object | fire_enemy | object | 仅敌方目标 |
| `force_attack` | object | fire_visible | object | 仅可见目标 |
| `capture` | object | infantry_capture | object | 工程师占建筑 |
| `engineer_repair` | object | infantry_repair | object | 工程师修建筑 |
| `board` | object | mobile_transport | object | 上运输载具 |
| `repair_vehicle` | object | repair_damaged_vehicle | object | 受损载具进维修厂 |
| `deploy` | self | mobile | object | MCV 展开 |
| `repair` | self | damaged_building | object | 建筑维修 |
| `undeploy` | self | own_building | object | 仅 `mcvRedeploy=true` 的建造厂 |
| `sell` | self | own_building | object | 得 50% 退款（RefundPercent=50%） |
| `produce` | product | offer | category | 仅当类型在本步可提供（资源/前置/access） |
| `hold` | product | queue_active | category | 暂停正在跑的队列 |
| `resume` | product | queue_paused | category | 恢复暂停队列 |
| `cancel` | product | queue_present | category | 取消队列项（退款 50%） |
| `place` | placement | queue_ready | category | 放置已完成建筑 |
| （另见 candidates 中扩展项）`infiltrate`(infantry_enemy_building)、`disguise`(infantry_enemy_infantry)、`sell_wall`(world_cell/sample/wall)、`detonate`(world_target/visible/target)、`unload`(transport)、`stop/scatter/guard/guard_cell/guard_target`、`enter`、`garrison`、`plant_c4`、`recycle`、`power_toggle`、`set_archive` 等 | - | - | - | 以观测 `actions` 实际出现为准 |

参数化动作（`parameterized`，按 actor 能力授权）：`stop/scatter/guard`(self,unit)、`guard_cell`(cell,unit)、`guard_target`(object,unit,own)、`move/attack_move`(cell,unit)、`march/attack_march`(cell,unit,`terrain=sample_or_map`)、`march_path/attack_march_path`(path,unit)、`move_target`(visible)、`attack_move_target`(enemy)、`set_rally`(cell,building)、`primary_factory`(self,building)、`enter`(own_building)、`garrison`(own_or_neutral_building)、`plant_c4`(enemy_building)、`recycle`(own_building)、`power_toggle`(self,building)、`set_archive`(visible,building)。
限制：`set_rally/primary_factory/power_toggle` 等参数化命令仍需 actor 能力匹配；`attack` 只接受敌方，`force_attack` 的 object 形态只接受可见对象；`harvest` 与 `march` 在无地图时必须有地形样本或地图；坐标必须在 0..511；`sell_wall`/`detonate` 目标在对应 `wall`/`target` 通道。

**超武**：`superweapon`，`targets=["none","cell"]`，actor 是 `type`；授权 `superweapons`；通道 `seat`（同一步同一座椅最多一个超武指令？按 batch.superweapon=seat 视为同一通道，避免与其他 seat 通道冲突）。只可发射本席已就绪超武；`superweapons` 列表是就绪候选，`superweaponTimers` 是倒计时；盟友只读，敌方倒计时不能授权发射（`enemySuperweaponTimers` 仅用于威胁预警）。

**批量通道规则**（`actions.batch`）：actor=`object`、世界目标=`target`、世界格=`wall`、超武=`seat`、产品=`category`。同一通道每步只能有一条指令 → 同一单位不能同时 `move` 和 `attack`；同一产品类别不能同时 `produce` 和 `place`/`cancel`/`hold`。批量下令前先在本地模拟通道占用；也可用 `actions.batch` 候选 API 检查；**不能混用** 单个 `actionId` 与 `actionIds` 数组。

### 1.4 观测（BotView）关键字段
- `tick`(决策索引)、`frame`(逻辑帧)、`rally[2]`、`units[]`、`buildings[]`、`enemies[]`、`neutralBuildings[]`、`allies[]`、`players[]`、`actions[]`、`production[]`、`economy{credits,powerOutput,powerDrain}`、`terrain[]`、`exploredTerrain[]`、`superweapons[]`、`superweaponTimers[]`、`enemySuperweaponTimers[]`、`enemyProjectiles[]`、`matchInfo`、`maxOrdersPerStep`（正式 128）。
- `BotUnit`：`id, x, y, category, type, health(0..100), mode, capabilities[], cargo, occupants, capacity, owner, veterancy`。单位/建筑共用此结构；对象 ID 仅本 tick 有效。
- `Production`：`category, type, progress(0..100), state, queued`。`queued` 为排队数量；`state` 用于判断是否空闲/暂停/完成。
- `TerrainCell`：`x,y,kind,gems?,object?,overlay?`；`exploredTerrain` 为 `{y,x,cells}` 行；**地形样本上限 4096**，可能因采样上限缺样；`exploredTerrain=[]` 为空时仍允许 `march` 向未探索地格行军（路径由引擎判定）；地图存在性规则 `sample_or_map`：无地图时动作要求地形样本，有地图时交给引擎。
- 二进制：协商后 `GRID1 {json_bytes} {grid_bytes}\n`，`bounds=[left,top,width,height]`，坐标 u16，`side=512`，`max_samples=4096`，`mask=row_major_lsb`，payload 三段 `flags/object/overlay`；`flags`: kind 占低 4 位（`kind=15`），`has_gems=16`，`gems=32`，`object=64`，`overlay=128`；token 为 `u8` 长度、可打印 ASCII 无空格、≤23 字节、`max_kind=11`。VIEW1..5 为小端 i32、`INT32_MIN` 为空值、符号表首次出现顺序、行数 u16（65535=null，最多 8192 行）；字段布局见 `[view.layout]`。`matchInfo`、非空 `exploredTerrain`、非空超武计时/敌方计时/投射体、trace/disabled/unencodable_grid/wire_too_large 会触发 JSON 回退；解析器必须同时能吃 JSON 与已协商二进制（及 `match-info-chunks-v1`：头 `OBS1 bytes count sha256`，块 `PART1 index raw`，块 2048 B、最多 512 块，先验长度/顺序/SHA-256 再一次性解析 JSON）。
- 限制汇总：观测 ≤ 1,048,576 B；回复（含 log）≤ 16,384 B；ready ≤ 4,096 B；坐标 0..511；`json_depth=64`；`max_types=1024`；增量更新 ≤ 65,536 B。

### 1.5 matchInfo（公开规则/增量恢复）
- 字段：`revision, effectiveFrame, map{name,width,height,coordinates,theater}, mode{domain,id,modeClass,originalRow?}, competitorSeats, role, initialOptions, currentOptions, rulesState, typeRules[], objectiveState, objectives[], stockPrerequisitesMet?, baseRevision?`。
- 交付：显式模式首步给完整 `matchInfo`；无变化可省略。增量 `baseRevision` 必须等于本地缓存版本，`revision` 必须 = `baseRevision+1`；新类型按 code 追加（`append_once`）；房间选项/前置/目标以该次更新为准。实时模式跳步后恢复会发**无 `baseRevision` 的完整快照**（可跨版本号）→ 直接替换全部缓存；遇无基线增量仍须拒绝；**换局清空缓存**。`effectiveFrame` = 本次观测帧。
- `PublicTypeRule`：`code, access(allowed|banned|unknown), price(基础信用点), buildFrames(基础逻辑帧), prerequisites[], factories[], power, techLevel, startingUnit, buildLimit, capabilities[]`。`access_scope=base_tech_vs_room_limit`；`prerequisites_scope=stock_types_own_buildings`；`stock_types` 仅 12 个（ADOG,CARRIER,DEST,DOG,E1,E2,GGI,HTNK,INIT,LTNK,MTNK,ORCA）。`rulesState=unknown|partial|complete`；`objectiveState=none|unknown|unpublished|available`，目标 `deadlineFrame` 可用。`access=unknown` 时**不得**当作 allowed 强造，优先保守/复核；`banned` 永不生产。

### 1.6 计时、资源与裁定
- 启动：10 s 墙钟（装载/握手/指纹，不计每步 CPU）。
- CPU：600 ms/步（`cpu_limit`）；采样包含解析、策略、序列化、日志；**若同一步已测得 CPU 超限，即使收到错误回复也按 `cpu_limit` 裁定**。
- 锁步墙钟：软 2000 ms（首步 4000 ms）、硬 10000 ms；合法但超软墙钟记 `platform_stall`，超整轮停顿容许次数或触硬墙钟判无效。
- **即时期限（VERA）：`intervalFrames×22 ms = 16×22 = 352 ms`**。逾期回 `WAIT`、丢弃晚到回复/故障；CnCNet 不适用此期限。因此虽然 CPU 预算 600 ms，对局延迟目标应压到 **≤300 ms 墙钟**（留 ≥50 ms 余量）。
- 进程沙箱：cgroup `pids.max=1`（**禁止线程与子进程**，线程也计入 pids）、`memory.max≈256 MiB`、禁 swap、`RLIMIT_CORE=0`、`RLIMIT_STACK=8 MiB`、`RLIMIT_FSIZE=0`（**不能写任何文件**）、席位目录只读、可选空网络、结束时整组清理。
- 错误类别：`runtime_error, timeout, cpu_limit, invalid_action, protocol_error, crashed`。

### 1.7 invalid_action / protocol_error 必须避免清单
`invalid_action`（本步授权/通道/数量类）：
- `wrong_tick`：`act.tick` 与当前 `BotView.tick` 不一致（跨步/用 frame 冒充）。
- `too_many`：本步指令数 > `maxOrdersPerStep`（观测值，正式 128）。
- `missing_order` / `non_string_order` / `single_null`：单指令缺失、非字符串、`actionId:null`。
- `array_wait`：数组里包含 `wait`/空占位。
- `unauthorized`：用了过期/非本步候选 ID；参数化动作 actor 不具备能力；超武未就绪/无 `superweapons` 授权/属于盟友；对象不可见或目标关系不符（非 own/enemy/visible/neutral 对应）；动作 guard 不满足（如无样本 `harvest`、非 mobile `move`、非 own_building `sell`/`undeploy`、未受损 `repair`、队列无项 `cancel`、未 ready `place`、非 offer 的 `produce`）。
- `duplicate_channel`：同一 object/category/wall/target/seat 通道同一步出现多条指令（如同单位 move+attack；同类别 produce+place）。
`protocol_error`（字段组合/格式类，常直接终止）：
- `both_order_fields`：同时给 `actionId` 与 `actionIds`。
- `non_array_batch`：`actionIds` 不是数组。
- `batch_null`：`actionIds:null`。
- `malformed_log`：`log` 不是字符串数组、含非法格式/超限。
- 回复出现未知字段、未终止行、非法 UTF-8/JSON。
Bot 硬性守则：每步只从**本步** `actions` 或参数化构造器取 ID；一个通道只发一条；本地计数 ≤ min(128, `maxOrdersPerStep`)；`tick` 原样回填；单条 `actionId`（绝不混用）；`log` 置空数组或短 ASCII；坐标 clamp 到 `[0, min(511, map.w-1)]` 等；回复 JSON 只写允许字段；所有 ID 请求长度校验 ≤96。

---

## 2. 模式识别：启动读取 matchInfo → 选择策略配置

### 2.1 已知正式模式（`matchInfo.mode.id`）
| id | modeClass/地图 | 关键规则事实（RA2.jl 核实） | 策略取向 |
|---|---|---|---|
| `yr:battle` | XMP32S8 冰天雪地 | 标准全科技；buildable=125；GAPOWR 800/453.6f、GAREFN 2000/1134f、GAWEAP 2000/1134f、HARV 1400/793.8f | 标准经济→科技→混合兵种；全图控制 |
| `yr:meatgrind` | TOUROFEGYPT 埃及之旅 | 大量高科技/空军/海军/超武 `TechLevel=11` 不可造；AMCV/SMCV=11（只能在开局拥有 MCV，不能补造）；APOC/V3/BORIS/TESLA/GATECH/NATECH 等禁用；buildable=80；矿车/精炼厂可用；地面肉搏 | 保建造厂（不可补 MCV）；重装/炮兵/步兵海；油井；不投资海军/高科 |
| `yr:navalwar` | XTsunami 海啸 | 海军建筑/舰船可造（GAYARD/NAYARD/YAYARD，DEST/SUB/AEGIS/CARRIER/DLPH 等）；MTNK/HTNK/LTNK/APOC/V3/空军/超武 TechLevel=11；buildable=102 | 抢水域、船厂与船坞前置；海军制海+岸防；陆战只作辅助/占点 |
| `yr:megawealth` | XMP10S4 深水炸弹 | **HARV/CMIN/SMIN 与 GAREFN/NAREFN/YAREFN 全部 TechLevel=11（无矿车/精炼厂）**；`Riparius/Cruentus/Vinifera Growth/Spread=0`；GAWEAP 前置改为 GAPILE+GACNST（无 PROC）；buildable=118 | 收入依赖开局资金+油井（CAOILD：启动 1000，每 100 帧 +20）+可能中立建筑；工程师/油井优先，快速转军工；不要尝试造矿车/精炼厂 |

其余公共值：开局 `startingCredits=10000, unitCount=0, bases=true, techLevel=10, shortGame=true, superWeapons=true, mcvRedeploy=true, crates=false`（以 `initialOptions` 实时读取；`currentOptions` 可能被房间改动）。`shortGame=true`：最后一个建筑被毁即淘汰；`mcvRedeploy=true` 允许 `undeploy` 打包建造厂转移。

### 2.2 启动伪代码
```
on_first_observation(v):
    if v.matchInfo is null: request/wait; use safe default profile "battle_safe"
    mi = v.matchInfo
    if mi.baseRevision == null: cache = clone(mi)          # 完整快照替换
    elif mi.baseRevision == cache.revision and mi.revision == cache.revision+1:
        cache = merge_incremental(cache, mi)             # append-once typeRules
    else: reject incremental; do not mutate cache; request next full snapshot
    if mi.role/seat changed: cache.clear()
    key = mi.mode.id                                   # yr:battle / yr:meatgrind / yr:navalwar / yr:megawealth
    profile = PROFILES.get(key, PROFILES["battle_safe"])
    profile.apply(mi.initialOptions)                   # credits/bases/techLevel/shortGame/superWeapons/mcvRedeploy
    profile.apply(mi.currentOptions)                   # 动态开关
    rules = index_by_code(cache.typeRules)             # code -> rule; max 1024
    can_build(code) = rules[code].access=="allowed"
                      and prerequisites_satisfied(rules[code], own_buildings)
                      and techLevel_ok(rules[code])
                      and buildLimit_ok(rules[code])
    calibrate_build_frames(rules)                       # buildFrames 权威，见 2.3
```
`rulesState=="partial"` 时新增类型可能尚未到齐：仅用已知 allowed 且 `price/buildFrames` 非空的项；`access=="unknown"` 不投产；`banned` 从候选表剔除。每次 matchInfo 更新后重建本地候选表；换局/进程重启必须全清（无状态）。

### 2.3 建造时间建模与运行时校准
- 报告公式：`T_frames = κ × Cost × BTM`，κ=0.567（`work/RA2.jl` 的 `KAPPA=0.9*0.7*900/1000`；`BuildSpeed=0.7`），κ 不确定区间 **0.51~0.63**。用于无 `buildFrames` 时的先验/规划；样例（battle，BTM=1）：GAPOWR 453.6 f≈30.2 s、GAPILE 283.5 f≈18.9 s、GAREFN/GAWEAP/GATECH 1134 f≈75.6 s、AMCV 1701 f≈113.4 s、HARV 793.8 f≈52.9 s、MTNK 595.3 f（BTM=1.5）、HTNK 663.4 f（BTM=1.3）、ATESLA/TESLA 850.5 f、NAMISL 2835 f≈189 s。`MultipleFactory=0.8` 为累计折扣（第 2 座 0.8、第 3 座 0.64…）。
- 运行时以 `typeRules[code].buildFrames`（基础逻辑帧，权威）为准；多工厂时 `effective = buildFrames × 0.8^(factory_count-1)`；若观测到实际 `effective` 与 `buildFrames×0.8^n` 偏差 >15%，进入校准：记录一两个完整生产周期的 `Δprogress/Δframe`，回写 `frame_per_cost_btm` 与工厂/电力修正因子；κ 先验仅用于初始开局排序，校准后不再使用。
- `price` 是基础信用点；`RefundPercent=50%`；`eco` 核实：矿 25、宝石 50、矿车容量 HARV=40 bales/CMIN=20、Growth/Spread=0.06（megawealth=0）、油井 `ProduceCashStartup=1000/Amount=20/Delay=100`、`MultipleFactory=0.8`。经济预算按净现金流（矿车往返 + 油井）滚动 60 s。

---

## 3. 决策周期、CPU/内存与无状态落地

### 3.1 时序
- 15 逻辑帧/秒；每 16 帧一次决策 → 1.067 s 游戏时间/步，0.067 s 经济/移动推进忽略。决策 `tick` 与逻辑 `frame` 不同步（`frame ≈ 16×tick + offset`）。
- 墙钟双约束：CPU 600 ms/步；**VERA 即时截止 352 ms**（逾期=WAIT）。设计目标：整步端到端 **≤300 ms**，CPU p99 **≤300 ms**；软墙钟 2000 ms 只作极端兜底，不可依赖；首步 4000 ms 但同样建议 ≤500 ms（含初始化/快照）。
- 预算分配（600 ms CPU 硬限内，同时满足 352 ms 墙钟）：读/解析观测 JSON 或 VIEW **≤40 ms**（1 MiB 上限；预分配缓冲、零拷贝/手写解析）；状态更新+规则/matchInfo 增量 **≤30 ms**；策略/寻路/分配 **≤180 ms**（超时熔断）；序列化+校验 **≤30 ms**；log/IO **≤10 ms**；**保留 ≥110 ms 余量**。本地看门狗：`t≈250 ms` 强制结束策略，输出“上一步预计算的保守指令/等待”；`>300 ms` 直接发空数组等待，避免逾期/CPU 超限。
- 不用多线程（`pids.max=1`）；不用子进程；不写文件/不建缓存文件（`RLIMIT_FSIZE=0`、只读目录、每局独立沙箱）；随机数用进程内固定种子 + tick 派生（可复现）。

### 3.2 256 MiB 内存下的数据结构
- 地图上界 512×512=262,144 格。预分配静态数组：`uint8 kind[262144]`、`uint8 flags[262144]`、`uint32 obj_token[262144]`（小整数 intern 表，存 object/overlay token，字符串表 ≤4096 项、每项 ≤24 B）、`bitset explored/visible/ore/gem/water`（各 32 KiB）；探索增量按 `exploredTerrain` 行位图与 `terrain` 样本更新。不要用逐格 `std::string`/`unordered_map`。
- 单位/建筑：池化 `Slot{id,gen,type,x,y,hp,mode,cargo,capabilities bitmask,last_seen_tick}`；按 `id` 字符串查槽用开放寻址哈希（token 化，避免每步分配）；槽位只在本步重建关键字段，不整体拷贝旧观测。对象 ID 仅本 tick 有效 → 保留 `type+x+y` 作为跨步追踪键，不跨 tick 复用 action ID。
- 观测缓冲：单个 ≤1 MiB 复用 `std::vector<char>`；解析直接写池；next/prev 观测不双份常驻（或只保留小型摘要：建筑/单位/敌人位置计数、己方 HP 历史）。单位数/建筑数不设硬上限，但预分配常见规模（如 512 槽）并动态扩容；超出时丢弃低价值（远距离敌人）细节而非崩。
- `production` 每类 ≤1 项 + `queued`；`actions` 候选只留 ≤256 条并立即转成参数化请求；`typeRules` 固定数组 1024 项、每项 price/buildFrames/access/prereq 小数组；`matchInfo` 缓存仅一份，增量 append，完整快照原地替换并释放旧；`terrain` 样本每次最多 4096 项，边解析边合并进格数组，不保留原始样本数组。
- 序列化：复用 ≤16 KiB 输出缓冲；最多 128 条指令；请求 ID 现场拼接不缓存字符串；不要用递归 >64 层、不要大 `std::map`/`unordered_map<string,...>` 频繁重排；关闭 iostream 同步，手写整数/字符串序列化以压 CPU。

### 3.3 无状态与 matchInfo 快照处理
- 所有记忆仅在进程内存；每局是全新进程/全新沙箱；**禁止**跨局/跨步读写任何文件或网络；不要依赖启动时随构建带入的“上次对局统计”。同一局内可用历史观测做启发式追踪（建筑 HP 下降、敌人位置记忆、矿点记忆），但换局/收到无 `baseRevision` 完整快照/role/seat 变化时清空所有规则与策略缓存（策略内存记忆也应在新局首步重置）。
- 增量处理检查点：`baseRevision==cache.revision && revision==cache.revision+1` 才应用；否则拒绝并等完整快照；任何缺失基线不得猜；类型按 code 只追加一次；`price/buildFrames` 等以最新更新为准；`objectives`/`currentOptions` 以更新为准；`effectiveFrame` 用于校验观测帧一致。
- 分块观测：收到 `OBS1` 串联 `PART1`，校验字节数、序号连续、SHA-256、总长 ≤1 MiB；任一步失败视为协议错误/不把部分数据当规则（不调用策略）；只有完整校验后解析一次 JSON。

---

## 4. 四模式“策略状态机”落地建议

### 4.1 通用顶层状态机
`BOOT → CALIBRATE(读 matchInfo/初始观测、选 profile、建基线地图/矿点/油井假设) → OPENING(建造序列执行) → ECON(矿车/油井/扩张) → TECH/DEFEND → PRESSURE/ATTACK → ENDGAME(短局斩首/守最后建筑)`；每个决策帧顺序：
1. 更新观测/规则/记忆（单位归属、HP 差分、敌人聚类、生产状态、计时器）。
2. 生产与建造：`production` 空闲且队列未满 → 按 profile 下一项 `produce`（每类一条全用 channel=category）；需攒钱/紧急防御时 `hold` 当前项，条件满足 `resume`；已完成且 `queue_ready` → 找合法放置格 `place`；不要 `produce` 已有排队项；`buildLimit`（如超武/建限 1）和 `access` 先查。
3. 资源：矿车分配（见 4.2）、工程师/油井（4.3）、电力守卫：任何建造/超武动作前检查 `powerOutput - powerDrain + next.power >= 0`（至少不长期负电；低电时 `power_toggle` 关雷达/超武或先补电厂）。
4. 军事：防御触发（4.4）、侦察（4.5）、进攻/超武（4.6）。
5. 每通道去重、总数截断到 `maxOrdersPerStep`、坐标 clamp、按预算熔断输出。

建造序列执行器伪代码：
```
next = profile.build_order.first_item_ready(own, rules, credits)
if plan_hold and not emergency and production[cat].state active: emit hold(cat)
elif production[cat] idle and can_build(next): emit produce(cat,next)
elif queue_ready and placement_cell(): emit place(cat, cell)
elif production[cat] active and not plan_hold: ensure not paused (resume if paused)
```
放置格搜索：以建造厂为原点、半径递增螺旋，检查地图边界、地形样本/exploredTerrain 可建性、与己方建筑/单位重叠、矿/油井避让、离矿距离；无样本格先用 `exploredTerrain` 已知格并把间距留足，无法确认则把建造厂附近高优先级格作为候选（引擎最终判定）。电力/前置/`factories` 用 `typeRules` + 自方 `buildings` 动态计算，不写死阵营科技树；`primary_factory` 仅在多工厂且需指定主厂时用。

### 4.2 矿车管理
- 编队：每座精炼厂配 1–2 辆矿车（HARV 容量 40、CMIN 20；以观测 `capacity/cargo` 为准）；`cargo` 满或接近容量→回最近己方精炼厂（`move`/`harvest` 到矿点由 `terrain` 的 `gems/kind/overlay` 识别，`harvest` 需 `mobile_sample`，无样本先用 `move` 探测/等样本/`march` 到已知矿带）。
- 每 step：`mobile` 且非维修中的矿车若 `cargo==0` 或无矿目标 → 分配最近己方控制矿格（距离+拥挤惩罚）；`cargo≥capacity` → 回厂；HP<40% 且有维修厂 → `repair_vehicle`；敌人在 6–8 格内 → `scatter`/`move` 撤退回厂；不把矿车编入 attack_move。
- 扩张：矿点耗尽/拥挤/敌人压制时按 profile 补精炼厂/矿车（megawealth 无矿车，跳过该子系统并重分配预算到油井/军工）。
- 记忆：矿点是“已知资源格”而非对象 ID；用 512×512 位图+样本；每步仅重算矿车附近局部；按 `production`/`economy` 估算矿车往返周期（约 `2×距离/speed`，speed HARV=4 格/帧）以检测卡死（>N 步 `cargo` 不变则重发 `harvest`/`move`）。

### 4.3 油井工程师（中立建筑）
- 目标：`neutralBuildings` 中 `type=CAOILD`（或 `capabilities` 提示可占领）及有战略价值的中立建筑。`capture` 仅 `infantry_capture` 单位（工程师 E1? 工程师 code 以观测 `type/capabilities` 为准），前置 `barracks` 生产；每井先派 1 工程师，路径避开敌火，必要时 `move` 绕行/分段 `march`（有样本或地图）。
- 收益：RA2.jl 核实 `CAOILD` `ProduceCashStartup=1000`、`ProduceCashAmount=20`、`ProduceCashDelay=100` 帧（≈3 信用点/秒/井）；开局 1000 启动金对回收成本重要。megawealth 无精炼厂/矿车、矿石不生长，**油井是主要持续现金流**，优先级 > 首波进攻；其他模式可选 1–2 井作为扩张收益。
- 守卫：工程师接近前先 `attack_move`/`guard` 清附近敌人；占领后若井旁有敌，建防御（pillbox/flak，500/283.5f）或用己方单位 `guard_cell`；`engineer_repair` 只对受损建筑；不要用 `capture` 点己方建筑。

### 4.4 防御触发与短局/重部署
- 触发条件（本地记忆）：任一己方建筑 HP 较上步下降；或 `enemies` 距己方建造厂/关键建筑 < 阈值（例：步兵/狗 6 格、坦克 10 格、空军按地图）；或 `economy` 骤降/矿车死亡；或敌方超武计时 < X 秒。
- 响应：矿车撤退；附近战斗单位 `attack_move` 到威胁点或 `guard_cell`；步兵近战 `scatter` 防溅射；受损建筑 `repair`（`damaged_building` guard）；关键建筑 HP 低且敌众我寡、`mcvRedeploy=true` → `undeploy` 打包建造厂并 `move` 到后方/隐蔽处，再 `deploy`；`shortGame=true` 时**永远保留至少一个建筑/备用建造厂**，不要把最后一个建筑卖了或全打包暴露；敌方最后一建筑被毁即胜 → 侦察定位、优先拆敌方建造厂/最后建筑。
- 若 `mcvRedeploy=false`（非正式或选项变化）：只修不打包，强化静态防御与基地内线；`repair`/`sell` 遵循 own_building/damaged_building guard。

### 4.5 地图未知（无地图文件）时的开局鲁棒性
- 协议规则：`exploredTerrain` 无地图时是唯一地图存在性依据；`terrain` 样本上限 4096 且可能缺样；`march`/`attack_march` 可用样本或地图；`exploredTerrain=[]` 时仍可向未探索格行军但路径由引擎判定。因此**不要假设固定矿位/油井坐标/道路**。
- 启动策略：从 `units/buildings` 自身位置建局部坐标系；用 `terrain` 样本 + `exploredTerrain` 位图增量建“可走/不可走/水域/矿（`kind/gems/overlay`）/建筑占位”位图；用 `neutralBuildings` 直接找油井；用 `enemies` 与 `exploredTerrain` 边界确定侦察方向；以建造厂为中心做同心螺旋/放射搜索（先近后远）并给 `move/attack_move` 分配不同扇区；找不到矿时优先 `explore` + 保持矿车/经济不空转；找不到水（navalwar）时沿样本 `kind`/邻接探索海岸线，船厂 placement 只选已采样且邻水的可建格，失败则继续探索后重试而不是反复 `place` 同一格。
- 采样缺口的处理：对 `harvest`/`place`/`march` 的目标格若当前无样本，先将其列入“待探测”队列，用可移动单位 `move` 或 `march`（引擎判定）接近以触发新样本；不要对无样本格反复发同一 `harvest`（会 `unauthorized`/guard 失败）→ 计入无效动作预算并熔断。
- 鲁棒性检查：任何假设（矿位、油井、水域、敌方基地方位）都必须带“观测确认”标志；未确认的坐标不得作为 `attack`/`capture` 对象目标，只能作为 `move/attack_move` 地格；所有坐标 clamp 到地图 bounds 与 0..511。

### 4.6 侦察、进攻时机与超武
- 侦察：开局 1–2 名廉价单位（狗/步兵/飞机视 access）按扇区 `attack_move`/`march` 探图；每 N 步更新 `exploredTerrain` 差分；发现敌方矿车/建造厂/油井即加入目标表（仅当前 tick observable 时用 `attack`/`force_attack` object；不可见目标用最后已知位置 `attack_move` 地格）。`shortGame` 下必须持续找敌方剩余建筑，避免“看不见就以为赢”。
- 进攻时机：profile 目标兵力/科技达标（例：battle 2 矿车+2 精炼+战车工厂后 4–6 坦克+1 防空；meatgrind 地面 8+ 坦克/远程拆房；navalwar 2–3 舰+反潜/防空；megawealth 首波在油井现金流稳定/军工就绪后）+ 敌方主力位置已知 + 己方基地有防守余量；用 `attack_move` 集结，接敌后 `attack` 集火高价值/高威胁（矿车、建造厂、防空、超武建筑），脆皮远程单位保持距离；`force_attack` 仅对可见对象或已知地格（避免打空气浪费）。
- 超武计时：每步读 `superweaponTimers`（`framesRemaining`, `state`），`superweapons` 给出可发射候选；`state` 就绪且目标价值高（敌军集群/敌方建造厂/敌方超武/最后一建筑）→ 用 `superweapon`（`targets none|cell`，actor=type，seat 通道）；`framesRemaining` 用于提前预留下一步与保护目标；`enemySuperweaponTimers` 的 `displaySecondsRemaining` 仅作敌方威胁倒计时：<预警阈值则分散单位、修关键建筑、优先斩首/干扰、或在建筑上留修复金；绝不能用它授权发射或读取盟友机密。`superWeapons=false` 或 `typeRules` 中相关建筑 `access!=allowed`（如 meatgrind/naval 的高科超武多为 TechLevel=11）→ 关闭超武分支，不浪费建造序列。

### 4.7 分模式 profile 检查表
- **battle**：标准开局（电厂→兵营→矿厂→战车厂→雷达/高科）；矿车 2–4；油井 1–2（可选）；保持兵力/科技平衡；超武视 `access` 决定；防偷家。
- **meatgrind**：忽略海军/空军/高科/超武（`TechLevel=11` 不可造）；保护唯一建造厂（不能补 AMCV/SMCV）；电厂→兵营→矿厂→战车厂→维修厂→雷达；大量地面坦克/步兵混合；油井工程师优先；以拆建筑/歼灭有生力量取胜。
- **navalwar**：先确保矿厂/电厂→船厂（GAYARD 前置 PROC+POWER+GACNST；NAYARD 前置 PROC+POWER+NACNST；YAYARD 同理）→雷达/海防；探明海岸线并用 `place` 船厂；生产 DEST/SUB/AEGIS/DLPH/CARRIER 等（以 `typeRules.access` 为准）；地面坦克多被禁用，基地防守靠防空/岸防与少量步兵；矿车保持但优先保船厂。
- **megawealth**：不造矿车/精炼厂（全 `TechLevel=11`）；开局现金 10000 + 油井（1000+20/100f）滚动；工程师尽早占井，战车厂前置为兵营+建造厂（无 PROC）可早开；矿石不生长，别等矿；中期靠军工/科技压制与拆建筑（shortGame）；防敌方工程师抢井。

---

## 5. 验收检查点（可直接做自测脚本/门禁）
1. **握手/大小**：10 s 内发 `ready`，含 `protocolVersion`，≤4096 B；name/version 符合元数据；EOF 正常退出；任何回复无未知字段。
2. **协议拒绝样例**：故意构造 `both_order_fields`、`single_null`、`batch_null`、`array_wait`、`wrong_tick`、`too_many(129)`、`duplicate_channel`（同 unit move+attack）、`malformed_log`、过期 actionId、坏坐标(512) → 确认分类与“绝不再犯”断言；生产路径永不触发。
3. **计时**：本地统计 p99 端到端 ≤300 ms、CPU ≤300 ms（硬上限 600 ms/352 ms 不触线）；解析 1 MiB 观测 ≤40 ms；启动 ≤10 s；首步含初始化 ≤500 ms。
4. **内存/沙箱**：单进程、无线程/子进程；RSS ≤180 MiB（上限 256 MiB）；无文件写入（FSIZE=0 下不崩溃）；无网络；日志 ≤5 条且回复 ≤16 KiB。
5. **无状态**：每局冷启动从零；换局清空 matchInfo/策略记忆；不依赖任何磁盘缓存；增量 `baseRevision` 错误/缺失时拒绝并等完整快照；完整快照替换、类型 append-once、未知/部分规则保守处理；分块观测校验长度/序号/SHA-256。
6. **模式识别**：四个 `mode.id` 均选到对应 profile；`initialOptions/currentOptions` 生效（尤其 `shortGame/mcvRedeploy/superWeapons/bases/techLevel/startingCredits`）；`access=banned/unknown` 永不生产；`buildFrames` 校准在 1–2 个生产周期内收敛且误差 <15%。
7. **策略不变量**：每步生产队列尽量满载（无空闲可造项）；电力不为负；矿车/油井/工程师/侦察均有分配；`shortGame` 下始终保留最后建筑/备用建造厂，`mcvRedeploy=true` 时受威胁会打包转移；发现无地图时只对已确认目标用 object 指令，无样本格先探索再下令。
8. **日志/可观测**：每步输出内部计数（指令数、通道占用、决策时延、模式、阶段、油井/矿车/生产状态）到内存 trace（非文件）；`log` 只带必要短字符串，保证超时前最迟 250 ms 熔断输出保守动作。

## 附录 G：共享 Julia 解析模块 RA2.jl 源码

```julia
# RA2/YR rules parser + helper models (Julia 1.11). Shared by all simulation scripts.
module RA2

const ROOT = "/workspace"
const MODE_FILES = Dict(
    "battle" => "ini/MPBattleMD.ini",
    "meat"   => "ini/MPMeatMD.ini",
    "naval"  => "ini/MPNavalMD.ini",
    "mw"     => "ini/MPMWMD.ini",
)

# ---------- INI parsing ----------
export parse_ini, merge_rules, getv, hasv, seclist, verses, ARMORS, Weapon, Type, weapon, gettype,
       alltypes, eco, buildframes, BUILD_SPEED, KAPPA, MODE_FILES, ROOT, typelist, NOWEAP
function parse_ini(path)
    d = Dict{String,Dict{String,Vector{String}}}()
    open(path, "r") do io
        sec = nothing
        for raw in eachline(io)
            line = strip(replace(raw, "\r" => ""))
            (isempty(line) || startswith(line, ";") || startswith(line, "//")) && continue
            if startswith(line, "[")
                name = lowercase(strip(split(line, ']')[1][2:end]))
                sec = get!(d, name, Dict{String,Vector{String}}())
                continue
            end
            sec === nothing && continue
            occursin("=", line) || continue
            k, v = split(line, "="; limit = 2)
            k = lowercase(strip(k)); v = strip(v)
            i = findfirst(';', v)
            i === nothing || (v = strip(v[1:prevind(v, i)]))
            push!(get!(sec, k, String[]), v)
        end
    end
    d
end

function merge_rules(mode::AbstractString)
    R = parse_ini(joinpath(ROOT, "ini/rulesmd.ini"))
    if haskey(MODE_FILES, mode)
        o = parse_ini(joinpath(ROOT, MODE_FILES[mode]))
        for (s, kv) in o, (k, vs) in kv
            sec = get!(R, s, Dict{String,Vector{String}}())
            sec[k] = vs
        end
    end
    R
end

getv(R, sec, key, default = "") = (s = get(R, lowercase(sec), nothing); s === nothing && return default; v = get(s, lowercase(key), nothing); v === nothing ? default : v[end])
hasv(R, sec, key) = (s = get(R, lowercase(sec), nothing); s !== nothing && haskey(s, lowercase(key)))
seclist(R, sec, key) = (s = get(R, lowercase(sec), nothing); s === nothing ? String[] : get(s, lowercase(key), String[]))

const ARMORS = ["none","flak","plate","wood","light","heavy","steel","concrete","special_1","special_2","special_3"]
function verses(R, wh)
    raw = getv(R, wh, "Verses", "")
    isempty(raw) && return fill(1.0, 11)
    vals = split(raw, ",")
    [parse(Float64, strip(v, [' ', '%'])) / 100 for v in vals]
end

# ---------- type registry ----------
function typelist(R, list)
    out = String[]
    i = 1
    while true
        v = getv(R, list, string(i), "")
        isempty(v) && (i > 400 && break)
        isempty(v) || push!(out, v)
        i += 1
        i > 600 && break
    end
    out
end

struct Weapon
    id::String; damage::Float64; rof::Float64; range::Float64; burst::Int; warhead::String; projectile::String
    verses::Vector{Float64}; ambient::Float64; cellspread::Float64
end
const NOWEAP = Weapon("none", 0, 100, 0, 1, "SA", "", fill(0.0, 11), 0, 0)

function weapon(R, id)
    (id === nothing || isempty(id) || lowercase(id) == "none") && return NOWEAP
    haskey(R, lowercase(id)) || return NOWEAP
    wh = getv(R, id, "Warhead", "SA")
    burst = something(tryparse(Int, getv(R, id, "Burst", "1")), 1)
    vs = verses(R, wh)
    Weapon(id, something(tryparse(Float64, getv(R, id, "Damage", "0")), 0.0),
           something(tryparse(Float64, getv(R, id, "ROF", "60")), 60.0),
           something(tryparse(Float64, getv(R, id, "Range", "5")), 5.0), burst, wh,
           getv(R, id, "Projectile", ""), vs,
           something(tryparse(Float64, getv(R, id, "AmbientDamage", "0")), 0.0),
           something(tryparse(Float64, getv(R, id, "CellSpread", "0")), 0.0))
end

struct Type
    id::String; name::String; kind::String; cost::Int; strength::Float64; armor::String
    speed::Float64; prereq::Vector{String}; factory::String; owner::Vector{String}; techlevel::Int
    primary::Weapon; secondary::Weapon; eliteprimary::Weapon; btm::Float64; power::Int
    naval::Bool; buildcat::String; buildlimit::Int
end

const BUILD_SPEED = 0.7   # minutes per 1000 credits
const KAPPA = 0.9 * 0.7 * 900 / 1000  # frames per credit, incl. engine 0.9 factor (uncertain; see report)

function buildframes(t::Type)
    t.cost <= 0 && return 0.0
    KAPPA * t.cost * t.btm
end

function gettype(R, id, kind)
    s = lowercase(id)
    haskey(R, s) || return nothing
    num(x, d) = something(tryparse(Float64, getv(R, s, x, "")), d)
    p = weapon(R, getv(R, s, "Primary", "none"))
    sec = weapon(R, getv(R, s, "Secondary", "none"))
    ep = weapon(R, getv(R, s, "ElitePrimary", getv(R, s, "Primary", "none")))
    Type(id, getv(R, s, "Name", id), kind,
         Int(num("Cost", 0)), num("Strength", 0), lowercase(getv(R, s, "Armor", "none")),
         num("Speed", 0), filter(!isempty, split(getv(R, s, "Prerequisite", ""), ',')),
         getv(R, s, "Factory", ""), split(getv(R, s, "Owner", ""), ','),
         Int(num("TechLevel", 1)), p, sec, ep, num("BuildTimeMultiplier", 1.0),
         Int(num("Power", 0)), lowercase(getv(R, s, "Naval", "no")) == "yes",
         getv(R, s, "BuildCat", ""), Int(num("BuildLimit", -1)))
end

function alltypes(R)
    out = Type[]
    for (list, kind) in (("InfantryTypes", "infantry"), ("VehicleTypes", "vehicle"), ("AircraftTypes", "aircraft"), ("BuildingTypes", "building"))
        for id in typelist(R, list)
            t = gettype(R, id, kind)
            t === nothing || push!(out, t)
        end
    end
    out
end

# ---------- economy constants ----------
function eco(R)
    (ore = parse(Float64, getv(R, "Riparius", "Value", "25")),
     gem = parse(Float64, getv(R, "Cruentus", "Value", "50")),
     growth = parse(Float64, getv(R, "Riparius", "GrowthPercentage", ".06")),
     spread = parse(Float64, getv(R, "Riparius", "SpreadPercentage", ".06")),
     growthrate_min = parse(Float64, getv(R, "General", "GrowthRate", "5")),
     warminer_storage = parse(Int, getv(R, "HARV", "Storage", "40")),
     chronominer_storage = parse(Int, getv(R, "CMIN", "Storage", "20")),
     derrick_startup = parse(Int, getv(R, "CAOILD", "ProduceCashStartup", "1000")),
     derrick_amount = parse(Int, getv(R, "CAOILD", "ProduceCashAmount", "20")),
     derrick_delay = parse(Int, getv(R, "CAOILD", "ProduceCashDelay", "100")),
     multiple_factory = parse(Float64, getv(R, "General", "MultipleFactory", "0.8")),
     refund = parse(Float64, strip(getv(R, "General", "RefundPercent", "50%"), '%')) / 100)
end

end # module
```
