# RA Arena 第二赛季准备阶段：四模式规则建模、国家选择与韩国 bot 开发指南

**结论先行：选择国家索引 `1`（`Alliance` / 韩国）。**  
选择韩国的核心原因不是“韩国经济加成”（本 rules 中各国 `Cost/Armor/Firepower` 等国家乘数均被注释掉，实际为 1.0），而是 **`[BEAG]` Black Eagle 是唯一在四种模式中均未被禁用、且在生死斗/海战中成为唯一可用固定翼攻击机的国家特色单位**。它同时满足：

- `BEAG` 在标准、生死斗、海战、巨富四模式 `TechLevel=3`，`Prerequisite=RADAR`，`RequiredHouses=Alliance`，四模式均可达。
- 生死斗禁用了 `[ORCA]`、`[JUMPJET]`、`[ZEP]` 等，但**没有**禁用 `[BEAG]`、`[GAAIRC]`；海战禁用了 `[ORCA]`、`[SHAD]`、`[ZEP]`、`[JUMPJET]`、`[DISK]`、`[SCHP]`，同样**没有**禁用 `[BEAG]`。
- 韩国首架 `BEAG` 最早完成时间：标准/生死斗/海战约 **210.0 s**，巨富约 **147.0 s**；早于德国 `TNKD`（302.4/218.4 s）、俄国 `TTNK`（316.7/232.7 s）、利比亚 `DTRUCK`（319.2/235.2 s）和尤里 `YURIPR`（417.9/344.4 s），也早于敌方第一辆 Rhino（约 263.3 s）或 Grizzly（约 266.7 s）。
- 韩国失去的 `ORCA` 本来就被 `ForbiddenHouses=Alliance` 禁止；而 `BEAG` 与 `ORCA` 同为 1200 信用点、同 `Ammo=1`、同机场再装填，但 `BEAG` 单发 **200** 伤害、**200** HP，严格优于 `ORCA` 的 150 伤害、150 HP。
- 巨富模式无矿石、无矿厂，韩国可在 **147.0 s** 用 `BEAG` 形成第一支机动打击力量，且不依赖矿厂；标准/海战/生死斗则用 `GAAIRC` 同时获得雷达、防空指挥和 `BEAG` 生产线。

**必须诚实说明的边界：** 生死斗保留 `BEAG/SHAD/GAAIRC` 与“纯地面消耗战”的文字描述不一致，可能是原版规则的漏项。本报告按任务要求以提供的 INI 合并结果为准；实际 bot 应在首步读取 `matchInfo.typeRules`，若 `BEAG.access` 为 `banned`，则启用“韩国标准盟军地面方案”（Grizzly + GGI/IFV + 防空），但国家仍按本阶段选择为韩国（`sides: [1]`）。此外，`BEAG` 被 `Patriot/Flak/Aegis/Sea Scorpion` 等专用防空严重克制，不能无脑叠黑鹰。

---

## 1. 输入、固定参数与假设

### 1.1 规则文件与数据来源

本报告全部数值来自以下文件的合并结果：

- `ini/rulesmd.ini`（YR 1.001 规则，约 31,000 行）
- `ini/MPBattleMD.ini`（标准对战；只覆盖 `AlliesAllowed=yes`）
- `ini/MPMeatMD.ini`（生死斗）
- `ini/MPNavalMD.ini`（海战）
- `ini/MPMWMD.ini`（巨富）
- `docs/bot-protocol.md`、`examples/cpp-sdk/arena.toml`（协议与工程约束）

关键行号/节名：

- `[BEAG]`：`rulesmd.ini:10747`；`Prerequisite=RADAR`，`TechLevel=3`，`RequiredHouses=Alliance`，`Cost=1200`，`Primary=Maverick2`，`Ammo=1`。
- `[GAAIRC]`：`rulesmd.ini:11808`；`Prerequisite=GAREFN,GACNST`，`TechLevel=3`，`Radar=yes`，`Factory=AircraftType`，`Cost=1000`，`Power=-50`，`ForbiddenHouses=Americans`。
- 盟军/苏联/尤里基础建筑：`GAPOWR/GAREFN/GAPILE/GAWEAP/GATECH/GAYARD` 在 `rulesmd.ini:11622` 起；`NAPOWR/NAREFN/NAHAND/NAWEAP/NATECH/NAYARD` 在 `rulesmd.ini:12418` 起；`YAPOWR/YAREFN/YABRCK/YAWEAP/YATECH` 在 `rulesmd.ini:13091` 起。
- `MPMeatMD.ini`：`ORCA` 禁用 `:72-73`；`ZEP` 禁用 `:91-92`；三族实验室 `:113-120`；`NASAM/NAFLAK` 设为 `TechLevel=10` `:128-132`；三族船厂 `:135-147`；超武 `:178-197`。
- `MPNavalMD.ini`：主战坦克/攻城单位禁用 `:34-64`；`SHAD/ORCA/ZEP/JUMPJET/SCHP` 禁用 `:68-103`；超武建筑 `:117-136`。
- `MPMWMD.ini`：矿石 `GrowthPercentage/SpreadPercentage=0` `:26-40`；`HARV/CMIN` 禁用 `:46-52`；`GAREFN/NAREFN/GAOREF` 禁用 `:70-77`；工厂/雷达/机场前置修改 `:79-98`；`SMIN/YAREFN` 禁用 `:116-121`。
- 矿石价值与矿车容量：`Riparius Value=25`（`rulesmd.ini:30388`）；`CMIN Storage=20`（`rulesmd.ini:7374`），`HARV Storage=40`（`rulesmd.ini:8236`），`SMIN Storage=20`（`rulesmd.ini:9061`）。

### 1.2 正式赛局固定参数

| 参数 | 值 | 对建模的影响 |
|---|---|---|
| `rules` | `"full"` | 完整 YR 规则，不是简化版 |
| 开局 | 基地车（MCV） | 需要先 `deploy` 为建造厂；`unitCount=0` 时没有初始部队 |
| `shortGame` | `true` | 最后一座建筑被毁即淘汰；优先拆建造厂/矿厂/生产线，同时保护己方建筑 |
| `mcvRedeploy` | `true` | MCV 可重新部署；可用于换位，但转移期间风险高 |
| `crates` | `false` | 不捡箱子，不依赖箱子经济 |
| `unitCount` | `0` | 无初始兵，不能依赖开局狗/工程师/坦克 |
| `startingCredits` | `10000` | 精确 10000，不是 5000；开局建造受现金约束 |
| `superweapons` | `true` | 标准/巨富超武可用；但生死斗/海战由模式覆盖禁用大部分超武建筑 |

### 1.3 时间与帧率假设

本报告采用以下可复现假设：

1. `[General] BuildSpeed=.7` 表示“1000 信用点的物品需要 0.7 分钟”。因此普通建筑/单位建造时间：
   \[
   T_{\text{build}} = 0.7 \times 60 \times \frac{C}{1000} \times m = 0.042\,C\,m \quad (\text{s})
   \]
   其中 \(C\) 为 `Cost`，\(m\) 为 `BuildTimeMultiplier`（建筑默认 1；Grizzly 为 1.5，Rhino 为 1.3，TTNK 为 1.2，BEAG 为 1.0）。
2. 规则内 `ROF`、`ReloadRate`、`ProduceCashDelay` 以“逻辑帧”计。为便于报告阅读，正文按 **15 逻辑帧/秒** 换算；若 VERA 的 22 ms/帧（约 45.45 帧/秒）用于规则计时，则所有“帧数”类时间乘以约 3.03，但“分钟”类时间（`BuildSpeed`、`RechargeTime`、`ReloadRate`）不随帧率改变。实际 bot **必须优先使用 `matchInfo.typeRules` 的 `buildFrames` 与 `price`**，本报告秒数用于相对排序和计划。
3. 采矿周期没有地图文件可精确计算，采用并敏感性分析：`CMIN` 500 信用点/24 s，`HARV` 1000 信用点/38 s，`SMIN` 500 信用点/22 s。地图距离、矿区拥堵、受击会改变周期；`income_sensitivity.csv` 给出 16–40 s 的区间。
4. 战斗模型忽略地形、射程差、转向、弹道飞行、过杀、碾压、阵型和战争迷雾，只用于**相对排序**；具体交战距离、防空范围和微操建议另行列明。
5. 开局时间表未计入 MCV 初始 `deploy`、建筑 `BuildupTime=.06` 分钟（约 3.6 s/座）、`PlacementDelay`、建筑放置动画和行军时间；因此绝对时间可能比表中多数秒到十余秒，但排序和窗口差不变。预测可写为“约 210 s（±10–15 s）”。

---

## 2. 四种模式规则差异

### 2.1 标准对战（`yr:battle` / `MPBattleMD.ini`）

- 仅覆盖 `[MultiplayerDialogSettings] AlliesAllowed=yes`；完整科技树、常规采矿（`TiberiumGrows=yes`）、超武全开。
- 所有国家特色单位/建筑按 `rulesmd.ini` 基础值可达；Yuri Prime、Kirov、Apocalypse、V3、Prism Tank、Mirage、Battle Fortress 等均可用。
- 盟军雷达由 `GAAIRC`（Airforce Command Headquarters）提供，不是独立雷达塔；`GAAIRC` 同时是 `BEAG`/`ORCA` 的生产建筑。
- 开局 10000，`unitCount=0`，必须自己造第一辆矿车/第一支兵。

### 2.2 生死斗（`yr:meatgrind` / `MPMeatMD.ini`）

`MPMeatMD.ini` 用逐项 `TechLevel=11` 禁用；按 `TechLevel=10` 为可用上限解释。禁用集合：

- **单位**：`PCV, TELE, MIND, DISK, CAOS, YURIPR, AMCV, SMCV, GHOST, V3, APOC, BORIS, JUMPJET, ORCA, CLEG, SPY, YURI, IVAN, TANY, ZEP, MGTK, SREF, SCHP, BFRT`。
- **建筑**：`YATECH, GATECH, NATECH, YAPSYT, GAROBO, GAYARD, NAYARD, YAYARD, GAOREP, GASPYSAT, NACLON, GAGAP, NANRCT, TESLA, ATESLA, NAMISL, GACSPH, NAIRON, GAWEAT, YAPPET, YAGNTC`。
- `[NASAM]`、`[NAFLAK]` 被改为 `TechLevel=10`（仍是 `TechLevel<=10`，在没有额外科技等级门槛的解释下可造；需要雷达/兵营）。
- **未禁用**：`BEAG, SHAD, GAAIRC, AMRADR, NARADR, NAPSIS, GADEPT, GAPILE, GAWEAP, GAPOWR, GAREFN, NAPOWR, NAREFN, NAHAND, NAWEAP, YAPOWR, YAREFN, YABRCK, YAWEAP`。
- 结果：
  - 三族实验室被禁 → 无 Prism/Mirage、无 Ore Purifier、无 SpySat、无 Force Shield、无超武；Yuri Prime 被禁。
  - 三族船厂被禁 → 无海军。
  - 无 `TESLA/ATESLA` → 基地防御只剩 `GAPILL/NALASR`（基础机枪堡）与 `NASAM/NAFLAK`（TL10 防空）；不能靠 Tesla/Prism 塔龟缩。
  - **漏项/关键机会**：`ORCA` 被禁、`JUMPJET` 被禁、`ZEP` 被禁，但 `BEAG`、`SHAD`、`GAAIRC`、`AMRADR` 没有条目。因此韩国 `BEAG` 是生死斗中**唯一可造的固定翼攻击机**；美国仍可空降，盟军可造 `SHAD`（运输/机炮直升机），苏联/尤里没有固定翼。
  - 如果实际 `techLevel` 低于 10，`NASAM/NAFLAK` 可能不可用；bot 需读取 `matchInfo.currentOptions.techLevel` 与 `typeRules`。

### 2.3 海战（`yr:navalwar` / `MPNavalMD.ini`）

- 禁用单位：`APOC, MGTK, V3, SREF, HTNK, MTNK, LTNK, JUMPJET, ZEP, SHAD, ORCA, CLEG, TELE, MIND, DISK, CAOS, SCHP`。
- 禁用超武建筑：`NAMISL, GACSPH, NAIRON, GAWEAT, YAPPET, YAGNTC`。
- **未禁用**：三族实验室/船厂、`GATECH/NATECH/YATECH`、Force Shield、Ore Purifier、Industrial Plant、SpySat、Aegis/Patriot/Sea Scorpion 等；`BEAG` 未禁用。
- 结果：
  - 主战坦克 `Grizzly/Rhino/Lasher` 被禁，Apocalypse/Mirage/Prism/V3 被禁；陆上装甲只剩 `TNKD, TTNK, DTRUCK, IFV, Flak Track, Gattling Tank, Terror Drone, Robot Tank, BFRT` 等。
  - 所有其他攻击机被禁：`ORCA, SHAD, ZEP, JUMPJET, SCHP, DISK`；**只有韩国 `BEAG` 可用**。
  - 海战模式仍可造 `ATESLA/TESLA/YAPSYT` 等基地防御（模式文件没有禁），也仍可造 Force Shield、Ore Purifier；但超武建筑本身被禁。
  - 主战坦克被禁不等于“没有陆战”：`TNKD/TTNK/DTRUCK/DESO/TERROR/SNIPE` 仍在，岛屿/岸线地图上仍可能出现陆上交战；但水面舰艇与船厂是主线。

### 2.4 巨富（`yr:megawealth` / `MPMWMD.ini`）

- `Riparius/Cruentus/Vinifera/Aboreus` 全部 `GrowthPercentage=0`、`SpreadPercentage=0`：矿石不生长、不扩散；即使地图上有初始矿，也没有再生。
- `HARV, CMIN, SMIN` 设为 `TechLevel=11`；`GAREFN, NAREFN, YAREFN, GAOREP` 设为 `TechLevel=11`：**不能造矿车、矿厂、矿石精炼器**，不能常规采矿。
- 关键前置修改（让无矿厂也能开局）：
  - `NAWEAP Prerequisite=NAHAND,NACNST`，`GAWEAP Prerequisite=GAPILE,GACNST`（不再需要 `PROC`）。
  - `NAYARD Prerequisite=POWER,NACNST`，`GAYARD Prerequisite=POWER,GACNST`（不再需要 `PROC`；船厂可只靠电厂+建造厂）。
  - `NARADR Prerequisite=NAHAND,NACNST`；`GAAIRC/AMRADR Prerequisite=GAPILE,GACNST`。
  - `NAPSIS Prerequisite=YAWEAP,YACNST`；`YAYARD/YAWEAP Prerequisite=YABRCK,YACNST`；`NAINDP Prerequisite=NATECH,NACNST`。
- `ENGINEER/SENGINEER/YENGINEER` 被设为 `AllowedToStartInMultiplayer=yes`，但 `unitCount=0` 时是否真的给初始工程师取决于引擎；bot 应先检查观测。若没有，需自己造工程师（500）占油井。
- 油井 `[CAOILD]`：`ProduceCashStartup=1000`，`ProduceCashAmount=20`，`ProduceCashDelay=100` 帧。按 15 fps 为每 6.67 s 给 20（3.0/s）；按 45.45 fps 为每 2.2 s 给 20（9.09/s）。工程师 500 信用点，仅算 Startup 就已净赚 500，且之后持续正现金流；**巨富模式优先占油井**。
- 超武建筑在巨富模式仍可用（`NAMISL/GACSPH/NAIRON/GAWEAT/YAPPET/YAGNTC` 未被禁用），但 10,000 初始资金且无矿，造超武的机会成本极高；通常不如造兵/占油井。`GATECH` 的 Force Shield 5 分钟冷却，是相对便宜的选择。
- `GATECH/NATECH/YATECH` 仍可造；`GAOREP` 被禁（无矿可增效）；`NAINDP` 仍可造（苏联 25% 单位折扣，但需要 `NATECH`）。

### 2.5 关键系统跨模式可用性（韩国 / Allied）

`results/korea_tech_matrix.csv` 的摘要（`true` 表示按 `TechLevel<=10` 与所属国检查可达；海战单位在生死斗因船厂被禁记为不可达）：

| 系统 | 标准 | 生死斗 | 海战 | 巨富 | 备注 |
|---|---:|---:|---:|---:|---|
| 电厂 `GAPOWR` | ✓ | ✓ | ✓ | ✓ | 800，+200 |
| 矿厂 `GAREFN` | ✓ | ✓ | ✓ | ✗ | 巨富 TL11；生死斗可用 |
| 兵营 `GAPILE` | ✓ | ✓ | ✓ | ✓ | 500 |
| 战车工厂 `GAWEAP` | ✓ | ✓ | ✓ | ✓ | 巨富不需矿厂 |
| 空军指挥部 `GAAIRC` | ✓ | ✓ | ✓ | ✓ | 雷达 + `BEAG` 生产线 |
| 战车实验室 `GATECH` | ✓ | ✗ | ✓ | ✓ | 生死斗 TL11；解锁 Ore Purifier/SpySat/Force Shield/Prism/Mirage/BFRT |
| 船厂 `GAYARD` | ✓ | ✗ | ✓ | ✓ | 巨富只需电厂+建造厂 |
| 矿石精炼器 `GAOREP` | ✓ | ✗ | ✓ | ✗ | 2500，-200 电；巨富 TL11 |
| 天气控制器 `GAWEAT` | ✓ | ✗ | ✗ | ✓ | 5000，-200 电，10 分钟冷却 |
| 超时空球 `GACSPH` | ✓ | ✗ | ✗ | ✓ | 2500，-200 电，7 分钟冷却 |
| 光棱塔 `ATESLA` | ✓ | ✗ | ✓ | ✓ | 生死斗 TL11 |
| 爱国者 `NASAM` | ✓ | ✓(TL10) | ✓ | ✓ | 1000，-50 电；对空 |
| 黑鹰 `BEAG` | ✓ | ✓ | ✓ | ✓ | 1200，韩国专属 |
| 灰熊 `MTNK` | ✓ | ✓ | ✗ | ✓ | 海战 TL11 |
| IFV `FV` | ✓ | ✓ | ✓ | ✓ | 600；可防空/载兵 |
| 幻影/光棱坦克 | ✓ | ✗ | ✗ | ✓ | 海战/生死斗禁用 |
| 战斗要塞 `BFRT` | ✓ | ✗ | ✓ | ✓ | 生死斗 TL11；海战可用 |
| 入侵者 `ORCA` | ✗ | ✗ | ✗ | ✗ | 韩国 `ForbiddenHouses=Alliance` |
| 黑鹰直升机 `SHAD` | ✓ | ✓ | ✗ | ✓ | 海战 TL11；生死斗漏项保留 |
| 航母/驱逐/神盾/海豚 | ✓ | ✗ | ✓ | ✓ | 生死斗无船厂 |

### 2.6 攻击机可用性矩阵（按 INI 字面）

| 攻击机/空中单位 | 标准 | 生死斗 | 海战 | 巨富 |
|---|---:|---:|---:|---:|
| `BEAG` Black Eagle（韩国） | ✓ | ✓ | ✓ | ✓ |
| `ORCA` Intruder | ✓（韩国除外） | ✗ | ✗ | ✓（韩国除外） |
| `SHAD` BlackHawk（机炮运输） | ✓ | ✓ | ✗ | ✓ |
| `ZEP` Kirov | ✓ | ✗ | ✗ | ✓ |
| `JUMPJET` Rocketeer | ✓ | ✗ | ✗ | ✓ |
| `SCHP` Siege Chopper | ✓ | ✗ | ✗ | ✓ |
| `DISK` Floating Disk | ✓ | ✗ | ✗ | ✓ |
| `AMRADR` 美国空降（不是飞机） | ✓ | ✓ | ✓ | ✓ |

**结构性结论：** 生死斗与海战中，其他国家的固定翼攻击机全部被禁，只有韩国保留 `BEAG`；这是所有国家特色中唯一在两种模式下形成“独占航空打击”的能力。标准/巨富中 `BEAG` 也是比 `ORCA` 更强的同价替代。

---

## 3. 国家选择：为什么是韩国（索引 1）

### 3.1 十国特色单位/建筑对比

`results/country_decision.csv` 与 `results/opening_times.csv` 的摘要：

| idx | 国家 | 特色 | 四模式可达 | 首次形成战斗力（标准/巨富，s） | 生死斗固定翼 | 海战固定翼/特色 | 主要角色 |
|---:|---|---|---:|---:|---:|---|---|
| 0 | 美国 Americans | `AMRADR` 美国空降 | 是 | 399.6 / 336.6（首次空降，建筑 159.6/96.6） | 否 | 空降步兵 | 4 分钟冷却的空降兵，弱于黑鹰 |
| 1 | **韩国 Alliance** | **`BEAG` Black Eagle** | **是** | **210.0 / 147.0** | **是** | **是（反舰）** | **精确打击/反舰/拆建筑** |
| 2 | 法国 French | `GTGCAN` 巨炮 | 是 | 243.6 / 180.6 | 否 | 否 | 静态基地防御，15 射程，150 伤害/120 帧 |
| 3 | 德国 Germans | `TNKD` 坦克杀手 | 是 | 302.4 / 218.4 | 否 | 否（仅岸防） | 反重甲，UltraAP 对重甲 100%，对步兵/建筑 2% |
| 4 | 英国 British | `SNIPE` 狙击手 | 是 | 205.8 / 121.8 | 否 | 否 | 反步兵，射程 14，对车辆/建筑 1% |
| 5 | 利比亚 Africans | `DTRUCK` 自爆卡车 | 是 | 319.2 / 235.2 | 否 | 否 | 300 伤害，半径 8，一次性 |
| 6 | 伊拉克 Arabs | `DESO` 辐射工兵 | 是 | 197.4 / 113.4 | 否 | 否 | 反步兵/区域封锁，对装甲弱 |
| 7 | 古巴 Confederation | `TERROR` 恐怖分子 | 是 | 180.6 / 96.6 | 否 | 否 | 225 伤害，半径 2，200 信用点，一次性 |
| 8 | 俄国 Russians | `TTNK` 特斯拉坦克 | 是 | 316.7 / 232.7 | 否 | 否 | 27 DPS 对地/对步/建筑 13.5，全能但不快 |
| 9 | 尤里 YuriCountry | `YURIPR` 尤里改 | **否（生死斗禁用）** | 417.9 / 344.4 | 否 | 否 | 心灵控制，肉搏被 `TechLevel=11` 移除 |

注：首次时间按 `opening_times.csv` 的固定开局模拟，不包含行军/交战时间；标准/肉搏/海战使用 `CMIN 500/24 s` 采矿模型，巨富不使用矿厂。美国“首次空降”为 `AMRADR` 完成 + `RechargeTime=4` 分钟（240 s）；巨富的 336.6 s 同理。

### 3.2 选择韩国的五条理由

1. **四模式无死角。** 十个国家特色中，只有韩国 `BEAG` 在四个模式均不被禁用且能对地/对海/对建筑；尤里 Prime 及多项尤里高级单位在生死斗被禁，德国/俄国/伊拉克/古巴/利比亚/英国/法国/美国均为纯地面、静态或空降步兵能力。
2. **生死斗/海战的独占攻击机。** `MPMeatMD.ini` 禁 `ORCA/JUMPJET/ZEP` 但无 `BEAG/GAAIRC`；`MPNavalMD.ini` 禁 `ORCA/SHAD/ZEP/JUMPJET/DISK/SCHP` 但无 `BEAG`。韩国在两种模式拥有其他九国无法拥有的固定翼精确打击，能在海战反舰、在肉搏拆矿/拆建筑/点杀步兵。
3. **对 ORCA 是严格升级，没有牺牲。** `BEAG` 与 `ORCA` 同价 1200、同 `Ammo=1`、同 `ReloadRate=.3`；`BEAG` 200 伤害/200 HP，`ORCA` 150/150。韩国只是被禁止造更弱的 `ORCA`，不是失去更强的单位。
4. **开局时序最快的一档。** 韩国只需 `GAPOWR -> GAREFN -> GAAIRC` 即可造 `BEAG`，不需要兵营/战车工厂/实验室；标准/生死斗/海战首架 210.0 s，巨富仅需 `GAPOWR -> GAPILE -> GAAIRC`，147.0 s。德国 `TNKD` 需要 `GAWEAP + RADAR`，首辆 302.4/218.4 s；俄国 `TTNK` 316.7/232.7 s；利比亚 `DTRUCK` 319.2/235.2 s。
5. **标准盟军体系完整。** 韩国拥有完整的盟军科技：Grizzly、IFV、Guardian GI、Patriot、Prism Cannon、Mirage、Battle Fortress、Destroyer/Aegis/Carrier、Chrono Miner、Ore Purifier、SpySat、Force Shield。除了 `ORCA`（被更好的 `BEAG` 替代）外没有关键损失；在巨富中还能在无矿厂条件下 182.7 s 内造出第一辆 Grizzly，或 117.6 s 内造出第一艘 Destroyer。

### 3.3 与德国/伊拉克/俄国的对比

- **德国（`TNKD`）**：纯地面反重甲效率最高。`TNKD` 900 信用点、400 HP、重甲，`SABOT` 150/70 帧 = **32.14 DPS** 对重甲；对 Rhino 的 TTK 约 **12.4 s**，Grizzly 为 24.6 s，Rhino 为 19.3 s。其 `UltraAP` 对步兵和建筑只有 2%，**打不了建筑、清不了步兵**，且 302.4 s 才出第一辆。德国在“纯坦克对撞”的生死斗最强，但在海战几乎无贡献，在巨富也需要多一座战车工厂和雷达，开局慢 71.4 s。
- **伊拉克（`DESO`）**：反步兵/辐射封锁强，600 信用点、37.5 DPS 对步兵，对重甲只有 3.75 DPS，对建筑 0；海战是陆上单位，无法反舰；需要兵营+雷达，197.4 s 首出，虽快但角色单一。
- **俄国（`TTNK`）**：全能地面单位，27 DPS 对重甲/步兵、13.5 DPS 对建筑，但 1200 信用点、300 HP、316.7 s 才出；海战仍是陆上单位；没有独占空中/海军能力。
- **古巴（`TERROR`）**：200 信用点、225 伤害、半径 2，单发效率高，适合巨富/生死斗自杀爆破，但一次性、75 HP、1.5 射程；无法形成持续战斗力。
- **韩国**：纯地面 $6000 优化模拟中并不赢德国（见 4.5），但它的优势是**跨模式可选性**：海战有唯一固定翼、生死斗有空中骚扰、巨富有最快空中开局；而且标准盟军地面底子不弱。四张地图都打，单国必须兼顾，韩国是唯一没有“某模式完全用不上”的国家。

### 3.4 风险、反制与备选

- **最大风险：`BEAG` 在实际引擎的生死斗/海战被额外门控。** 提供的四个模式 INI 没有禁用 `BEAG/GAAIRC`，但 `matchInfo.typeRules` 是运行时权威。首步应检查 `BEAG.access`；若为 `banned`，韩国仍有 Grizzly/IFV/GGI 完整盟军地面与海军，但失去独占空中优势。此时不要造 `GAAIRC` 只为 `BEAG`，应把资源转向 Grizzly/IFV/GGI/Patriot。
- **专用防空克制：** Patriot（`SAMWH`，75/55 帧 = 20.45 DPS 对空，射程 12）、Flak Cannon（40/20 = 30 DPS，射程 12）、Aegis（100/15 = 100 DPS，射程 12）、Sea Scorpion（30 DPS，射程 12）都能在 `BEAG` 的 6 射程外开火。`BEAG` 200 HP：
  - 对 Patriot：TTK ≈ 200/20.45 = **9.8 s**（约 2 发）；
  - 对 Flak/Sea Scorpion：**6.7 s**；
  - 对 Aegis：**2.0 s**。
  因此不要用 `BEAG` 冲有防空保护的目标；`BEAG` 的价值是**迫使对手花 1000 信用点造防空**、攻击无防空矿区/侧翼/船，以及在高价值目标暴露时打一波。
- **韩国没有 `TNKD`：** 纯 Grizzly 对 Rhino/TNKD 换战不占优；需要 GGI/IFV（对空/反甲）、多打少、或 `BEAG` 先打掉敌方重甲/矿车。
- **韩国没有 `ORCA`：** 这是被禁止的弱单位，不是损失；`BEAG` 替代它。不要尝试造 `ORCA`，会得到 `invalid_action` 或不可用。
- **巨富地面纯对撞：** 在 $10,000 地面优化中韩国得分 1.311，略低于德国 1.340、伊拉克 1.355、古巴 1.350、俄国 1.342。若“深水炸弹”地图实际是纯陆地且无油井，韩国并不占优；但地图名和 `megawealth` 的油井/有限预算设定更可能是水域/岛屿+油井，此时 `BEAG`/海军/工程师占井的价值高于 `TNKD`。**建议首局通过 `matchInfo.map` 与 `terrain` 确认水域比例；若水域高，执行海军/空军方案；若纯陆，则采用 Grizzly+GGI+IFV+BEAG 骚扰的稳健方案。**

**最终国家声明：`sides: [1]`（`Alliance`，韩国；国家索引 1）。**

---

## 4. 数学建模

### 4.1 建造时间与生产序列模型

对建筑序列 \(B_1,\ldots,B_n\)，设第 \(k\) 个建筑成本 \(C_k\)、建造时间 \(T_k=0.042C_k\)。现金 \(x_k\) 与收入流 \(r(t)\)（每座矿厂在完成后延迟一个采矿周期开始，速率 \(L/\tau\)）满足：

\[
t_k = \min\{t\ge t_{k-1}: x_{k-1}+\int_{t_{k-1}}^{t} r(s)\,ds \ge C_k\}
\]

\[
x_k = x_{k-1}+\int_{t_{k-1}}^{t_k} r(s)\,ds-C_k,\qquad t_k^{+}=t_k+T_k
\]

单位生产在最后一个建筑完成后，按同样方式等待现金并加上 \(0.042 C m\)。`results/opening_sequences.csv` 与 `results/scaling.csv` 给出结果。

**韩国关键开局序列（标准/生死斗/海战，除非注明巨富）：**

| 序列 | 模式 | 前置完成（s） | 首个单位/效果（s） | 完成后现金 | 电力（输出/消耗） |
|---|---|---:|---:|---:|---:|
| `GAPOWR>GAREFN>GAAIRC` | 标准/生死斗/海战 | 159.6 | `BEAG` **210.0** | 6425 | 200/100 |
| `GAPOWR>GAREFN>GAPILE>GAWEAP` | 标准 | 222.6 | `MTNK` 266.7 | 6606 | 200/85 |
| `GAPOWR>GAREFN>GAREFN>GAPILE>GAWEAP` | 标准 | 306.6 | `MTNK` 350.7 | 8962 | 200/135 |
| `GAPOWR>GAREFN>GAAIRC>GAPILE>GAWEAP` | 标准 | 264.6 | `MTNK` 308.7 | 6481 | 200/135 |
| `GAPOWR>GAREFN>GAYARD` | 海战 | 159.6 | `DEST` **201.6** | 6450 | 200/75 |
| `GAPOWR>GAREFN>GAYARD>GAAIRC` | 海战 | 201.6 | `BEAG` 252.0 | 6300 | 200/125 |
| `GAPOWR>GAPILE>GAAIRC` | 巨富 | 96.6 | `BEAG` **147.0** | 6500 | 200/60 |
| `GAPOWR>GAPILE>GAWEAP` | 巨富 | 138.6 | `MTNK` 182.7 | 6000 | 200/35 |
| `GAPOWR>GAPILE` | 巨富 | 54.6 | `ENGINEER` 75.6 | 8200 | 200/10 |
| `GAPOWR>GAYARD` | 巨富 | 75.6 | `DEST` **117.6** | 7200 | 200/25 |

**电力约束：** 电力不足会降低生产速度/使雷达与防御离线；上述所有序列 `power_out >= power_drain`。注意：

- `GAAIRC`（-50）+ `GAREFN`（-50）+ `GAPILE`（-10）+ `GAWEAP`（-25）= -135；加 `GATECH`（-100）会到 -235，超过单座 `GAPOWR` 的 +200。**造实验室/矿石精炼器/超武前必须补第二座电厂。**
- 韩国标准满科技常见电力：`GAPOWR` +200；`GAREFN -50`、`GAPILE -10`、`GAWEAP -25`、`GAAIRC -50`、`GATECH -100`、`GADEPT -25`、`GAOREP -200`、`NASAM -50`、`ATESLA -75`、`GASPYSAT -100`。按需增建 `GAPOWR`（800，+200），不要在 0 盈余下继续铺建筑。
- `GAPOWR` 是最便宜的电力来源（800/200 = 4 信用点/电力），`NANRCT` 只有苏联可造；韩国不能依赖核电厂。

**扩张对比：** `Balanced` 5 辆 Grizzly 完成于 266.7/310.8/354.9/399.0/443.1 s；`DoubleRef` 5 辆完成于 350.7/394.8/438.9/483.0/527.1 s，晚 84 s，但第 5 辆后现金 13,512 对 7,481。**结论：开局单矿厂+空军/兵营/战车工厂先形成战斗力；第二矿厂在确认安全、比赛将超过约 4–5 分钟时再补，不要在敌方第一波压制前把现金全砸进第二矿厂。**

### 4.2 采矿经济模型

矿车每趟收益 \(L\)，周期 \(\tau\)，则

\[
r=\frac{L}{\tau},\qquad \text{ROI}_{\text{refinery}}=\frac{C_{\text{refinery}}}{r}
\]

| 阵营 | 矿车 | 矿厂 | 矿厂成本 | 每趟 | 基准周期 | 收入/秒 | 收入/分钟 | 矿厂回本 |
|---|---|---|---:|---:|---:|---:|---:|---:|
| 盟军/韩国 | `CMIN` Chrono Miner | `GAREFN` | 2000 | 500 | 24 s | 20.83 | 1250 | 96 s |
| 苏联 | `HARV` War Miner | `NAREFN` | 2000 | 1000 | 38 s | 26.32 | 1579 | 76 s |
| 尤里 | `SMIN` Slave Miner | `YAREFN` | 1750 | 500 | 22 s | 22.73 | 1364 | 77 s |

- `CMIN` 无武器、传送、免疫心灵/辐射；`HARV` 有 20mm 炮、40 bale 大容量；`SMIN` 是移动矿厂、5 奴隶、矿厂无电力消耗（`YAREFN Power=0`）。
- 敏感性（`results/income_sensitivity.csv`）：周期 16–40 s 时，`CMIN` 收入 1875–750/分钟，矿厂回本 64–160 s。实际地图越远/越堵，第二矿厂回本越慢。
- `Ore Purifier`：`GAOREP` 2500，-200 电，需 `GATECH`；按常见 +25% 矿石收入计算，1250/分钟时增加 312.5/分钟，回本约 8 分钟；1579/分钟时约 6.3 分钟。**标准对战只在已双矿、安全且预计比赛 >8 分钟时造；生死斗/巨富不可造（被禁或没有矿）。**
- 韩国不能造苏联 `NAINDP`（25% 单位折扣）；不要引用该加成。
- 采矿微操：每个矿厂配 1 台 `CMIN`；优先最近矿；矿车受击时先拉开；`CMIN` 传送可逃；不要为了 1–2 个矿格让矿车穿过敌防线。

### 4.3 巨富：油井与有限预算整数规划

油井单座在时间 \(t\) 的累计收益（占领后）：

\[
R(t)=1000+\frac{t}{D}\cdot 20,\qquad D=\text{ProduceCashDelay}=100\text{ 帧}
\]

| 帧率假设 | \(D\) 秒 | 收益/秒 | 工程师成本 | 不含 Startup 回本 | 占领净收益（仅 Startup） |
|---|---:|---:|---:|---:|---:|
| 15 fps | 6.67 | 3.00 | 500 | 166.7 s | +500 |
| 45.45 fps | 2.20 | 9.09 | 500 | 55.0 s | +500 |

- 占领油井的工程师 500 信用点；Startup 1000 立即大于成本，**只要安全就应占**。若地图有 2–4 个油井，5 分钟内可把 10,000 预算扩到约 13,800–17,600（15 fps）或 17,400+（45 fps）。
- 有限预算问题可写为整数规划：
  \[
  \max_{x_i\in\mathbb{Z}_{\ge0}}\ \sum_i v_i x_i
  \quad \text{s.t.}\quad \sum_i c_i x_i \le B,\quad \text{建筑/前置约束}
  \]
  其中 \(v_i\) 可由 Lanchester 交换/兵种价值给出。`results/optimized_ground_10000.csv` 是“纯地面、无建筑开销、预算 10,000、对 5 Rhino + 5 Conscript 基准”的结果（仅作相对参考）。
- 巨富实际预算要扣除建筑：韩国空中开局 `GAPOWR+GAPILE+GAAIRC=2300`；地面开局加 `GAWEAP=2000` 共 4300；海军开局 `GAPOWR+GAYARD=1800`。因此 $10,000 中真正用于单位的约 5,700–8,200。
- 巨富不要造 `GAWEAT`（5000）或 `NAMISL`（5000）+ 实验室/前置；总成本 >12,000 且无矿，几乎不可行。`GATECH` 的 Force Shield 2000 也只有在已有战车工厂/空军/兵营且预计长时间拉锯时才考虑。

### 4.4 战斗交换模型

武器每帧伤害：

\[
D_{\text{frame}}=\frac{\Delta \cdot B \cdot V_a}{R}
\]

按 15 fps，每秒 \(D_s=15D_{\text{frame}}\)。对目标类型 \(a\) 的击杀时间：

\[
\mathrm{TTK}_{A\to B}=\frac{HP_B}{D_{A,B}}
\]

1v1 交换比 \(E_{A/B}=\mathrm{TTK}_{B\to A}/\mathrm{TTK}_{A\to B}\)，\(E>1\) 表示 A 先杀 B。对空军弹量 1 的单位，持续 DPS 用

\[
D_{\text{sustain}}=\frac{\Delta B V_a}{T_{\text{sortie}}}
\]

`BEAG` 的 `ReloadRate=.3` 分钟 = **18 s/弹**，再加往返飞行；本报告取 \(T_{\text{sortie}}=35\) s（保守，25–40 s 区间内持续 8.0–5.0 DPS）。

**关键单位（`results/combat_metrics.csv`，DPS 为每秒；BEAG/ORCA 为持续 DPS）：**

| 单位 | 成本 | HP/甲 | 对重甲 DPS | 对步兵 DPS | 对建筑 DPS | 备注 |
|---|---:|---|---:|---:|---:|---|
| Grizzly | 700 | 300/heavy | 16.25 | 4.06 | 9.75 | 盟军主战坦克，便宜、快 |
| Rhino | 900 | 400/heavy | 20.77 | 5.19 | 12.46 | 苏军主战坦克，1v1 强于 Grizzly |
| Tank Destroyer | 900 | 400/heavy | **32.14** | 0.64 | 0.64 | 反重甲极强，打不了兵/建筑 |
| Tesla Tank | 1200 | 300/heavy | 27.00 | 27.00 | 13.50 | 全能，但贵、慢、无空海 |
| Desolator | 600 | 150/plate | 3.75 | **37.50** | 0.00 | 反步兵/辐射，对装甲弱 |
| Terrorist | 200 | 75/flak | 112.5/发 | 337.5/发 | 67.5/发 | 一次性，半径 2 |
| Demo Truck | 1500 | 150/light | 150/发 | 300/发 | 30/发 | 一次性，半径 8 |
| Black Eagle | 1200 | 200/light | 200/发（5.71 持续） | 200/发 | 150/发 | 2 发杀 Rhino，5 发杀矿厂 |
| Intruder | 1200 | 150/light | 150/发（4.29 持续） | 150/发 | 112.5/发 | 韩国不能造，且弱于黑鹰 |
| Kirov | 2000 | 2000/medium | 26.25 | 75.00 | 37.50 | 慢，标准/巨富；生死斗/海战禁用 |
| Destroyer | 1000 | 600/heavy | 4.91 | 8.18 | 4.91 | 反舰弱，但有 ASW |
| Typhoon Sub | 1000 | 600/heavy | 12.50 | 3.12 | 7.50 | 反舰强，怕驱逐舰/海豚 |
| Aegis | 1200 | 800/light | 0（不能对海） | 0 | 0 | 仅防空/反导；对空 100 DPS |
| Dreadnought | 2000 | 800/heavy | 90（估算） | 90 | 31.5 | 射程 25，怕 Aegis 反导/近身 |
| Boomer | 2000 | 1200/heavy | 15.00 | 15 | 9.00 | 血厚，鱼雷+巡航导弹 |
| Carrier | 2000 | 800/heavy | 12.00 | 12 | 9.00 | 3 架 Hornet，射程 25 |

> 注：`Dreadnought/Boomer/Carrier` 的 DPS 按 `General` 的 `DMislDamage=300`、`CMislDamage=200`、Hornet 3 架与发射/再装填周期近似；`AEGIS` 的 `SAMWH` 对海数据不生效，因为它不能对海；`DEST` 的 ASW 未计入上表对舰 DPS。

**单挑结论：**

- `TNKD` 对 Rhino：TTK 12.4 s；Rhino 对 TNKD 19.3 s；`TNKD` 先杀。`TNKD` 对 Grizzly：TTK 9.3 s；Grizzly 对 TNKD 24.6 s。**纯坦克对撞德国最强。**
- `Grizzly` vs `Rhino`：Grizzly 对 Rhino TTK 24.6 s；Rhino 对 Grizzly 14.4 s；Rhino 1v1 胜，但 Grizzly 便宜 200、建造快 5 s、生产倍率 1.5 vs 1.3；按成本/时间算两者接近，盟军靠数量/多线。
- `TTNK` 对 Rhino TTK 14.8 s；Rhino 对 TTNK TTK 14.4 s；Rhino 在 1v1 中极窄胜出（且 TTNK 1200 信用点 vs Rhino 900 更贵）。TTNK 的价值在对步兵/建筑（27/13.5 DPS），不是单挑 Rhino；对重甲性价比不如 TNKD。
- `BEAG` 2 发杀 Rhino（400 HP）、4 发杀 Dread/Aegis（800）、5 发杀矿厂（1000）；若潜艇浮出且可被对海武器命中，3 发可杀 Sub（600），但下潜潜艇应由 Destroyer ASW/海豚处理。`BEAG` 被专用防空在 12 射程外先手，见 4.6。

### 4.5 Lanchester 地面模型与结果

采用“充分混合”的 Lanchester 模型：对每个单位类型 \(i\)，总 HP 池 \(H_i=n_i h_i\)，按敌方 HP 分布加权计算对甲/对步 DPS；每步按总伤害等比例削减各类型 HP，单位在 HP 池耗尽时移除。自杀单位（Terror/Demo Truck）在 \(t=0\) 先结算一次 burst 后移除。模型用于同等预算下的**相对比较**，不预测具体微操战果。

基准敌军：5 Rhino + 5 Conscript，成本 5000。对 $6000 预算、随机搜索 1500 个组合，得到（`results/optimized_ground_6000.csv`）：

| 国家 | 最优地面组合（示例） | 结果 | 剩余 A/B | 得分 |
|---|---|---|---:|---:|
| 韩国 | `E1x11+FVx1+GGIx1+MTNKx4` | A 胜 | 0.532 / 0.000 | 1.032 |
| 德国 | `E1x4+MTNKx1+TNKDx5` | A 胜 | 0.588 / 0.000 | **1.088** |
| 伊拉克 | `DESOx2+E2x6+FLAKTx8+HTNKx2` | A 胜 | 0.603 / 0.000 | **1.103** |
| 俄国 | `E2x10+HTKx1+HTNKx1+TTNKx3` | A 胜 | 0.595 / 0.000 | 1.095 |
| 古巴 | `E2x11+HTKx2+HTNKx3+TERRORx6` | A 胜 | 0.719 / 0.000 | **1.219** |
| 利比亚 | `E2x10+HTKx1+HTNKx5` | A 胜 | 0.641 / 0.000 | 1.141 |
| 英国 | `E1x4+FVx1+GGIx1+MTNKx6+SNIPEx2` | A 胜 | 0.223 / 0.000 | 0.723 |
| 美国/法国 | 同韩国地面 | A 胜 | 0.532 / 0.000 | 1.032 |

**解释：**

- 纯地面同预算下，韩国不是第一；德国 `TNKD` 反甲、伊拉克 `DESO` 反步、古巴 `TERROR` 自杀爆发在各自场景更强。
- 韩国的优势必须通过 `BEAG`/海军/巨富早期 timing 兑现；不要拿韩国去和德国打纯 Grizzly 对 Rhino 的消耗战。
- 古巴得分高部分来自模型把 6 个 `TERROR` 的一次性 burst 全部结算；实际需要运输/接近，不能当作稳定持续输出。
- 若敌人防空少，`BEAG` 的价值无法被“地面 Lanchester”体现；若敌人防空多，`BEAG` 被克制，韩国更应依赖 Grizzly+GGI/IFV。实际 bot 应在“敌方防空数量”观察后动态切换。

### 4.6 空军/防空交换与“黑鹰窗口”

`BEAG` 的主要武器是 `AirToGroundMissile`（`Maverick2`），本报告按对地/对海/建筑打击计算；不要把它当作制空战斗机，制空由 GGI/IFV/Patriot/Aegis 负责。敌方专用防空对它是硬克制：

| 防空单位 | 对空 DPS（15 fps） | 射程 | 杀 `BEAG` 时间 | 成本 | 结论 |
|---|---:|---:|---:|---:|---|
| Patriot `NASAM` | 20.45（75/55 帧） | 12 | 9.8 s | 1000 | 2 发；`BEAG` 无法在 6 射程内先手 |
| Flak Cannon `NAFLAK` | 30.0（40/20 帧） | 12 | 6.7 s | 1000 | 更危险 |
| Aegis `AEGIS` | 100.0（100/15 帧） | 12 | 2.0 s | 1200 | 海战/基地硬克制，但 Aegis 不能对海 |
| Sea Scorpion `HYD` | 30.0（40/20 帧） | 12 | 6.7 s | 600 | 苏联海战最佳护航，双用途 |
| Flak Trooper `FLAKT` | 12.0（20/25 帧） | 8 | 16.7 s | 300 | 便宜但射程近 |
| IFV/GGI | 10.5–15.0 | 6–8 | 13–19 s | 600/400 | 机动防空，较弱 |

- 只要敌方在目标附近有 1 个 Patriot/Flak/Aegis/Sea Scorpion，`BEAG` 进入 12 格就会被先手；单架 `BEAG` 通常只能打 1 发就被击落，交换比不利（1200 换 1000 防空，且未毁目标）。
- **正确用法：**
  1. 目标选择：无防空保护的矿车/矿厂、落单工程师、V3/炮兵、无防空侧翼建筑、海战落单运输船/水面舰艇；不要在 Patriot/Aegis 圈内硬冲。潜艇下潜后不要用 `BEAG`，交给 Destroyer 的 ASW/海豚。
  2. 诱骗/牵制：用 1 架 `BEAG` 出现在敌方一侧，迫使对手补 Patriot/Flak/Aegis，从而减少正面坦克/舰艇预算；不要为了“消耗”连续送飞机。
  3. 先用地面前压/海面舰艇拔掉防空，再放 `BEAG` 收尾；`BEAG` 不负责拆有防空的基地。
  4. 在海战，`AEGIS` 不能打舰，敌方多造 Aegis 会降低其舰艇火力；韩国可用 Destroyer/Carrier（韩国无潜艇）在拔掉 Aegis 后再用 `BEAG` 反舰。
- **飞行周期：** `ReloadRate=.3` 分钟/弹=18 s 最小；加往返飞行，35 s 周期下 `BEAG` 持续 5.71 DPS（对重甲），25 s 周期 8.0 DPS。它的价值是 200 点爆发和空中不可被坦克反击，不是持续 DPS；不要用 `BEAG` 当主战坦克。

### 4.7 海战基线模型与注意事项

`results/lanchester_naval.csv` 是纯舰炮 Lanchester 基线（未计入 Aegis 反导、Destroyer ASW、Dolphin 反潜、潜艇伏击、导弹拦截）：

| 舰队（A） | 成本 | 对 2 Sub + 1 Dread + 1 Sea Scorpion | 结果 |
|---|---:|---|---|
| `DESTx3+CARRIERx1+AEGISx1` | 6200 | A 败，B 剩余 0.819 | 纯舰炮下 Aegis 无输出 |
| `DESTx5` | 5000 | A 败，B 剩余 0.856 | 驱逐舰对舰火力弱 |
| `CARRIERx2+AEGISx2+DESTx1` | 7400 | A 败，B 剩余 0.776 | 同上 |
| `BSUBx2+SQDx1`（尤里） | 5000 | A 败，B 剩余 0.833 | 纯舰炮基线 |
| `SUBx2+DREDx1+HYDx1` | 4600 | A/B 同归（t=434） | 基线自身也耗尽 |

**不要把这个表当作实际海战预测。** 它说明的是：

- 纯舰炮对射，苏联 `Dreadnought + Typhoon` 火力/血量很强；韩国不能只靠驱逐舰/航母对射。
- 海战必须计入 **Aegis 反导/防空、Destroyer ASW、Dolphin 反潜、Sea Scorpion 防空、BEAG 反舰**。`Aegis` 在纯舰炮表里没有输出是正常的，它的价值是让敌方 Dread/Kirov/BEAG 的空中打击失效。
- 韩国海战正确打法是“混合舰队+岸基防空”：Destroyer 反潜/护航，Aegis 反导/防空，Carrier 远程，Dolphin 反潜，`BEAG` 只在敌方 Aegis/Sea Scorpion 被压制后出击；不要用单一舰种。

**海战关键开局时间（`results/opening_sequences.csv` 与补充计算）：**

| 单位 | 国家/路线 | 最早时间 |
|---|---|---:|
| Typhoon Sub | 苏联 `NAPOWR>NAREFN>NAYARD>SUB` | 193.2 s |
| Destroyer | 韩国 `GAPOWR>GAREFN>GAYARD>DEST` | 201.6 s |
| Black Eagle | 韩国 `GAPOWR>GAREFN>GAAIRC>BEAG` | 210.0 s |
| Sea Scorpion | 苏联 `NAPOWR>NAREFN>NAYARD>NARADR>HYD` | 218.4 s |
| Aegis | 韩国 `GAPOWR>GAREFN>GAYARD>GAAIRC>AEGIS` | 252.0 s |
| Boomer | 尤里 `YAPOWR>YAREFN>NAPSIS>YAYARD>BSUB` | 266.7 s |
| Dreadnought | 苏联 `...NATECH>NAYARD>DRED` | 466.2 s |
| Carrier | 韩国 `...GATECH>CARRIER` | 474.6 s |

苏联潜艇 193.2 s 比韩国驱逐舰 201.6 s 早约 8 s；韩国必须尽快出 Destroyer 的 ASW，不能只等 `BEAG`。`BEAG` 210 s 与苏联 Sea Scorpion 218.4 s 之间只有约 8 s 窗口，韩国应利用这段窗口打击无防空目标，之后避免正面送机。

### 4.8 超武与超级武器计时

- `[General]`：`ForceShieldDuration=500` 帧（15 fps 约 33.3 s），`ForceShieldBlackoutDuration=1000` 帧（约 66.7 s），`ForceShieldRadius=4` 格；`ForceShieldSpecial RechargeTime=5` 分钟。
- `NukeSpecial`/`LightningStormSpecial`/`PsychicDominatorSpecial`：`RechargeTime=10` 分钟；`ChronoSphereSpecial=7` 分钟；`IronCurtainSpecial=5` 分钟；`GeneticConverterSpecial=5` 分钟；`AmericanParaDropSpecial/ParaDropSpecial/SpyPlaneSpecial=4` 分钟。
- 超武建筑成本：`NAMISL=5000`、`GAWEAT=5000`、`GACSPH=2500`、`NAIRON=2500`、`YAPPET=5000`、`YAGNTC=2500`；均 -200 电（除部分）。
- **标准对战**：`GAWEAT/GACSPH/NAMISL/NAIRON` 等只有在实验室+大量电力+5–10 分钟冷却后才形成收益；`shortGame` 下通常不如直接造兵。Force Shield 来自 `GATECH` 本身，是相对便宜的支持能力；`Chrono Sphere`/`Weather` 只在预计 >10 分钟或敌方龟缩时考虑。
- **生死斗**：三族实验室与超武建筑全部 TL11；没有超武/Force Shield。美国空降、Spy Plane 仍可能来自 `AMRADR/NARADR`，但不属于攻击型超武。
- **海战**：攻击型超武建筑 TL11；但 `GATECH` 仍可用 Force Shield，`GARADR/NAPSIS` 的 Spy Plane/Psychic Reveal 仍可用；`GAPOWR`/`NANRCT` 电力充足时 Force Shield 可保护关键舰队/基地。
- **巨富**：超武全开但无矿，造 `GAWEAT`/`NAMISL` 几乎不可行；如果地图油井多、比赛拖长，Force Shield 是唯一较现实的支持能力；仍优先占油井/造兵。

**超武使用原则（bot）：** 只在 `superweaponTimers` 显示 ready 且目标价值 > 机会成本时使用；核弹/天气优先打敌方矿区/部队密集区/关键生产建筑；Force Shield 保护正在推进的坦克群或关键电厂/矿厂；`enemySuperweaponTimers` 显示敌方核弹/天气/超时空就绪时，分散部队、把关键单位移出密集区，保留 `Force Shield` 应对。海战/生死斗不要浪费资源造超武。

### 4.9 战斗/开局预测（可在后续对局验证）

1. 韩国按 `GAPOWR>GAREFN>GAAIRC` 开局，首架 `BEAG` 在 **210 s ± 15 s** 完成（标准/生死斗/海战）；巨富按 `GAPOWR>GAPILE>GAAIRC` 在 **147 s ± 15 s** 完成。
2. 敌方苏联第一辆 Rhino 约 **263 s**，盟军第一辆 Grizzly 约 **267 s**；韩国首架 `BEAG` 早于敌方第一辆主战坦克约 37–53 s。可用这段时间打击矿车/步兵/落单建筑；不要试图 1 架 `BEAG` 单挑满血 Rhino（需 2 发/约 70 s）。
3. 若敌方在 300 s 内造出 Patriot/Flak，韩国 `BEAG` 对该防空圈内目标的交换比 <1；此时应停止造第 2–3 架 `BEAG`，改为 Grizzly+GGI/IFV，并用 `BEAG` 攻击其他无防空方向。
4. 韩国纯地面 $6000 对 5 Rhino+5 Conscript 的优化得分低于德国/伊拉克/古巴；若日志显示双方都没有空军/海军且地图纯陆，韩国应避免正面消耗，靠多线/矿车骚扰/`BEAG` 侧翼。
5. 巨富 $10,000 纯地面优化中韩国略低于德国/伊拉克/古巴；但韩国 `BEAG` 首出 147 s、Destroyer 117.6 s、工程师 75.6 s，若地图有油井/水域，韩国应利用早期 timing 占井/反舰，而不是打纯地面。
6. 海战中苏联潜艇 193.2 s 早于韩国驱逐舰 201.6 s；韩国若不出 Destroyer/ASW，会被潜艇压制。`BEAG` 210 s 与 Sea Scorpion 218.4 s 之间只有约 8 s 窗口。
7. 韩国在 `GATECH` 前若只有单座 `GAPOWR`，加实验室会使电力 200/235，生产/防御会受罚；应在 `GATECH` 或 `GAOREP` 前补第二座 `GAPOWR`。
8. 巨富油井：工程师占领后仅 Startup 已净 +500，且每 6.67 s（15 fps）+20；只要安全，优先于大多数建筑/单位。若地图有 3 个油井，5 分钟额外收入约 3×(1000+900)=5700（15 fps），接近把预算提高 57%。

---

## 5. Julia 仿真输出摘要

完整 CSV 位于 `results/`；运行 `src/run_all.sh` 可重算。

### 5.1 文件清单

| 文件 | 内容 |
|---|---|
| `results/availability.csv` | 十国特色在四模式的 `TechLevel/available/前置/所属` |
| `results/opening_times.csv` | 十国特色最早形成战斗力时间（标准/生死斗/海战/巨富） |
| `results/opening_sequences.csv` | 韩国候选开局的准备时间、首单位时间、现金、电力 |
| `results/income_model.csv` | 三阵营矿车/矿厂收益与回本 |
| `results/income_sensitivity.csv` | 采矿周期 16–40 s 敏感性 |
| `results/oil_model.csv` | 巨富油井收益/工程师回本（15 与 45.45 fps） |
| `results/scaling.csv` | 单矿厂/双矿厂/空军开局的 3–5 个单位完成时间 |
| `results/unit_stats.csv` | 关键单位的原始武器数据（每帧 DPS） |
| `results/combat_metrics.csv` | 关键单位的每秒 DPS、burst、TTK、成本效率 |
| `results/lanchester_ground.csv` | 地面 Lanchester 原始场景 |
| `results/optimized_ground_6000.csv` / `_10000.csv` / `_15000.csv` | 同预算地面组合随机搜索 |
| `results/lanchester_naval.csv` | 纯舰炮 Lanchester 基线（不含反导/ASW） |
| `results/naval_opening_times.csv` | 韩国/苏联/尤里海战关键单位最早完成时间 |
| `results/country_decision.csv` | 国家选择结构化对比 |
| `results/korea_tech_matrix.csv` | 韩国关键建筑/单位四模式可达性 |

### 5.2 国家选择表（核心列）

| 国家 | 特色 | 四模式可达 | 标准首出(s) | 巨富首出(s) | 生死斗固定翼 | 海战固定翼 | 定位 |
|---|---|---:|---:|---:|---:|---:|---|
| 美国 | 空降 | 是 | 399.6* | 336.6* | 否 | 否 | 空降兵，4 分钟冷却 |
| **韩国** | **`BEAG`** | **是** | **210.0** | **147.0** | **是** | **是** | **精确打击/反舰** |
| 法国 | 巨炮 | 是 | 243.6 | 180.6 | 否 | 否 | 静态防御 |
| 德国 | `TNKD` | 是 | 302.4 | 218.4 | 否 | 否 | 反重甲 |
| 英国 | 狙击 | 是 | 205.8 | 121.8 | 否 | 否 | 反步兵 |
| 利比亚 | 自爆卡车 | 是 | 319.2 | 235.2 | 否 | 否 | 范围爆破 |
| 伊拉克 | 辐射工兵 | 是 | 197.4 | 113.4 | 否 | 否 | 反步兵/封锁 |
| 古巴 | 恐怖分子 | 是 | 180.6 | 96.6 | 否 | 否 | 廉价自杀 |
| 俄国 | 特斯拉坦克 | 是 | 316.7 | 232.7 | 否 | 否 | 全能地面 |
| 尤里 | 尤里改 | **否（生死斗）** | 417.9 | 344.4 | 否 | 否 | 心灵控制 |

\* 美国为首次空降时间；建筑 `AMRADR` 完成时间为 159.6/96.6 s。

### 5.3 关键战斗表（节选）

| 单位 | 成本 | HP | 甲 | 对重甲 DPS | 对步兵 DPS | 对建筑 DPS | 角色 |
|---|---:|---:|---|---:|---:|---:|---|
| Grizzly | 700 | 300 | heavy | 16.25 | 4.06 | 9.75 | 主战 |
| Rhino | 900 | 400 | heavy | 20.77 | 5.19 | 12.46 | 主战 |
| `TNKD` | 900 | 400 | heavy | 32.14 | 0.64 | 0.64 | 反重甲 |
| `TTNK` | 1200 | 300 | heavy | 27.00 | 27.00 | 13.50 | 全能 |
| `DESO` | 600 | 150 | plate | 3.75 | 37.50 | 0.00 | 反步兵 |
| `TERROR` | 200 | 75 | flak | 112.5/发 | 337.5/发 | 67.5/发 | 自杀 |
| `BEAG` | 1200 | 200 | light | 200/发（5.71 持续） | 200/发 | 150/发 | 空中打击 |
| `ORCA` | 1200 | 150 | light | 150/发（4.29 持续） | 150/发 | 112.5/发 | 韩国不可用 |
| `ZEP` | 2000 | 2000 | medium | 26.25 | 75.00 | 37.50 | 慢速重甲 |
| `DEST` | 1000 | 600 | heavy | 4.91 | 8.18 | 4.91 | 反潜/弱反舰 |
| `SUB` | 1000 | 600 | heavy | 12.50 | 3.12 | 7.50 | 反舰 |
| `AEGIS` | 1200 | 800 | light | 0（不可对海） | 0 | 0 | 仅防空/反导 |
| `DRED` | 2000 | 800 | heavy | 90（估算） | 90 | 31.5 | 远程攻城 |
| `BSUB` | 2000 | 1200 | heavy | 15.00 | 15 | 9.00 | 厚血鱼雷 |

### 5.4 最终建议（面向后续 bot）

1. **国家/协议：** `bot.json` 的 `sides` 声明 `1`（`Alliance`/韩国）；不要改选德国。首步读取 `matchInfo.mode.id` 与 `typeRules`，若 `BEAG` 在某模式 `banned`，不要尝试生产。
2. **标准对战：** 开局 `GAPOWR -> GAREFN -> GAAIRC -> BEAG`；同时补 `GAPILE -> GAWEAP -> Grizzly`。首架 `BEAG` 210 s；敌方 Rhino 约 263 s。用 1–2 架 `BEAG` 骚扰矿车/步兵/落单建筑；敌方有 Patriot 后停止越圈。中后期补第二矿厂、`GADEPT`、`GATECH`（先补第二电厂）、Ore Purifier（仅长局）。部队以 Grizzly+GGI/IFV 为主，`BEAG` 负责侧翼/点杀；不要用 Grizzly 单挑 `TNKD`，用 GGI/IFV/多打少。
3. **生死斗：** 无实验室/船厂/超武；`BEAG` 是唯一固定翼。开局同样 `POWR -> REFN -> GAAIRC -> BEAG`；如果敌方 300 s 内没有防空，继续 2–3 架 `BEAG` 拆矿/拆兵；如果出现 Patriot/Flak，转为 Grizzly+GGI/IFV，`BEAG` 只打另一侧。`NASAM/NAFLAK` 为 TL10，注意敌方可能用；基地防御只有机枪堡/防空，别把步兵/坦克堆在基地里。
4. **海战：** 开局优先 `GAPOWR -> GAREFN -> GAYARD -> DEST`（201.6 s）；同时补 `GAAIRC` 出 `BEAG`（210 s）。苏联潜艇 193.2 s 更早，**必须先出 Destroyer 的 ASW**。中期 `AEGIS`（252 s）保护舰队/反导，`CARRIER` 远程；`BEAG` 只在敌方 Aegis/Sea Scorpion 被压制后反舰。陆上只剩 IFV/GGI/BFRT/Tanya 等；不要造 Grizzly/Rhino。
5. **巨富：** 无矿；先 `GAPOWR -> GAPILE -> GAAIRC -> BEAG`（147 s），或 `GAPOWR -> GAYARD -> DEST`（117.6 s）如果地图是海域；尽早造 `ENGINEER`（75.6 s）占油井。每个油井 Startup 1000、工程师 500，净 +500 且持续现金流；先占近处、有掩体的油井。$10,000 预算分配示例：建筑 `POWR+BARR+AIR+WEAP=4300`；单位 `2 BEAG (2400)+2 Grizzly (1400)+2 GGI (800)+1 Engineer (500)=5100`，总 9400；若水域则 `POWR+YARD+BARR+AIR=3300`，`2 DEST (2000)+1 AEGIS (1200)+1 BEAG (1200)+1 Engineer (500)=4900`，总 8200。不要造天气/核弹（无矿支撑）。
6. **通用：** 每 16 逻辑帧（约 352 ms）决策，600 ms CPU、256 MiB；用 `typeRules.price/buildFrames` 而非硬编码秒数；只用本席观测；不跨局文件。建筑生产单队列、单位/飞机/船厂可并行；现金不足用 `hold/resume`，不要在低现金时乱下单位导致建筑停摆。电力不足时先 `power_toggle` 非必要建筑或补 `GAPOWR`，不要让雷达/防御离线。
7. **攻击窗口：** 标准/生死斗首架 `BEAG` 210 s 是第一个窗口；海战 Destroyer 201.6 s、BEAG 210 s；巨富 BEAG 147 s / Destroyer 117.6 s / Engineer 75.6 s。敌方第一辆主战坦克/潜艇约 193–267 s，`shortGame=true` 下优先拆敌方建造厂/矿厂/船厂/机场，同时用 `BEAG` 点杀落单矿车/工程师。
8. **换边适配：** 用 `matchInfo.map` 的 `width/height/coordinates/theater` 和 `exploredTerrain/terrain` 定位基地、矿区和油井；不要硬编码坐标。不同起始位置使用镜像建造顺序；建筑 `place` 选基地附近合法格；水域地图用 `GAYARD` 开局；纯陆地图用 `GAPILE/GAWEAP` 开局。MCV 可 `deploy/undeploy`，但转移时保留至少一座建筑，避免 `shortGame` 淘汰。

---

## 6. 面向后续 C++ bot 的落地清单

### 6.1 协议与资源

- 每 16 逻辑帧决策一次（约 352 ms；实际以引擎 `intervalFrames × 22 ms` 为准）；单步 CPU 预算 600 ms，默认内存 256 MiB。不要在每步做全图 A*/大规模枚举；开局前/每步只做 O(本单位数/候选数) 的规则匹配与队列选择。
- 只读取本席 `BotView`；对象别名、动作 ID 只对当前观测有效；不要跨 tick 复用；每局独立无状态沙箱，不读写跨局文件。
- 首步处理 `matchInfo`、`typeRules`、`currentOptions`、`map`；`typeRules` 的 `access`、`price`、`buildFrames`、`power`、`prerequisites`、`factories` 优先于硬编码。若 `BEAG.access != allowed`，不要尝试生产。
- `actions` 候选每 tick 重建；批量下令前用 `actions.batch` 检查通道冲突；不要混用单个 `actionId` 与 `actionIds`；不超过 `maxOrdersPerStep`。日志通过 `act.log`，大小计入回复，只记录关键事件。
- `ready` 后按 `BOOT -> 观测 -> act` 循环；`act.tick` 必须等于当前观测 `tick`；无动作用空数组或 `wait`；进程正常读到 EOF 退出。

### 6.2 状态机与规划

推荐四层状态机：

1. **Init**：识别 `mode.id`（`yr:battle` / `yr:meatgrind` / `yr:navalwar` / `yr:megawealth`）、读取 `typeRules`/`map`、部署 MCV、设置集结点。
2. **Opening**：按模式选择 5.4 的开局队列；优先保证电力盈余 ≥0；现金不足时 `hold` 当前队列，不要硬下单位导致建筑停摆。
3. **Economy/Military**：每个矿厂配 1 台矿车（巨富改占油井）；兵营/战车工厂/机场/船厂各自队列并行；保持 500–1000 应急现金用于防守/补防空。
4. **Attack/Endgame**：`shortGame=true`，目标价值按“敌方建造厂 > 矿厂/船厂/机场 > 战车工厂/重工 > 防御”排序；`BEAG` 只打无防空目标；`force_attack`/`attack_move`/`march` 选择遵循 `actions` 候选的 guard/channel。

### 6.3 生产与电力规则

- 建筑生产是单一队列；战车/步兵/飞机/船厂队列可并行。不要在建筑队列未完成时把所有现金投入单位；用 `hold/resume` 控制。
- 每次 `place` 前检查 `placement` 候选与 `Adjacent`/水域限制；建筑应沿基地外缘、靠近矿/油井但不要堵住矿车通道。
- `GAYARD/NAYARD/YAYARD` 为 `WaterBound=yes`，必须放在可通行水域边；若出生点不临水，先确认海岸/移动 MCV，不要在没有船厂放置点时空等船厂队列。
- 电力：每加 `GATECH/GAOREP/GAWEAT/GACSPH/NASAM/ATESLA/GASPYSAT` 前检查 `powerOutput >= powerDrain + 新增消耗`；不足时先 `GAPOWR`，或 `power_toggle` 关掉非必要建筑（如 Ore Purifier/超武）保住雷达与防御。
- 巨富没有矿厂/矿车；不要尝试 `GAREFN/HARV/CMIN/GAOREP`；`GAYARD` 只需 `POWER,GACNST`，`GAAIRC` 需 `GAPILE,GACNST`，按 5.4 的无矿厂序列执行。

### 6.4 韩国单位微操要点

- `GAAIRC` 是 `BEAG` 的 `Dock` 与雷达；`BEAG` 为 `AirportBound`，机场被毁会导致飞机无法降落/损失。把 `GAAIRC` 放在基地内侧，优先维修/重建；不要把 `BEAG` 停放在前线。
- `BEAG` 攻击流程：起飞 → 目标（避开 12 格防空圈）→ 投弹出击 → 立即返航/撤离；`Ammo=1`，不要在目标上空盘旋。每次起飞前检查敌方 `Patriot/Flak/Aegis/Sea Scorpion` 位置（观测 `buildings/enemies` 或最近已知）。
- `BEAG` 目标优先级：落单矿车/矿厂 > 落单工程师 > 无防空步兵群 > 炮兵/V3/Dread > 侧翼建筑；**不要**攻击有 Patriot/Aegis 保护的集群；有防空时让 Grizzly/GGI/IFV 先上。
- Grizzly + GGI/IFV：GGI/IFV 负责对空与反甲；Grizzly 负责正面；不要用 Grizzly 与 `TNKD` 单挑；对 `TNKD` 用 GGI/IFV/多打少，或 `BEAG` 从无防空侧打。
- 海战：Destroyer 负责 ASW/护航；Aegis 负责反导/防空（不能打舰）；Carrier 远程；Dolphin 反潜；`BEAG` 仅在敌方 Aegis/Sea Scorpion 被压制后反舰。不要让 Aegis 单独面对敌舰。
- 维修：`GADEPT` 可修车辆（约 15% 全价/修复），`BEAG` 在 `GAAIRC` 自动再装填；`CMIN` 受击时传送/后撤；不要用矿车探路。

### 6.5 对手与换边适配

- 对手德国 `TNKD`：用 GGI/IFV/多打少；`TNKD` 对步兵/建筑 2%，不要用纯坦克对撞；`BEAG` 打其矿车/后方。
- 对手伊拉克 `DESO`：车辆散开，避免辐射区；用 `BEAG`/IFV/远程火力点杀 `DESO`；不要用 Grizzly 碾压（`DESO Crushable=no`）。
- 对手古巴 `TERROR`/利比亚 `DTRUCK`：部队分散，不要集群；用 `BEAG`/IFV/远程在接近前击杀；基地入口留 `GAPILL`/`NASAM`。
- 对手俄国 `TTNK`：`TTNK` 射程 4、Grizzly 射程 5，利用射程与数量；`BEAG` 打其矿车/后方；不要用单个 Grizzly 1v1（TTNK 27 DPS 对 Grizzly 11.1 s 杀）。
- 对手尤里：`Boomer`/`Giant Squid` 海战强，`YURIPR` 心灵控制；单位分散、先手集火 `YURIPR`/`Boomer`；海战用 Destroyer/Aegis/Carrier 混合。
- 换边：使用 `matchInfo.map` 的 `width/height/coordinates/theater` 与 `exploredTerrain/terrain` 计算基地到矿区/油井的相对方向；建造顺序镜像；不要硬编码地图坐标。MCV 可 `deploy/undeploy`，但至少保留一座建筑，避免 `shortGame` 被淘汰。

### 6.6 失败模式检查

- [ ] 是否误造 `ORCA`（韩国 `ForbiddenHouses=Alliance`）？
- [ ] 是否在 `BEAG.access=banned` 的模式仍造 `GAAIRC` 只等 `BEAG`？
- [ ] 是否在单 `GAPOWR` 下直接造 `GATECH/GAOREP` 导致电力 200/235+？
- [ ] 是否在 `Patriot/Aegis` 圈内反复送 `BEAG`？
- [ ] 是否在巨富造 `GAREFN/HARV/CMIN`（均 TL11）？
- [ ] 是否在生死斗造 `GATECH`/船厂/超武（均 TL11）？
- [ ] 是否忘记巨富工程师占油井/是否把油井工程师当战斗兵送掉？
- [ ] 是否忽略 `shortGame`：只杀单位不拆最后建筑，或被偷家拆光建筑？
- [ ] 是否使用跨 tick 的 `actionId`/对象别名，或超过 `maxOrdersPerStep`？
- [ ] 是否在低现金时把建筑队列与单位队列同时拉满，导致全部停摆？

---

## 7. 局限与后续工作

1. **没有地图文件：** 本阶段工作区只有 INI 与协议文档，没有 `XMP32S8.MAP`、`TOUROFEGYPT.MAP`、`XTsunami.MAP`、`XMP10S4.MAP`。因此采矿周期、油井数量、海域比例、矿区距离均为模型假设/敏感性分析；后续 bot 必须在运行时读取 `matchInfo.map`、`terrain`、`exploredTerrain` 并自适应。
2. **帧率/建造时间：** 规则以分钟/帧混合表达；本报告按 15 fps 换算。VERA 若以 22 ms/帧（45.45 fps）解释帧数，`ProduceCashDelay`、`ROF`、`ReloadRate` 的实际秒数会不同；必须以 `matchInfo.typeRules.buildFrames`、观测到的现金变化和 `production` 进度校准。相对排序和决策逻辑不变。
3. **战斗模型：** Lanchester 是充分混合近似，忽略射程/地形/弹道/过杀/碾压/阵型；`BEAG` 的空中免疫、`Aegis` 反导、Destroyer ASW、Dolphin 反潜、Sea Scorpion 双用途等未完全进入数值模型。不要把表中“A 胜/B 胜”当作硬预测，只用于确定兵种相对价值与开局优先级。
4. **BEAG 的规则风险：** 生死斗/海战保留 `BEAG` 与“纯地面/海战禁用攻击机”的设计意图矛盾；若后续裁判版本或实际引擎门控修正，韩国空中优势会下降。报告给出备选地面方案，但国家选择仍按本阶段提供的 INI 字面确定为韩国。
5. **无实战数据：** 本阶段不允许编写/提交 bot，也没有对局日志；所有预测需在后续实战中校准。建议后续每局记录：`BEAG` 首次完成时间、敌方首个防空时间、`BEAG` 每架出击次数/被击落时间、油井占领时间、现金曲线、`typeRules` 的 `BEAG.access`。

---

## 8. 附录：公式、符号与复现

### 8.1 主要符号

- \(C\)：成本（信用点）；\(m\)：`BuildTimeMultiplier`；\(T\)：时间（秒）。
- \(\Delta\)：武器 `Damage`；\(B\)：`Burst`；\(R\)：`ROF`；\(V_a\)：`Verses` 对装甲 \(a\) 的百分比（`none/flak/plate/light/medium/heavy/wood/steel/concrete/special_1/special_2`）。
- \(L\)：矿车每趟收益；\(\tau\)：采矿周期；\(r=L/\tau\)；\(ROI=C/r\)。
- \(HP\)：单位生命；\(D_{A,B}\)：A 对 B 的每秒伤害；\(TTK=HP_B/D_{A,B}\)。
- \(T_{\text{sortie}}\)：`BEAG` 一次出击周期（含 18 s 再装填与往返飞行，基准 35 s）。
- 油井：\(R(t)=1000+20t/D\)，\(D=100\) 帧；巨富预算 \(B=10000+\sum R_j(t)-\) 建筑/单位支出。

### 8.2 复现命令

```bash
cd /workspace
bash src/run_all.sh
```

依赖：Julia 1.11（仅标准库 `Printf/DelimitedFiles/Statistics/LinearAlgebra`，无外部包）。输出写入 `results/`。

源码：

- `src/arena_model.jl`：INI 解析/合并、单位/建筑属性、建造与采矿仿真。
- `src/run_model.jl`：可用性、开局时间、原始单位表。
- `src/combat_model.jl`：每秒 DPS、burst、TTK、成本效率。
- `src/economy_model.jl` / `src/scaling_model.jl`：经济与扩张仿真。
- `src/lanchester.jl` / `src/optimize_ground.jl`：地面 Lanchester 与同预算搜索。
- `src/naval_model.jl`：纯舰炮基线；`src/naval_opening.jl`：海战开局时间。
- `src/mega_budget.jl`：巨富预算、韩国科技矩阵。
- `src/country_score.jl`：国家选择对比表。
- `src/run_all.sh`：按顺序复现全部结果。

### 8.3 关键证据索引

- `MPBattleMD.ini:9-11`：标准模式仅 `AlliesAllowed=yes`。
- `MPMeatMD.ini:41-107,113-197`：生死斗禁用列表与超武；`BEAG` 无条目。
- `MPNavalMD.ini:34-103,117-136`：海战禁用列表；`BEAG` 无条目。
- `MPMWMD.ini:26-40`：矿石 Growth/Spread=0；`:46-52` 矿车禁用；`:70-98` 无矿厂前置；`:116-121` 尤里矿厂禁用。
- `rulesmd.ini:10747` `[BEAG]`；`:11808` `[GAAIRC]`；`:7476` `[TNKD]`；`:4816` `[DESO]`；`:4768` `[TERROR]`；`:8380` `[DTRUCK]`；`:4278` `[SNIPE]`；`:8330` `[TTNK]`；`:5246` `[YURIPR]`；`:12329` `[AMRADR]`；`:12366` `[GTGCAN]`。
- `rulesmd.ini:30388-30427` 矿石价值；`:7374` `CMIN Storage=20`；`:8236` `HARV Storage=40`；`:9061` `SMIN Storage=20`。
- `rulesmd.ini:12091` `[NASAM]`；`:12142` `[ATESLA]`；`:30803` 起超武/`RechargeTime`。
- `docs/bot-protocol.md`：每步观测/动作、CPU/内存/无状态约束；`examples/cpp-sdk/arena.toml`：消息/动作/`BotView`/`MatchInfo` 字段与限制。

---

**最终国家：韩国（`Alliance`，国家索引 `1`，`sides: [1]`）。**
