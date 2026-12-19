# RA Arena 第二赛季 · 准备阶段报告：数学建模与仿真

> 读者：没有本阶段上下文的“未来的我”（同型号模型）。本报告自包含：规则事实（逐条来自 `rulesmd.ini` 与四个模式覆盖 INI）、模型、Julia 仿真结果、以及可以直接翻译成 C++ bot 的决策规则。
> 源码与原始输出：`work/model.jl`、`work/results.txt`（副本在 `julia/`），规则摘录 `work/tech_notes.md`、`work/naval_notes.md`。运行：`julia work/model.jl`（Julia 1.11，仅标准库，约 10 s）。

---

## 0. 结论速览（TL;DR）

| 项目 | 决定 |
|---|---|
| **国家** | **8 = 俄国（Russians）**，`bot.json` 中 `sides` 声明 Russians / 8 |
| 核心经济开局 | 基地车展开 → 电厂 NAPOWR → 矿场 NAREFN → 兵营 NAHAND → 战车工厂 NAWEAP → 第 2 矿场 → 电厂 → 第 2 战车工厂（巨富模式除外） |
| 主战部队（标准/生死斗/巨富） | 犀牛坦克 HTNK ≈60% 预算 + 动员兵 E2 ≈20% + 防空步兵 FLAKT ≈20%（有雷达后），小量磁能坦克 TTNK 用于对步兵/建筑 |
| 海战模式主力 | 陆上：磁能坦克 TTNK（HTNK 在海战被禁用！）+ E2 + 防空履带车 HTK；海上：台风潜艇 SUB（性价比最高的舰船）+ 海蝎 HYD 防空护航 |
| 巨富模式 | 不能造矿场/矿车；10000 初始资金 + 油井是唯一收入 → 先出兵营+工程师占油井，战车工厂（巨富下只需 NAHAND）直接爆 HTNK |
| 首次进攻时机（模型预测） | 第 5 辆 HTNK 约在 6.7 游戏分钟（≈6000 帧）；第 8–9 辆约 9 分钟 → 9 分钟左右第一次全军推进 |

---

## 1. 国家选择及理由：俄国（8, Russians）

### 1.1 决策依据（全部可追溯到 INI + `model.jl` 第 1、8、9、10 节）

1. **四个模式全部可用且都有强力专属/主力单位**  
   - 磁能坦克 TTNK（`RequiredHouses=Russians`，1200，300 HP heavy，TankBolt 135 伤害/ROF 75/射程 4，Electric 弹头对 none/flak/plate/medium/heavy 全为 100%，对 light 85%）。**没有任何模式覆盖 INI 禁用 TTNK**。  
   - 海战模式 `MPNavalMD.ini` 禁用了 HTNK、MTNK、LTNK、APOC、V3、MGTK、SREF 等全部常规主战坦克。此时其他苏军国家地面只剩 HTK（防空履带车，对重甲 10%）、SHK、DESO（对重甲 10%）。**俄国是唯一在海战模式仍有重甲主战坦克的苏军国家**；盟军只有德国 TNKD 有类似待遇。  
   - 模型第 8 节：各国在四模式中“最好地面单位对重甲的 Lanchester 效率 F”的**最小值**：德国 1058、美/韩/法/英 625、俄/古/利 433、伊拉克 104、尤里 91。俄国的唯一短板是海战模式；但第 10 节混编仿真显示：俄国海战混编 `TTNK.7+E2.3` 对随机敌军胜率 81%，对德国最佳海战混编 `TNKD.6+E1.4` 的方阵比 R = 1.38（俄胜）。
2. **苏军科技树数值优势**  
   - HTNK（900，400 HP，120mm 90 伤害/ROF 65/射程 5.75）对盟军 MTNK（700，300HP，65/60/5）等价成本交换比 R=1.02，带射程优势的时间步仿真 10k vs 10k **HTNK 胜，剩余 +3080 资金**。  
   - 苏军矿车 War Miner（HARV）`Storage=40`（=1000 资金/趟），有 20mm 自卫武器；盟军 Chrono Miner `Storage=20`（500/趟，但可传送回矿场）。  
   - 苏军海军 SUB 是全游戏性价比最高的舰船（第 1 节海军矩阵：SUB 对 DEST R=1.60，对 BSUB R=1.29）。
3. **头对头仿真（第 10 节，10k 预算 square-law 比值，>1 俄胜）**  
   - 俄 `HTNK.6 E2.2 FLAKT.2` vs 德 `TNKD.6 E1.4` = 1.22；vs 德 `TNKD.5 MTNK.3 GGI.2` = 1.42；vs 盟 `MTNK.6 E1.2 GGI.2` = 1.43；vs 尤里 `LTNK.6 YTNK.4` = 1.45。  
   - 对 2000 组随机敌军组合 Monte Carlo：俄 `HTNK.6 E2.2 FLAKT.2` 胜率 82.9%（p10 R=0.85），德国最佳 `TNKD.6 E1.4` 69.8%（p10 0.62）。
4. **工程性**：苏军开局只有一条简单的“电-矿-兵-车”链；主力只靠一种坦克 + 两种步兵就足够，bot 逻辑最简单、最鲁棒。苏军电厂 600 元/150 电，比盟军 800/200 单价略低。

> 备选（若后续实测发现俄国明显吃亏）：**德国（3）**。TNKD 对重甲 F=1058 全场最高、四模式都不禁用，但 UltraAP 对步兵/建筑只有 2%，必须配大量 GI 才能拆家。

---

## 2. 规则事实（数据来源：`ini/rulesmd.ini` + 模式覆盖）

### 2.1 全局经济/生产参数
| 参数 | 值 | 用途 |
|---|---|---|
| `BuildSpeed` | 0.7 分钟 / 1000 元 | 生产时间 ∝ 成本 |
| `MultipleFactory` | 0.8（累乘） | 第 n 个同类工厂：时间 × 0.8^(n-1) |
| `LowPowerPenaltyModifier`/`Min/MaxLowPowerProductionSpeed` | 1 / 0.5 / 0.8 | 缺电时生产速度 50–80%，**永远别缺电** |
| `RefundPercent` | 50% | 卖建筑返还一半 |
| 矿石 Riparius `Value` / 宝石 Cruentus `Value` | 25 / 50 每包 | 矿车 40 包 = 1000（矿）/2000（宝石） |
| `HarvestersPerRefinery` | 2（AI 参考） | |
| 油井 CAOILD | 占领 +1000，此后每 100 帧 +20 | 0.2 元/帧 ≈ 180 元/游戏分钟（900 帧） |
| `ReloadRate` | 0.3 分钟/弹药 | 黑鹰 BEAG 1 发/架次 |
| 超武 Recharge（分钟） | 核弹 10、铁幕 5、闪电风暴 10、超时空 7、心灵控制 10、基因突变 5、伞兵 4、侦察机 4、力场护盾 5 | |
| `matchInfo.typeRules` | 提供 `price`、`buildFrames`、`prerequisites`、`access` | **实战中以此为准**校准模型的时间参数 |

### 2.2 四种模式的真实差异（逐条来自覆盖 INI）
| 模式 | 地图 | 覆盖内容 | 对俄国的影响 |
|---|---|---|---|
| 标准对战 `yr:battle` | XMP32S8 冰天雪地 | `MPBattleMD.ini` 无覆盖 | 全科技树：HTNK、TTNK、APOC、V3、基洛夫、核弹、铁幕、工业工厂全可用 |
| 生死斗 `yr:meatgrind` | TOUROFEGYPT 埃及之旅 | TL=11 禁用：APOC、V3、ZEP(基洛夫)、BORIS、IVAN、TANY、YURI、SPY、GHOST、CLEG、JUMPJET、ORCA、MGTK、SREF、SCHP、TELE、MIND、DISK、CAOS、YURIPR、PCV、AMCV、SMCV（不能再造基地车）、BFRT；全部**作战实验室 NATECH/GATECH/YATECH**、**全部船厂**、TESLA/ATESLA 磁暴/光棱塔、NANRCT 核电、NACLON、YAPSYT、GAROBO、GASPYSAT、GAGAP、GAOREP、全部超武；NASAM/NAFLAK 降为 TL10 仍可造 | **可用**：NAPOWR、NAREFN、NAHAND、NAWEAP、NARADR、NADEPT、NALASR 哨戒炮、NAFLAK、NABNKR、E2、SHK、FLAKT、DOG、SENGINEER、TERROR(古巴)、HTNK、HTK、TTNK（需雷达）、DRON。**没有实验室 → 没有超武、没有 APOC**，纯 HTNK/TTNK 消耗战；不能补造 MCV → 基地车是唯一 CY，必须保护 |
| 海战 `yr:navalwar` | XTsunami 海啸 | TL=11 禁用：APOC、MGTK、V3、SREF、**HTNK、MTNK、LTNK**、JUMPJET、ZEP、SHAD、ORCA、CLEG、TELE、MIND、DISK、CAOS、SCHP；全部超武 | 地面主战只剩 **TTNK**（俄专属）、HTK、SHK、E2、FLAKT；船厂、NATECH 可用 → SUB、HYD、DRED、SQD、SAPC 可造；没有超武 |
| 巨富 `yr:megawealth` | XMP10S4 深水炸弹 | 四种矿 `GrowthPercentage=0`、`SpreadPercentage=0`；TL=11 禁用 HARV、CMIN、SMIN、**GAREFN/NAREFN/YAREFN 矿场**、GAOREP；前置改写：`NAWEAP=NAHAND,NACNST`、`NARADR=NAHAND,NACNST`、`NAYARD=POWER,NACNST`、`NAINDP=NATECH,NACNST` 等；工程师 `AllowedToStartInMultiplayer=yes` | **不能采矿**。收入 = 初始 10000 + 油井 + 卖建筑。战车工厂不再需要矿场；超武全开（但 5000 的核弹几乎买不起） |

> 注意：任务描述称巨富模式“侧重初始资金与油井”。地图上的矿石仍存在但没有矿场就无法变现，所以 bot 在巨富模式**绝不能尝试建造矿场**（`access=banned`，下令会 invalid_action）。

### 2.3 关键单位数据（俄国可用 + 主要敌人）
| 单位 | 成本 | HP/装甲 | 速度 | 武器：伤害/ROF(帧)/射程/弹头 | 前置 |
|---|---|---|---|---|---|
| E2 动员兵 | 100 | 125 flak | 4 | 15/20/4 SA 类 | NAHAND |
| FLAKT 防空兵 | 300 | 100 none | 4 | 20/20/5 FlakTWH(对步兵150%，重甲10%) + 防空 | NAHAND+NARADR |
| SHK 磁暴步兵 | 500 | 130 plate | 4 | 50/60/3 Shock | NAHAND（TL5） |
| HTK 防空履带车 | 500 | 180 heavy | 8 | 25/25/5 FlakTWH + 防空 | NAWEAP |
| **HTNK 犀牛** | 900 | 400 heavy | 6 | 90/65/5.75 AP（重甲100%，步兵25%） | NAWEAP |
| **TTNK 磁能坦克** | 1200 | 300 heavy | 6 | 135/75/4 Electric（几乎全100%，木质建筑50%） | NAWEAP+NARADR，俄专属 |
| APOC 天启 | 1750 | 800 heavy | 4 | 100×2/80/5.75 + 防空导弹 | NAWEAP+NATECH（仅标准/巨富） |
| SUB 台风潜艇 | 1000 | 600 heavy | 4 | 100/120/7 APSplash，隐形，可打潜艇 | NAYARD |
| HYD 海蝎 | 600 | 400 heavy | 8 | 防空为主，对舰 10% | NAYARD+NARADR |
| DRED 无畏舰 | 2000 | 800 heavy | 4 | 2×300 导弹，射程 25（最小 8） | NAYARD+NATECH |
| 敌 MTNK 灰熊 | 700 | 300 heavy | 7 | 65/60/5 AP | GAWEAP |
| 敌 TNKD 坦克杀手 | 900 | 400 heavy | 5 | 150/70/5 UltraAP（对步兵/建筑 2%） | 德国 |
| 敌 GGI 守护兵 | 400 | 100 none | 3 | 40/40/8 GUARDWH（重甲100%） | GAPILE |
| 敌 BEAG 黑鹰 | 1200 | 200 light | 14 | 200/10/6，1 弹/架次 | 韩国，海战未禁用 |
| 敌 DEST 驱逐舰 | 1000 | 600 heavy | 6 | 60/110/8 + 反潜鱼鹰 | GAYARD |

建筑：NAPOWR 600/+150 电；NAREFN 2000/-50（送一台矿车）；NAHAND 500/-10；NAWEAP 2000/-25；NARADR 1000/-50；NATECH 2000/-100；NAINDP 2500/-200（单位 -25%）；NANRCT 1000/+2000；TESLA 1500/-75（200 伤害/射程 7，可打舰船）；NALASR 500/0；NAFLAK 1000/-50（只防空）；NAYARD 1000/-20；NAMISL 5000/-200；NAIRON 2500/-200。

---

## 3. 数学模型

### 3.1 战斗：Lanchester 平方律 + 装甲修正
- 单发有效伤害：`d_ij = Damage_i × Burst_i × Verses[warhead_i][armor_j]`；每帧 DPS：`dps_ij = d_ij / ROF_i`。
- 平方律：同等预算 C 下，A 的战斗力 `E_A = n_A² · dps_AB · hp_A`，`n_A = C/cost_A`。  
  **等价成本交换比** `R(A,B) = sqrt( (dps_AB·hp_A/cost_A²) / (dps_BA·hp_B/cost_B²) )`，R>1 则 A 在等额投入下获胜；A 剩余兵力比例 ≈ `sqrt(1 − 1/R²)`。
- 混编：`dA = Σ_i n_i Σ_j (hp_j n_j / HP_B) dps_ij`（火力按敌方 HP 份额分配），`R_mix = sqrt(dA·HP_A / (dB·HP_B))`。
- 时间步仿真（第 3 节）：额外加入射程差带来的“先手自由射击时间” `lead = |r_A − r_B|·k / v_min`，离散 dt=1 帧积分。
- 信用效率指标 `F = dps × hp / cost² × 10⁶`（越高越好，平方律下等价成本的“战斗力密度”）。

### 3.2 经济：采矿周期模型
- 矿车周期：`T_cycle = T_load + 2·d·f_c + T_dock`（帧），参数估计 `T_load=600, f_c=7 帧/格, T_dock=150`。  
- War Miner 每趟 1000 元：`income = 1000 / T_cycle`；d=12 格时 ≈1.09 元/帧 ≈ 980 元/游戏分钟/台。
- 生产时间：`t = cost/1000 × 0.7 × 900 帧 × 0.8^(nf−1)`（假设 900 逻辑帧/游戏分钟；**以 `matchInfo.typeRules[].buildFrames` 校准**）。得：HTNK 567 帧、TTNK 756、NAPOWR 378、NAREFN/NAWEAP 1260；双车厂 HTNK 454。
- 建造为“边造边扣钱”：每帧扣款 `cost/t`，资金不足时停滞。

### 3.3 巨富预算模型
- 收入只有油井：`V(k,T) = Σ_k (1−p)·(1000 + 0.2·(T−t_cap)·900) − 500k`，工程师 500 元，损失概率 p≈0.15。
- 结论：每个可达油井在 10 分钟视野内期望净值 ≈+1500，20 分钟 ≈+3000 → **所有可安全到达的油井都应占领**（k = 可达数）。

### 3.4 假设与局限（请务必阅读）
1. 平方律忽略：碾压（所有坦克 `Crusher=yes`，可碾步兵！）、溅射（AP/HE/Flak 有 CellSpread）、射程/走位、老兵（`VeteranRatio=3`，战斗力×1.1、ROF×0.6、装甲×1.5）。**因此模型高估了廉价步兵（E2 的 R 值高达 2–10 是假象）**——实战中步兵会被坦克碾压和溅射清理。报告中的推荐比例已经人为把步兵上限压在 20–30%。
2. 帧/分钟换算（900 帧/分）与采矿参数是估计值，需在第一局对局中用 `frame` 和 `credits` 增量校准。
3. 未建模空军/超武的具体伤害，只做了定性分析。

---

## 4. Julia 仿真结果（摘自 `results.txt`）

### 4.1 等价成本交换比（行 vs 列，>1 行胜）节选
```
        MTNK  TNKD  GGI   HTNK  TTNK  LTNK  FV    E1
HTNK    1.02  0.80  0.52  1.00  1.35  1.02  1.62  0.54
TTNK    0.75  0.60  0.77  0.74  1.00  0.75  1.28  0.80
FLAKT   0.82  2.29  3.65  0.81  0.54  0.82  1.10  0.84
HTK     0.33  0.26  1.31  0.32  0.44  0.33  1.49  1.36
SHK     2.09  4.52  1.86  2.06  1.07  2.09  0.81  0.48
海军：SUB vs DEST 1.60, SUB vs BSUB 1.29, SUB vs HYD 2.12, BSUB vs DEST 1.24
```
解读：
- HTNK 与 MTNK/LTNK 势均力敌（1.02），但 HTNK 射程 5.75 > 5，时间步仿真中 11 HTNK 对 14 MTNK **净胜 3080 元**。
- **TNKD 克 HTNK（0.80）**；对德国时不要只出坦克，加 E2/FLAKT（TNKD 对步兵 2%）——FLAKT vs TNKD 2.29。
- **GGI 克 HTNK（0.52）**；对盟军 GGI 海用 FLAKT（3.65）/HTK（1.31）/碾压。
- TTNK 纯性价比对坦克不如 HTNK（0.74），优势在“对什么都 100%”：打步兵（vs E1 0.80 而 HTNK 0.54）、打 FV（1.28）。
- 海军：SUB 是最优舰船。

### 4.2 信用效率 F（×10⁶）
| 单位 | F vs 重甲 | F vs 步兵 | F vs 木质建筑 |
|---|---|---|---|
| HTNK | 684 | 171 | 444 |
| TTNK | 375 | 375 | 188 |
| APOC | 653 | 163 | 653 |
| FLAKT | 111 | 1667 | 333 |
| E2 | 2344* | 9375* | 7031* |
| SUB | 500 | 125 | 325 |
| TNKD(敌) | 1058 | 21 | 21 |
（*E2 未计入碾压/溅射，严重高估）

### 4.3 建造序列仿真（苏军，10000 起始，矿距 12 格，HTNK 连续生产）
| 序列 | 6 分钟坦克 | 9 分钟 | 12 分钟 | 15 分钟 | 第 1 辆 | 第 5 辆 | 15 分钟余额 |
|---|---|---|---|---|---|---|---|
| A 电-矿-兵-车 | 3 | 8 | 13 | 18 | 4.20 | 6.73 | 1526 |
| B A + 第2矿 | 3 | 8 | 13 | 18 | 4.20 | 6.73 | 9339 |
| C 电-矿-兵-矿-车 | 1 | 6 | 11 | 15 | 5.61 | 8.13 | 12717 |
| E B + 2 台额外矿车 | 0 | 5 | 10 | 14 | 6.18 | 8.70 | 28246 |
| **F B + 电 + 第2车厂** | 3 | **9** | **15** | **21** | 4.20 | 6.73 | 3874 |
| G F + 第3矿 + 2矿车 | 0 | 6 | 12 | 18 | 6.18 | 8.33 | 28020 |

结论：
1. **车厂先于第 2 矿场**（A/B 比 C 早 1.4 分钟出第一辆坦克）。
2. 单车厂产能上限约 1.6 辆 HTNK/分钟（≈1430 元/分），约等于 1.5 台矿车的收入；B 序列 15 分钟时已经**积压 9000+ 元** → 产能才是瓶颈，**第 2 战车工厂（F）是最优的中期投资**（15 分钟 21 辆 vs 18 辆）。
3. 规则：`若 credits > 3000 且持续上升 → 增加工厂（车厂/兵营）；若 credits < 500 且工厂空转 → 增加矿车/矿场`。矿车回本仅 1.3–1.7 分钟，矿场+送车 1.9–2.4 分钟，都很快，但只有在工厂能把钱花掉时才有意义。
4. 矿距敏感性：6→30 格单矿车收入 1.20→0.85 元/帧（−30%），优先选最近矿区建矿场。

### 4.4 巨富仿真
| 油井数 | 15 分钟 HTNK 数（POW-BAR-WF，全部余钱造坦克） |
|---|---|
| 0 | 7 |
| 2 | 13 |
| 4 | 19 |
油井每口在 15 分钟内值 ≈ 3 辆 HTNK，**油井就是巨富模式的胜负手**。

### 4.5 Monte Carlo（2000 组随机 3 兵种敌军，10k vs 10k）
| 俄军混编 | 胜率 | 中位 R | p10 R |
|---|---|---|---|
| HTNK 1.0 | 40.6% | 0.93 | 0.50 |
| TTNK 1.0 | 31.1% | 0.86 | 0.61 |
| HTNK .6 + TTNK .4 | 42.2% | 0.95 | 0.62 |
| HTNK .7 + FLAKT .3 | 54.0% | 1.02 | 0.67 |
| **HTNK .6 + E2 .2 + FLAKT .2** | **82.9%** | 1.35 | 0.85 |
| 海战 TTNK .7 + E2 .3 | 81.0% | 1.37 | 0.83 |
| 海战 TTNK .6 + SHK .2 + FLAKT .2 | 16.0% | 0.88 | 0.53 |
结论：纯坦克很容易被克制；**坦克为骨架 + 廉价步兵吸收火力/对步兵**明显更稳健（但考虑碾压，步兵比例不宜 >30%）。

---

## 5. 面向 bot 的分模式执行手册

### 5.0 通用框架（每 16 帧决策一次）
1. **第 1 步**：解析 `matchInfo.mode.id`（`yr:battle/meatgrind/navalwar/megawealth`）与 `map.name`，选择模式剧本；缓存 `typeRules`（`access=banned` 的绝不下单；用 `buildFrames` 校准时间）。
2. 每 tick 优先级：①放置已完成建筑（place）②电力：`powerOutput − powerDrain < 50` 时立刻造 NAPOWR（缺电生产降速 20–50%，防御也停）③建筑队列下一项 ④车厂/兵营队列 ⑤部队指挥。
3. 每步订单上限 `maxOrdersPerStep`；建筑通道、每类生产通道每步各一个，避免 `duplicate_channel`。
4. 部队状态机：`集结(rally 在基地前沿) → 达到阈值 N 后 attack_move 至敌方基地 → 战损 > 60% 撤回集结点`。
5. 目标优先级（attack）：敌方矿车/矿场（经济）> 敌方战车工厂 > 建造场 CY > 电厂。TTNK 优先打步兵，HTNK 优先打坦克（按 4.1 的 R 矩阵选择）。
6. CPU：所有模型是闭式公式/查表，每步 O(units²) 即可，远低于 600 ms；内存 <10 MiB。不得跨局存储。

### 5.1 标准对战（XMP32S8，`yr:battle`）
- 开局（10000 元）：MCV deploy → NAPOWR → NAREFN → NAHAND → NAWEAP → NAREFN → NAPOWR → NARADR → NAWEAP#2 → NAPOWR（按电力触发）。
- 兵营：NAHAND 完成后先 2 个 E2 侦察，再 1 个 SENGINEER 去占最近的油井（若有）；有雷达后持续 FLAKT/E2，维持步兵 ≈ 部队价值的 30–40%。
- 车厂：先补到 2 台矿车/矿场（第一台送），之后连续 HTNK；有雷达后每 3 辆 HTNK 夹 1 辆 TTNK。
- 进攻：模型预测 6.7 分钟有 5 辆 HTNK、9 分钟 9 辆（序列 F）。**阈值：8 辆坦克 + 步兵即首攻**，以后每 6 辆增援一次波次。
- 中后期（余额 > 4000 且已 2 车厂）：NATECH → NAINDP（单位 −25%，在后续花费 > 10000 后回本）→ 视资金 NAIRON（2500）/ NAMISL（5000，10 分钟冷却，目标=敌方 CY/车厂群）。APOC 只在资金溢出时补充（F 与 HTNK 相当但 HP 800 抗溅射/老兵价值高）。
- 防御：NALASR/TESLA 只在被骚扰时建 1–2 个于矿场旁；FLAKT/NAFLAK 防盟军空军/基洛夫。对手若是盟军守护兵 GGI 海 → 多出 FLAKT/HTK、用坦克碾压。

### 5.2 生死斗（TOUROFEGYPT，`yr:meatgrind`）
- 无实验室、无超武、无船厂、无磁暴/光棱塔、**无法补造 MCV**、无天启/V3/基洛夫。可用：HTNK、TTNK、HTK、E2、SHK、FLAKT、DOG、TERROR(仅古巴)、哨戒炮、NAFLAK。
- 这是纯经济+坦克数量的比拼：执行序列 F（2 矿 2 车厂），再按 4.3 规则扩张到 3 矿 3 车厂（模型：钱积压>3000 就加工厂）。
- 兵种：HTNK .6 + E2 .2 + FLAKT .2；对德国 TNKD 增加 E2/SHK；对盟军 GGI 增加 HTK/FLAKT。
- CY 是唯一建造场且不能再生 → 永远在 CY 周围保留 2 辆坦克 + 1–2 座哨戒炮。NADEPT 维修厂（800）值得造：坦克维修比重造便宜（`RepairPercent=15%`）。
- 预测：对局时长较长（消耗战），第 15 分钟时双方都在 20 辆坦克量级，**胜负取决于工厂数与交战时的射程/集中度**。

### 5.3 海战（XTsunami，`yr:navalwar`）
- **HTNK 被禁用！** 车厂主力换成 TTNK（需 NARADR，所以雷达是第 5 个建筑）+ HTK（对空/对步兵）。
- 开局：NAPOWR → NAREFN → NAHAND → NAWEAP → NARADR → NAYARD（1000，需 PROC+POWER）→ NAREFN → NAPOWR → NAYARD#2/NAWEAP#2。
- 海军：SUB 为主（等价成本对 DEST 1.60、对 BSUB 1.29、隐形）；每 3 SUB 配 1 HYD（防黑鹰 BEAG：韩国黑鹰在海战**未被禁用**，200 伤害/发）。DRED（2000，射程 25）用于后期轰炸岸上建筑，但必须有 SUB/HYD 护航——它打不到潜艇。
- 岸防：TESLA（200 伤害/射程 7，对重甲 100%，可打舰船）放在船厂/矿场的海岸边；**NAFLAK 不能打船**（`NavalTargeting=6`），只用于防空。
- 陆军：TTNK .7 + E2 .3（MC 胜率 81%）；对德国 TNKD 加 HTK/E2。
- 两栖：SAPC（900，载 12）可运 TTNK/步兵突袭敌方岛基；仅在海面已控制时使用。
- 没有超武，战役更依赖海面控制。

### 5.4 巨富（XMP10S4，`yr:megawealth`）
- 禁用矿场/矿车，矿石不生长，**收入 = 10000 + 油井（+1000 占领, 0.2 元/帧）+ 卖建筑（50%）**。
- 开局：MCV deploy → NAPOWR（600）→ NAHAND（500）→ 立即 SENGINEER ×N（N=地图上可安全到达的油井数，每个 500，占领即回本 +500）→ NAWEAP（2000，巨富只需兵营）→ HTNK 连产。剩余 ≈ 6900 → 7 辆 HTNK（无油井时 15 分钟 7 辆；2 口油井 13 辆；4 口 19 辆）。
- 不要造 NARADR（1000）除非要 TTNK/FLAKT；不要造实验室/超武（5000 核弹 = 5.5 辆 HTNK），除非油井 ≥4 口且已领先。
- 敌方油井也是关键目标：用坦克 attack 敌方占领的油井（摧毁其收入），用工程师重新占领中立/被毁后的井。
- 资金耗尽后可卖掉兵营/多余电厂换兵（50%）。
- 预测：巨富局部队规模小（10–20 辆坦克），**第一次大规模交战往往决定胜负**；集中全部坦克一次性进攻比分波更优（平方律 n² 优势）。

---

## 6. 可验证的预测（后续对局校准清单）
| # | 预测 | 如何验证 |
|---|---|---|
| P1 | HTNK `buildFrames` ≈ 567（1 车厂），双车厂 ≈ 454 | 读 `matchInfo.typeRules` / 计时 |
| P2 | 序列 F：第 1 辆 HTNK ≈ 3800 帧，第 5 辆 ≈ 6000 帧 | 日志记录 frame |
| P3 | 单台 War Miner 收入 0.85–1.2 元/帧（取决于矿距） | credits 增量 / 帧数，无生产时测 |
| P4 | 只有 1 车厂时 12 分钟后余额持续 >5000 → 应加车厂 | 观察 credits |
| P5 | 11 HTNK vs 14 MTNK 等额对战 HTNK 胜并残存约 30% | 对局回放/战损 |
| P6 | 巨富每口油井 15 分钟 ≈ 3700 元 | credits 记录 |
| P7 | 海战 SUB 对 DEST 等额获胜 | 实战 |
| P8 | 纯坦克对 GGI/TNKD 为主的敌人会输；加入 20–30% 步兵后改善 | 对局胜负统计 |

若校准结果偏差 >30%，修改 `model.jl` 中 `FPM`、`harvcycle` 参数重跑即可。

---

## 7. 文件清单
- `work/model.jl`：全部模型（数据表、R 矩阵、F 效率、时间步对决、混编优化、建造序列事件仿真、回本、巨富油井、国家评分、Monte Carlo）。
- `work/results.txt`：完整输出。
- `work/tech_notes.md`：四模式下所有建筑可用性、超武冷却、国家专属单位、科技建筑效果。
- `work/naval_notes.md`：全部舰船/岸防数据与海战克制关系。

---

## 附录 A：完整 Julia 源码（work/model.jl，可直接复制运行）

```julia
# RA Arena S2 prep — mathematical model & simulation (Julia 1.11, stdlib only)
# Run: julia model.jl  > results.txt
using Printf, Random, Statistics

# ---------------- 1. Data (from rulesmd.ini + mode overrides) ----------------
# Armor index order of Verses=: none,flak,plate,light,medium,heavy,wood,steel,concrete,sp1,sp2
const ARM = Dict("none"=>1,"flak"=>2,"plate"=>3,"light"=>4,"medium"=>5,"heavy"=>6,"wood"=>7,"steel"=>8,"concrete"=>9,"special_1"=>10)
const WH = Dict(
 "AP"      =>[.25,.25,.15,.75,1,1,.65,.45,.60,.60,1],
 "UltraAP" =>[.02,.02,.02,1,.40,1,.02,.02,.02,.02,1],
 "Electric"=>[1,1,1,.85,1,1,.5,.5,.5,2,1],
 "HE"      =>[1,1,1,.70,.70,.35,.75,.40,.20,.80,1],
 "SA"      =>[1,.8,.8,.5,.25,.25,.75,.5,.25,1,1],
 "GUARDWH" =>[.2,.2,.2,1,.5,1,.1,.1,.1,1,1],
 "FlakTWH" =>[1.5,1.25,1,.6,.1,.1,.3,.2,.1,1,1],
 "Rad"     =>[1,1,1,.2,.15,.10,0,0,0,1,1],
 "Prism"   =>[2,1,1,1,1,1,.5,.5,.5,2,1],
 "ORCAAP"  =>[1,1,1,1,1,1,1,1,.75,1,1],
 "ApocAP"  =>[.25,.25,.25,.75,1,1,1,1,.7,.6,1],
 "ARTYHE"  =>[1,.8,.6,1,.6,.6,1,1,.6,1,1],
 "APSplash"=>[.25,.25,.25,.75,1,1,.65,.65,.60,.25,1],
 "GattWH"  =>[1,.8,.7,.5,.3,.1,.1,.05,.03,2,.5],
 "Shock"   =>[1,1,1,.85,1,1,.5,.5,.5,2,1],
)
struct W; dmg::Float64; rof::Float64; rng::Float64; wh::String; burst::Int; end
struct U; code::String; side::Symbol; cost::Float64; hp::Float64; armor::String; speed::Float64; w::Vector{W}; dom::Symbol; end
# dom = :land / :naval / :air ; side :A allied, :S soviet, :Y yuri ; house-specific in comments
UNITS = [
 U("E1",:A,200,125,"none",4,[W(15,20,4,"SA",1)],:land),
 U("GGI",:A,400,100,"none",3,[W(40,40,8,"GUARDWH",1)],:land),          # deployed missile mode
 U("MTNK",:A,700,300,"heavy",7,[W(65,60,5,"AP",1)],:land),
 U("FV",:A,600,200,"light",10,[W(25,50,6,"HE",2)],:land),
 U("TNKD",:A,900,400,"heavy",5,[W(150,70,5,"UltraAP",1)],:land),       # Germany only
 U("SNIPE",:A,600,125,"none",4,[W(125,150,14,"SA",1)],:land),          # UK (HollowPoint ~ inf only; SA used as proxy vs inf)
 U("E2",:S,100,125,"flak",4,[W(15,20,4,"SA",1)],:land),                 # M1Carbine ~ M60
 U("SHK",:S,500,130,"plate",4,[W(50,60,3,"Shock",1)],:land),
 U("FLAKT",:S,300,100,"none",4,[W(20,20,5,"FlakTWH",1)],:land),
 U("HTK",:S,500,180,"heavy",8,[W(25,25,5,"FlakTWH",1)],:land),
 U("HTNK",:S,900,400,"heavy",6,[W(90,65,5.75,"AP",1)],:land),
 U("TTNK",:S,1200,300,"heavy",6,[W(135,75,4,"Electric",1)],:land),     # Russia only
 U("DESO",:S,600,150,"plate",4,[W(125,50,6,"Rad",1)],:land),           # Iraq only
 U("APOC",:S,1750,800,"heavy",4,[W(100,80,5.75,"ApocAP",2)],:land),
 U("LTNK",:Y,700,300,"heavy",7,[W(65,60,5,"AP",1)],:land),
 U("YTNK",:Y,600,210,"light",6,[W(25,16,6,"GattWH",1)],:land),
 U("BEAG",:A,1200,200,"light",14,[W(200,10,6,"ORCAAP",1)],:air),       # Korea only; 1 shot/sortie
 U("DEST",:A,1000,600,"heavy",6,[W(60,110,8,"ARTYHE",1)],:naval),
 U("SUB",:S,1000,600,"heavy",4,[W(100,120,7,"APSplash",1)],:naval),
 U("HYD",:S,600,400,"heavy",8,[W(25,25,5,"FlakTWH",1)],:naval),
 U("BSUB",:Y,2000,1200,"heavy",5,[W(60,120,7,"APSplash",2)],:naval),
]
const UD = Dict(u.code=>u for u in UNITS)
# Mode availability (TechLevel=11 lists from MPMeatMD / MPNavalMD / MPMWMD)
const MEAT_OFF  = Set(["APOC","V3","MGTK","SREF","TANY","BORIS","GHOST","IVAN","SPY","YURI"])  # + all battle labs, yards, tesla/prism coils
const NAVAL_OFF = Set(["APOC","MGTK","V3","SREF","HTNK","MTNK","LTNK"])
const MW_OFF    = Set(["HARV","CMIN","SMIN"])           # + refineries, ore purifier
avail(u,mode) = mode==:meat  ? !(u in MEAT_OFF) && !(u in ["DEST","SUB","HYD","BSUB"]) :
                mode==:naval ? !(u in NAVAL_OFF) : true

# ---------------- 2. Combat model (Lanchester square law) ----------------
# DPS of a on b (damage per logic frame): dmg*burst*verses/rof
dps(a::U,b::U) = maximum(w->w.dmg*w.burst*WH[w.wh][ARM[b.armor]]/w.rof, a.w)
# Fighting strength per credit^2 (square law, equal budgets): F = dps*hp/cost^2
# Exchange advantage of a over b at equal spending: R = sqrt(dps_ab*hp_a/cost_a^2 / (dps_ba*hp_b/cost_b^2))
function R(a::U,b::U)
    x = dps(a,b)*a.hp/a.cost^2; y = dps(b,a)*b.hp/b.cost^2
    y==0 && return Inf; x==0 && return 0.0
    sqrt(x/y)
end
# Lanchester time-stepped duel with range/closing: returns survivors-cost fraction for side a
function duel(a::U,na::Int,b::U,nb::Int; gap=6.0, cellfr=6.0)
    A=float(na)*a.hp; B=float(nb)*b.hp; ra=a.w[1].rng; rb=b.w[1].rng
    # longer-range side gets free volleys while enemy closes (|ra-rb| cells at closing speed)
    lead = abs(ra-rb)*cellfr*10/max(min(a.speed,b.speed),1)   # frames of free fire (heuristic)
    t=0.0; dt=1.0
    while A>0 && B>0 && t<20000
        fa = (ra>=rb || t>=lead) ? 1.0 : 0.0
        fb = (rb>=ra || t>=lead) ? 1.0 : 0.0
        nA = ceil(A/a.hp); nB = ceil(B/b.hp)
        B -= fa*nA*dps(a,b)*dt; A -= fb*nB*dps(b,a)*dt; t+=dt
    end
    (max(A,0)/a.hp*a.cost - max(B,0)/b.hp*b.cost, t)   # positive -> a wins, value = residual credits
end

println("="^70); println("1. EQUAL-COST EXCHANGE MATRIX R(row vs col)  (>1 row wins)"); println("="^70)
for (title,list) in [("LAND",["E1","GGI","MTNK","TNKD","FV","E2","SHK","FLAKT","HTK","HTNK","TTNK","DESO","APOC","LTNK","YTNK"]),
                     ("NAVAL",["DEST","SUB","HYD","BSUB"])]
    println("-- $title"); @printf("%-6s",""); for c in list @printf("%6s",c) end; println()
    for r in list
        @printf("%-6s",r); for c in list; v=R(UD[r],UD[c]); @printf("%6.2f", isinf(v) ? 99.0 : v) end; println()
    end
end

println("\n2. CREDIT-EFFICIENCY: F = dps*hp/cost^2 x1e6 vs heavy tank target / infantry target")
for u in UNITS
    u.dom==:land || u.dom==:naval || continue
    @printf("%-6s cost %5d  F_vsHeavy %6.2f  F_vsInf %6.2f  F_vsBldg(wood) %6.2f\n", u.code, u.cost,
        1e6*dps(u,UD["HTNK"])*u.hp/u.cost^2, 1e6*dps(u,UD["E1"])*u.hp/u.cost^2,
        1e6*maximum(w->w.dmg*w.burst*WH[w.wh][7]/w.rof,u.w)*u.hp/u.cost^2)
end

println("\n3. TIME-STEPPED DUELS 10000-credit armies (with range/closing heuristic)")
for (a,b) in [("HTNK","MTNK"),("TTNK","MTNK"),("TTNK","HTNK"),("HTNK","TNKD"),("TTNK","TNKD"),("TTNK","GGI"),
              ("HTNK","GGI"),("TTNK","LTNK"),("HTNK","LTNK"),("TTNK","FV"),("SHK","MTNK"),("TTNK","E1"),("HTK","E1"),
              ("SUB","DEST"),("BSUB","DEST"),("SUB","BSUB"),("APOC","MTNK"),("TTNK","GGI")]
    A=UD[a];B=UD[b]; na=floor(Int,10000/A.cost); nb=floor(Int,10000/B.cost)
    v,t=duel(A,na,B,nb); @printf("%-5s x%2d vs %-5s x%2d : residual %+7.0f cr  (%s wins, %5.0f frames)\n",a,na,b,nb,v,v>0 ? a : b,t)
end

# Mixed army optimisation (Soviet/Russia) vs expected enemy mix: grid search over composition
println("\n4. MIX OPTIMISATION (Russia budget 10000) vs enemy mixes — maximise min over enemy mixes of square-law strength ratio")
function mixstrength(mixA::Dict, mixB::Dict)
    # aggregate square law: E_A = sum_i n_i hp_i * sum_j share_j dps(i,j)  (target spread proportional to enemy hp share)
    hpB = sum(n*UD[k].hp for (k,n) in mixB); hpA = sum(n*UD[k].hp for (k,n) in mixA)
    dA = sum(n*sum(m*UD[j].hp/hpB*dps(UD[i],UD[j]) for (j,m) in mixB) for (i,n) in mixA)
    dB = sum(m*sum(n*UD[i].hp/hpA*dps(UD[j],UD[i]) for (i,n) in mixA) for (j,m) in mixB)
    sqrt((dA*hpA)/(dB*hpB))
end
function bestmix(cands, enemies; budget=10000.0, mode=:battle)
    cands = filter(c->avail(c,mode), cands)
    best=(0.0,Dict()); step=0.1
    for f1 in 0:step:1, f2 in 0:step:1-f1
        f3 = 1-f1-f2; fr=[f1,f2,f3]
        mix = Dict(cands[i]=>budget*fr[i]/UD[cands[i]].cost for i in 1:3 if fr[i]>0)
        s = minimum(mixstrength(mix, Dict(k=>budget*v/UD[k].cost for (k,v) in e)) for e in enemies)
        s>best[1] && (best=(s,Dict(k=>round(v,digits=1) for (k,v) in mix)))
    end
    best
end
allied = [Dict("MTNK"=>0.6,"GGI"=>0.2,"E1"=>0.2), Dict("MTNK"=>0.3,"FV"=>0.3,"GGI"=>0.4), Dict("E1"=>0.5,"GGI"=>0.5), Dict("TNKD"=>0.7,"GGI"=>0.3)]
soviet = [Dict("HTNK"=>0.7,"E2"=>0.3), Dict("HTNK"=>0.4,"SHK"=>0.3,"FLAKT"=>0.3), Dict("E2"=>0.6,"SHK"=>0.4)]
yuri   = [Dict("LTNK"=>0.6,"YTNK"=>0.4)]
navalenemies = [Dict("MTNK"=>0.0001,"GGI"=>0.5,"FV"=>0.5), Dict("TNKD"=>0.5,"GGI"=>0.5), Dict("SHK"=>0.5,"E2"=>0.5), Dict("YTNK"=>1.0)]
for (mode,cands,en) in [(:battle,["HTNK","TTNK","FLAKT"],vcat(allied,soviet,yuri)),
                        (:battle,["HTNK","TTNK","SHK"],vcat(allied,soviet,yuri)),
                        (:meat,["HTNK","TTNK","FLAKT"],vcat(allied,soviet,yuri)),
                        (:naval,["TTNK","SHK","FLAKT"],navalenemies),
                        (:naval,["TTNK","HTK","E2"],navalenemies)]
    s,m = bestmix(cands,en;mode=mode); println("  mode=$mode cands=$cands -> worst-case strength ratio $(round(s,digits=2)) mix(units)=$m")
end

# ---------------- 5. Economy & build-order simulation ----------------
# Build time (frames) = cost/1000 * BuildSpeed(0.7 min) * 900 frames/min  [15 logic fps nominal per game-minute]
# multiple factories: time *= 0.8^(n-1)   ; low power: speed *= max(0.5, min(0.8, 1-shortfall%))
const FPM = 900.0
bt(cost; nf=1) = cost/1000*0.7*FPM*0.8^(nf-1)
# Harvester: War Miner 40 bales*25 = 1000 cr/load (Chrono Miner 20 bales = 500, teleports back)
# cycle frames = load + 2*dist*fpc + dock ; params estimated (calibrate online: credits delta / frames)
harvcycle(dist; load=600.0, fpc=7.0, dock=150.0) = load + 2dist*fpc + dock
income_per_frame(nh, dist; cap=1000.0) = nh*cap/harvcycle(dist)

# Event simulation of Soviet build orders. Structures queue sequentially (one building queue), units queue per factory.
struct Item; name::String; cost::Float64; kind::Symbol; end
const B = Dict("POW"=>Item("NAPOWR",600,:b),"REF"=>Item("NAREFN",2000,:b),"BAR"=>Item("NAHAND",500,:b),
  "WF"=>Item("NAWEAP",2000,:b),"RAD"=>Item("NARADR",1000,:b),"DEP"=>Item("NADEPT",800,:b),"LAB"=>Item("NATECH",2000,:b),
  "IND"=>Item("NAINDP",2500,:b))
function simulate(order::Vector{String}; dist=12.0, T=12*FPM, tank="HTNK", mw=false, derricks=0, extra_harv=0, credits=10000.0)
    cr=credits; t=0.0; nh=0; nref=0; armyval=0.0; tanks=0; spent=0.0
    q=copy(order); cur=nothing; prog=0.0; hasWF=false; unitprog=0.0; tl=Float64[]; cost_mult=1.0
    eng_done=false; harvq=extra_harv; nwf=0
    tankc = UD[tank].cost
    dt=8.0
    while t<T
        inc = mw ? derricks*20/100*dt : income_per_frame(nh,dist)*dt
        cr += inc
        # building queue: pay-as-you-go (RA2 deducts gradually) -> approximate by progress limited by credits
        if cur===nothing && !isempty(q); cur=B[popfirst!(q)]; prog=0.0; end
        if cur!==nothing
            need = cur.cost; rate = need/bt(need)*dt
            pay = min(rate, cr, need-prog); cr-=pay; prog+=pay
            if prog>=need-1e-6
                if cur.name=="NAREFN"; nref+=1; nh+=1; end
                if cur.name=="NAWEAP"; hasWF=true; nwf+=1; end
                if cur.name=="NAINDP"; cost_mult=0.75; end
                cur=nothing
            end
        end
        # factory: extra harvesters first, then tanks
        if hasWF
            c = (harvq>0 ? 1400.0 : tankc*cost_mult)
            rate = c/bt(c;nf=nwf)*dt; pay=min(rate,cr,c-unitprog); cr-=pay; unitprog+=pay
            if unitprog>=c-1e-6
                unitprog=0.0
                if harvq>0; harvq-=1; nh+=1 else tanks+=1; armyval+=tankc; push!(tl,t) end
            end
        end
        t+=dt
    end
    (tanks=tanks, armyval=armyval, credits=cr, first=isempty(tl) ? NaN : tl[1]/FPM, t5=length(tl)>=5 ? tl[5]/FPM : NaN, nh=nh)
end
println("\n5. BUILD-ORDER SIMULATION (Soviet, start 10000, HTNK spam, ore dist 12 cells); minutes are game-minutes (900 frames)")
orders = Dict(
 "A: POW-REF-BAR-WF (1 ref)"            => ["POW","REF","BAR","WF"],
 "B: POW-REF-BAR-WF-REF (2 ref)"        => ["POW","REF","BAR","WF","REF"],
 "C: POW-REF-BAR-REF-WF (2 ref early)"  => ["POW","REF","BAR","REF","WF"],
 "D: POW-REF-BAR-WF-REF-POW-REF (3)"    => ["POW","REF","BAR","WF","REF","POW","REF"],
 "E: B + 2 extra harv"                  => ["POW","REF","BAR","WF","REF","POW"],
 "F: B + 2nd WF"                        => ["POW","REF","BAR","WF","REF","POW","WF"],
 "G: B + 2nd WF + 3rd REF + 2 harv"     => ["POW","REF","BAR","WF","REF","POW","WF","REF"],
)
for T in (6.0, 9.0, 12.0, 15.0)
    println("  horizon $(T) min:")
    for k in sort(collect(keys(orders)))
        r = simulate(orders[k]; T=T*FPM, extra_harv = (startswith(k,"E")||startswith(k,"G")) ? 2 : 0)
        @printf("    %-38s tanks %3d  1st %.2f  5th %.2f  harv %d  bank %6.0f\n", k, r.tanks, r.first, r.t5, r.nh, r.credits)
    end
end
println("  sensitivity of order B vs A to ore distance (tanks @10min):")
for d in (6.0,12.0,20.0,30.0)
    a=simulate(orders["A: POW-REF-BAR-WF (1 ref)"];dist=d,T=10FPM).tanks; b=simulate(orders["B: POW-REF-BAR-WF-REF (2 ref)"];dist=d,T=10FPM).tanks
    e=simulate(orders["E: B + 2 extra harv"];dist=d,T=10FPM,extra_harv=2).tanks
    @printf("    dist %4.0f cells: A %d  B %d  E %d   income/harv %.2f cr/frame\n", d,a,b,e,income_per_frame(1,d))
end

# Payback formulas
println("\n6. PAYBACK / MARGINAL VALUE")
for d in (8.0,15.0,25.0)
    ipf=income_per_frame(1,d)
    @printf("  extra War Miner (1400) at dist %2.0f: %.2f cr/frame -> payback %.1f min ; extra refinery+free miner (2000): %.1f min\n", d, ipf, 1400/ipf/FPM, 2000/ipf/FPM)
end
@printf("  oil derrick: engineer 500 -> +1000 instant +0.2 cr/frame (%.0f cr/min); net +500 at capture, value over 15 min = %.0f\n", 0.2*FPM, 1000+0.2*FPM*15-500)
@printf("  Industrial plant (2500, units -25%%): break-even after %.0f credits of unit spending\n", 2500/0.25)
@printf("  build times (1 factory): HTNK %.0f fr, TTNK %.0f fr, NAPOWR %.0f, NAREFN %.0f, NAWEAP %.0f, 2 WF -> HTNK %.0f\n", bt(900),bt(1200),bt(600),bt(2000),bt(2000),bt(900;nf=2))

# ---------------- 7. Mega Wealth budget model ----------------
println("\n7. MEGAWEALTH: finite budget, no refineries/harvesters. Income only = oil derricks (+1000 capture, 20cr/100fr)")
println("   Optimal engineer count k: value(k,T) = k*(1000-500) + k*0.2*(T - t_cap)  (if derricks exist & reachable); risk p_loss per engineer")
for nd in (0,2,4,6), T in (10.0,20.0)
    best=(-1e9,0)
    for k in 0:nd
        tcap = 1.5 + 0.4k  # min to capture k derricks sequentially (walk time)
        p = 0.15            # engineer loss probability (unescorted)
        v = k*(1-p)*(1000 + 0.2*FPM*max(T-tcap,0)) - 500k
        v>best[1] && (best=(v,k))
    end
    @printf("   derricks %d horizon %4.1f min -> capture k=%d, expected net gain %6.0f cr\n", nd,T,best[2],best[1])
end
# MW spend allocation LP (closed form for linear objective): budget 10000 + oil
println("   MW budget split (Soviet): CY kept; POW 600 + BAR 500 + WF 2000 (no PROC needed) + RAD 1000 = 4100 core;")
println("   leftover 5900 -> ~6 HTNK or 4 TTNK+1 HTNK. Superweapon (NAMISL 5000 / NAIRON 2500) only if oil income > ~400 cr/min.")
for oil in (0,2,4)
    r = simulate(["POW","BAR","WF"]; mw=true, derricks=oil, T=15FPM)
    @printf("   sim MW derricks=%d: tanks by 15 min %d, bank %.0f\n", oil, r.tanks, r.credits)
end

# ---------------- 8. Country scoring ----------------
println("\n8. COUNTRY SCORE: best available Lanchester F (vs heavy) of the country's unique unit/main tank per mode")
countries = [("0 USA",["MTNK","GGI"]),("1 Korea",["MTNK","GGI","BEAG"]),("2 France",["MTNK","GGI"]),("3 Germany",["MTNK","TNKD","GGI"]),
  ("4 UK",["MTNK","GGI","SNIPE"]),("5 Libya",["HTNK","SHK"]),("6 Iraq",["HTNK","DESO"]),("7 Cuba",["HTNK","SHK"]),
  ("8 Russia",["HTNK","TTNK","SHK"]),("9 Yuri",["LTNK","YTNK"])]
for (c,units) in countries
    sc = Float64[]
    for mode in (:battle,:meat,:naval,:mw)
        us = filter(u->avail(u,mode) && UD[u].dom==:land, units)
        push!(sc, isempty(us) ? 0.0 : maximum(1e6*dps(UD[u],UD["HTNK"])*UD[u].hp/UD[u].cost^2 for u in us))
    end
    @printf("  %-10s battle %5.2f meat %5.2f naval %5.2f mw %5.2f  min %5.2f\n", c, sc..., minimum(sc))
end
println("  NOTE naval: HTNK/MTNK/LTNK disabled -> Russia keeps TTNK (heavy, 135 Electric), Germany keeps TNKD (UltraAP: 2% vs inf/buildings)")

# ---------------- 9. Monte Carlo robustness of HTNK vs TTNK mix under noise ----------------
println("\n9. MONTE CARLO: Russia 10k army (mix) vs random enemy compositions (Allied/Soviet/Yuri), 2000 samples")
Random.seed!(42)
pool = ["E1","GGI","MTNK","FV","TNKD","E2","SHK","FLAKT","HTK","HTNK","DESO","LTNK","YTNK"]
for mix in [Dict("HTNK"=>1.0),Dict("TTNK"=>1.0),Dict("HTNK"=>0.6,"TTNK"=>0.4),Dict("HTNK"=>0.7,"FLAKT"=>0.3),Dict("HTNK"=>0.5,"TTNK"=>0.3,"FLAKT"=>0.2),Dict("TTNK"=>0.7,"FLAKT"=>0.3)]
    wins=0; rs=Float64[]
    for s in 1:2000
        ks = pool[randperm(length(pool))[1:3]]; w = rand(3); w./=sum(w)
        eb = Dict(ks[i]=>10000*w[i]/UD[ks[i]].cost for i in 1:3)
        ma = Dict(k=>10000*v/UD[k].cost for (k,v) in mix)
        r = mixstrength(ma,eb); push!(rs,r); wins += r>1
    end
    @printf("  %-40s win%% %5.1f  median R %.2f  p10 R %.2f\n", string(mix), 100wins/2000, median(rs), quantile(rs,0.1))
end

# ---------------- 10. Germany vs Russia candidate mixes (Monte Carlo + head-to-head) ----------------
println("\n10. CANDIDATE-COUNTRY ARMY MIXES vs random enemy compositions (2000 samples) and anti-structure capacity")
Random.seed!(7)
bldg_dps(mix) = sum(n*maximum(w->w.dmg*w.burst*WH[w.wh][7]/w.rof, UD[k].w) for (k,n) in mix)   # vs wood (most MP buildings)
function mc(mix; pool=pool, N=2000)
    wins=0; rs=Float64[]
    for s in 1:N
        ks = pool[randperm(length(pool))[1:3]]; w=rand(3); w./=sum(w)
        eb=Dict(ks[i]=>10000*w[i]/UD[ks[i]].cost for i in 1:3); ma=Dict(k=>10000*v/UD[k].cost for (k,v) in mix)
        r=mixstrength(ma,eb); push!(rs,r); wins+=r>1
    end
    (100wins/N, median(rs), quantile(rs,0.1))
end
navpool = filter(u->avail(u,:naval), pool)
for (name,mix,md) in [
  ("GER battle TNKD.5 MTNK.3 GGI.2",Dict("TNKD"=>.5,"MTNK"=>.3,"GGI"=>.2),:battle),
  ("GER battle TNKD.4 MTNK.4 E1.2",Dict("TNKD"=>.4,"MTNK"=>.4,"E1"=>.2),:battle),
  ("GER battle TNKD.6 E1.4",Dict("TNKD"=>.6,"E1"=>.4),:battle),
  ("RUS battle HTNK.7 FLAKT.3",Dict("HTNK"=>.7,"FLAKT"=>.3),:battle),
  ("RUS battle HTNK.6 E2.2 FLAKT.2",Dict("HTNK"=>.6,"E2"=>.2,"FLAKT"=>.2),:battle),
  ("GER naval TNKD.5 FV.3 E1.2",Dict("TNKD"=>.5,"FV"=>.3,"E1"=>.2),:naval),
  ("GER naval TNKD.6 E1.4",Dict("TNKD"=>.6,"E1"=>.4),:naval),
  ("RUS naval TTNK.6 SHK.2 FLAKT.2",Dict("TTNK"=>.6,"SHK"=>.2,"FLAKT"=>.2),:naval),
  ("RUS naval TTNK.7 E2.3",Dict("TTNK"=>.7,"E2"=>.3),:naval)]
    p = md==:naval ? navpool : pool
    w,m,q = mc(mix; pool=p)
    ma=Dict(k=>10000*v/UD[k].cost for (k,v) in mix)
    @printf("  %-34s win%% %5.1f median R %.2f p10 %.2f | anti-bldg dps(10k) %.1f/frame\n", name, w, m, q, bldg_dps(ma))
end
println("  head-to-head (10k each, square-law ratio >1 = first wins):")
h2h(a,b)=mixstrength(Dict(k=>10000*v/UD[k].cost for (k,v) in a), Dict(k=>10000*v/UD[k].cost for (k,v) in b))
for (n1,a,n2,b) in [("GER TNKD.5MTNK.3GGI.2",Dict("TNKD"=>.5,"MTNK"=>.3,"GGI"=>.2),"RUS HTNK.7FLAKT.3",Dict("HTNK"=>.7,"FLAKT"=>.3)),
                    ("GER TNKD.5MTNK.3GGI.2",Dict("TNKD"=>.5,"MTNK"=>.3,"GGI"=>.2),"RUS HTNK1.0",Dict("HTNK"=>1.0)),
                    ("GER TNKD.5MTNK.3GGI.2",Dict("TNKD"=>.5,"MTNK"=>.3,"GGI"=>.2),"ALLY MTNK1.0",Dict("MTNK"=>1.0)),
                    ("GER TNKD.6E1.4 (naval)",Dict("TNKD"=>.6,"E1"=>.4),"RUS TTNK.7E2.3",Dict("TTNK"=>.7,"E2"=>.3)),
                    ("RUS HTNK.7FLAKT.3",Dict("HTNK"=>.7,"FLAKT"=>.3),"ALLY MTNK.7GGI.3",Dict("MTNK"=>.7,"GGI"=>.3)),
                    ("RUS HTNK.7FLAKT.3",Dict("HTNK"=>.7,"FLAKT"=>.3),"YURI LTNK.6YTNK.4",Dict("LTNK"=>.6,"YTNK"=>.4))]
    @printf("    %-24s vs %-22s R=%.2f\n", n1, n2, h2h(a,b))
end
println("  extra head-to-head:")
for (n1,a,n2,b) in [("RUS HTNK.6E2.2FLAKT.2",Dict("HTNK"=>.6,"E2"=>.2,"FLAKT"=>.2),"GER TNKD.6E1.4",Dict("TNKD"=>.6,"E1"=>.4)),
                    ("RUS HTNK.6E2.2FLAKT.2",Dict("HTNK"=>.6,"E2"=>.2,"FLAKT"=>.2),"GER TNKD.5MTNK.3GGI.2",Dict("TNKD"=>.5,"MTNK"=>.3,"GGI"=>.2)),
                    ("RUS HTNK.6E2.2FLAKT.2",Dict("HTNK"=>.6,"E2"=>.2,"FLAKT"=>.2),"ALLY MTNK.6E1.2GGI.2",Dict("MTNK"=>.6,"E1"=>.2,"GGI"=>.2)),
                    ("RUS HTNK.6E2.2FLAKT.2",Dict("HTNK"=>.6,"E2"=>.2,"FLAKT"=>.2),"YURI LTNK.6YTNK.4",Dict("LTNK"=>.6,"YTNK"=>.4)),
                    ("RUS TTNK.7E2.3 (naval)",Dict("TTNK"=>.7,"E2"=>.3),"ALLY FV.5GGI.5 (naval)",Dict("FV"=>.5,"GGI"=>.5)),
                    ("RUS TTNK.5HTK.2E2.3 (naval)",Dict("TTNK"=>.5,"HTK"=>.2,"E2"=>.3),"GER TNKD.6E1.4",Dict("TNKD"=>.6,"E1"=>.4))]
    @printf("    %-28s vs %-24s R=%.2f\n", n1, n2, h2h(a,b))
end
```
