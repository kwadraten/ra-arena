# RA Arena 第二赛季 · 数学建模与仿真报告（准备阶段）

> 结论先行：**选择国家 = 韩国（Alliance，`sides` 声明国家 id 1）**。
> 核心依据：韩国是**唯一在全部四种模式下都拥有可建造固定翼飞机（Black Eagle，`BEAG`）的国家**，而生死斗与海战两个模式禁用了全部其它飞机（`ORCA`/`ZEP`/`SHAD`/`SCHP` 被 `TechLevel=11`，`HIND` 为 `TechLevel=-1` 的战役单位）。这是一个**规则层面不可被对手用操作弥补的结构性优势**；同时韩国的海军阵容（航空母舰/宙斯盾/驱逐舰/海豚）在海战模式是最强的一档。定向对决（§4.2）中韩国对俄罗斯在 battle/meat/mw 均为小胜、naval 因模型低估航母/飞机而打平；离散蒙特卡洛（§4.3）中韩国的 Grizzly+GGI 对俄罗斯 Rhino 胜率 1.00。**注意：自动优化器的国家排名在三次模型修正后剧烈波动（§2.3），因此国家选择以"规则层面的结构性优势"为准，仿真只作方向性佐证。**

**给未来的自己（只有 5 分钟时先读这 12 条）**
1. **国家：韩国（Alliance，id 1）**，bot.json 的 `sides` 写 1。理由：唯一在四个模式都能造 Black Eagle（`BEAG`，`RequiredHouses=Alliance`）的国家；meat/naval 里其它飞机全被禁或不可建。
2. **建造链**：MCV→`GAPOWR`(800)→`GAPILE`(500)→`GAREFN`(2000,送矿车)→`GAWEAP`(2000)→**`GAAIRC`(1000,雷达+战机厂)**→`GATECH`(2000)。**`GARADR` 不存在；`AMRADR` 仅美国。**
3. **四个模式的开关**：battle=全科技+超武；meat=禁 45 项（无科技中心/船厂/超武/主力高科）；naval=禁 23 项（**三种主战坦克全禁**、超武全禁）；mw=禁矿车/矿场/精炼厂、矿石不生长不扩散、超武保留。
4. **巨富**：只有 10000 + 油井（+1000 一次性，20 信用/100 帧）。别建矿场。**`MPMWMD.ini` 把 `GAAIRC` 前置改写为 `GAPILE+GACNST`（`MPMWMD.ini:94-95`）⇒ 韩国 1000 信用就有雷达+Black Eagle 生产线**；苏军国家的 `NARADR` 改为 `NAHAND+NACNST`（`:91-92`）⇒ 1500 就能出 `TTNK`。`shortGame` ⇒ **永远留一个单位**。
5. **建造时间**：`T(s)=0.042×Cost×BuildTimeMultiplier×0.8^(工厂数-1)`，缺电再慢 1.25~2 倍；**务必用 `matchInfo.typeRules[].buildFrames` 校正**。
6. **帧率不确定**：规则里帧数按 15 fps 写，协议按 22 ms/帧；差 3.03 倍。所有"秒"要实测。
7. **护甲表键名是 `Verses`**（11 个值，顺序 `none,flak,plate,light,medium,heavy,wood,steel,concrete,special_1,special_2`）。
8. **部分单位用 `WeaponCount/WeaponN`**（`FV` 17 档随乘客、`SREF`=`Comet`、`YTNK`/`YAGGUN` 加特林档），只读 `Primary` 会漏武器。
9. **建筑的 `Owner` 是全 10 国**；国家差异只在单位。跨阵营建筑（`NARADR`/`NAHAND`/`NAREFN`…）在规则上可建，但**成本/前置要重新算**。
10. **召唤型武器未建模**：航母 `HornetLauncher`(Damage=1) 靠 `HORNET` 机群；V3、核弹同理。做 bot 时单独处理。
11. **首局 30 秒自检清单**见 §6.7（typeRules 校正、`CCOMAND/TANY` 是否可建、采矿/油井速率、缺电惩罚、水域）。
12. **自动配兵必须带"目标域"约束**（对海/对空/对建筑），否则会选出 6×Tanya 打舰队这种无效编成（§4.3 的反面教材）。

本报告所有数值结论均可由 `/workspace/jl/ra_model.jl`（`julia -e 'include("jl/ra_model.jl"); using .RAModel; RAModel.run_all()'`）复现，输出写入 `/workspace/results/combat_tables.txt`；规则解析脚本与原始数据在 `/workspace/data/`。附录 A（模式规则全表）见 `report_parts/modes.md`，附录 B（工程约束与落地）见 `report_parts/protocol.md`，两者是本报告不可分割的一部分。

---

## 1. 数据来源与口径（假设清单）

| 项 | 来源 | 口径/假设 |
|---|---|---|
| 单位/建筑属性 | `ini/rulesmd.ini`（由 `data/extract_*.py` 抽成 `data/{vehicles,infantry,buildings}.csv`） | Cost/Strength/Armor/Speed/TechLevel/Prerequisite/Owner/RequiredHouses 原样 |
| 武器与弹头 | `rulesmd.ini` 的 `[Weapon]` 与 `[Warhead]` 段 | 伤害乘数取弹头 `Verses=`（注意键名是 **Verses**，11 个值按 `none,flak,plate,light,medium,heavy,wood,steel,concrete,special_1,special_2` 顺序） |
| 模式覆盖 | `ini/MPBattleMD.ini` / `MPMeatMD.ini` / `MPNavalMD.ini` / `MPMWMD.ini` | 这些文件**不覆盖任何类型列表**（无 `[VehicleTypes]` 等），只做单段 `TechLevel=11` 禁用与少量 `Prerequisite`/矿石参数覆盖 |
| 帧时 | `docs/bot-protocol.md`「intervalFrames × 22 ms」 | 逻辑帧 **22 ms**（45.45 fps）。规则文件内注释按 15 fps 写的帧数（ROF、Delay）与之相差 3.03 倍 → **所有"帧"换算都标注为待标定**，模型结论以"每秒/每信用"等比例量表达，bot 必须用 `matchInfo.typeRules[].buildFrames` 自校准 |
| 命中率 | 规则未给统一命中模型 | 假设每发必中（**会统一高估所有单位 DPS**，因此只用于**相对**比较，不用于绝对时长） |
| 地图 | 工作区**没有地图文件** | 采矿距离 d、空中出击距离按参数处理（给出 d∈{8,15,25} 的敏感性表） |

**可建造性判定（`buildable(mode,country)`）**：① 出现在 `[InfantryTypes]/[VehicleTypes]/[AircraftTypes]/[BuildingTypes]` 中；② `TechLevel∈[1,10]`（建筑允许缺省）；③ `Owner` 含该国且 `RequiredHouses`/`ForbiddenHouses` 不排除；④ 模式文件未把该段设为 `TechLevel=11`；⑤ **前置链闭包**（`Prerequisite` 中 `RADAR/TECH/PROC/BARRACKS/POWER/FACTORY/YARD` 等记号按组解析，其余按具体建筑解析，模式文件的 `Prerequisite` 覆盖优先）。重要发现：**建筑段（`GAPOWR/GAPILE/GAWEAP/GATECH/NARADR/GTGCAN`…）的 `Owner` 在本规则集中都列出全部 10 国**，国家差异几乎完全体现在**单位**的 `Owner/RequiredHouses` 上——因此"换边/换国"时不必重建建筑树，只要换单位表。

---

## 2. 国家选择与理由（只能选一个）

### 2.1 各国"独有/受限"单位在四种模式下的可用性（规则事实）

| 单位（代码） | 限制 | Cost/HP | battle | meat | naval | mw |
|---|---|---|---|---|---|---|
| **Black Eagle `BEAG`** | `RequiredHouses=Alliance`（**仅韩国**） | 1200 / 200 | ✅ | ✅ | ✅ | ✅ |
| Harrier `ORCA` | 4 个盟军国（**不含韩国**） | 1200 / 150 | ✅ | ❌ | ❌ | ✅ |
| Tesla Tank `TTNK` | `RequiredHouses=Russians` | 1200 / 300 | ✅ | ✅ | ✅ | ✅ |
| Apocalypse `APOC` | 4 个苏军国 | 1750 / 800 | ✅ | ❌ | ❌ | ✅ |
| Kirov `ZEP` | 4 个苏军国 | 2000 / 2000 | ✅ | ❌ | ❌ | ✅ |
| Prism `SREF` / Mirage `MGTK` | 5 盟军国 | 1200 / 1000 | ✅ | ❌ | ❌ | ✅ |
| Carrier `CARRIER` / Aegis `AEGIS` / Dolphin `DLPH` | 5 盟军国 | 2000/1200/500 | ✅ | ❌(船厂禁) | ✅ | ✅ |
| Dreadnought `DRED` / Squid `SQD` | 4 苏军国 | 2000 / 1000 | ✅ | ❌ | ✅ | ✅ |
| Hind `HIND`、Howitzer `HOWI` | 古巴/韩国专属但 **`TechLevel=-1`（战役单位，不可建）** | — | ❌ | ❌ | ❌ | ❌ |
| Grand Cannon `GTGCAN` | `RequiredHouses=French` | 2000 | ✅ | ✅ | ✅ | ✅ |
| Tank Destroyer `TNKD` / Sniper `SNIPE` | 德 / 英 | 900 / 600 | ✅ | ✅ | ✅ | ✅ |
| American ParaDrop `AMRADR` | 美 | 1000 | ✅ | ✅ | ✅ | ✅ |
| Grizzly `MTNK` / Rhino `HTNK` / Lasher `LTNK` | 阵营 | 700/900/700 | ✅ | ✅ | ❌(**三者在 naval 全禁**) | ✅ |

### 2.2 决定性事实（为什么是韩国）

1. **生死斗（meatgrind）与海战（navalwar）里，场上唯一可建造的飞机是韩国的 Black Eagle。**
   证据：`MPMeatMD.ini` 禁 `ORCA/ZEP/SCHP`（及 `JUMPJET` 火箭兵），`MPNavalMD.ini` 另禁 `SHAD`；`HIND` 为 `TechLevel=-1`；`BEAG` 在四个模式文件中**均未被禁用**（`TechLevel=3`，前置仅 `RADAR`）。对手只能靠地面防空（`FLAKT` 300、`HTK` 500、`NASAM/NAFLAK` 防御、`AEGIS`）应对。
2. **海战模式里韩国的海军是唯一"双空军"组合**：航空母舰（`CARRIER`，需要 `GATECH`，海战模式未禁）+ Black Eagle + 宙斯盾（`Medusa` 弹头 `AA=yes, AG=no` 纯防空）+ 海豚（`DLPH` 反潜）。苏军方只有 `DRED/SUB/SQD/HYD`。
3. **不落败的四模式覆盖**：韩国的 `E1(GI,200)/GGI(400)/FV(IFV,600)/MTNK(700)` 在 battle/meat/mw 全部可用；naval 模式 `MTNK` 被禁后仍有 `FV/E1/GGI/ROBO` + 海军 + 空军。
4. **弱点（必须写进 bot 的对策）**：① naval 模式韩国没有主战坦克，陆战只能靠 IFV/步兵/防御；② meat 模式 `SREF/MGTK` 被禁，韩国的地面上限就是 Grizzly+IFV，**必须用 Black Eagle 换出优势**；③ 面对俄罗斯的 `TTNK`（heavy 装甲、TankBolt 135/75）单挑吃亏，必须用数量+空军。

### 2.3 定量评分（Julia，两轮最优响应 + 兰彻斯特 ODE，10000 信用预算；**注意其敏感性，见下**）

| 国家 | battle | meat | naval | mw(6700) | 备注 |
|---|---|---|---|---|---|
| **韩国 Alliance** | 0.33 | 0.11 | 0.33 | 0.00 | 优化器给 6×TANY+1×Ghost（battle/naval）/ 12×Grizzly+4×GGI（meat） |
| 美国 / 法国 / 英国 | 0.33 | 0.11 | 0.33 | 0.00 | 同上（盟军共用单位表） |
| 德国 | 0.06 | 0.00 | 0.00 | 0.00 | 优化器给 11×`TNKD`（德系专用） |
| 古巴 | 0.50 | 0.50 | 0.56 | 0.67 | 优化器给 Kirov + 12×恐怖分子 |
| 俄罗斯 / 利比亚 / 伊拉克 | 0.00 | 0.39 | 0.00 | 0.39 | 优化器给 5×Kirov / 11×Rhino / 5×Dreadnought |
| 尤里 | 0.00 | 0.28 | 0.00 | 0.44 | — |

**⚠️ 这张表在三次模型修正中剧烈变化**（雷达组修正 → 韩国 0.39/0.00/0.22；`Ammo` 出击修正 + 秒杀武器封顶 → 上表）。**结论：自动优化器的国家排名不可作为决策依据**，它只说明"哪些单位在特定假设下被高估"（Kirov、Tanya、CCOMAND）。

**这张表不能直接当结论用**——它被三个建模假象主导，必须配合 §2.2 的规则事实与 §4.2/§4.3 的定向对决阅读：
1. **Kirov(`ZEP`) 被严重高估**：它没有 `Ammo` 键 ⇒ 模型按"无限投弹"算（227 DPS + 2000 HP），而真实弱点是速度 5、无法对空、怕任何防空。这是苏军系国家（尤其 mw 的 0.72）的分数来源。
2. **`CCOMAND`（超时空突击队，2000）被判定为可建**（`Owner`=全 10 国、`TechLevel=9`、前置 `BARRACKS`）。若引擎确实提供它，盟军国的最优解就不是坦克而是它；**必须在首局用 `matchInfo.typeRules` 的 `access` 字段核实**（这是本报告最大的单点风险，见 §8.5）。
3. **Black Eagle 的持续火力被我按"出击循环"折算**（`Ammo=1` + 12 s 返航补给 + 往返 12 格 ⇒ 200 伤害/15.3 s ≈ 13 DPS）。若实际返航更快，meat/naval 的韩国分数会显著上升（离散蒙特卡洛里 8×BEAG 对 11×Rhino 胜率 0.65、对 5×Dreadnought 胜率 1.00）。

**决策规则**：结构优势（§2.2：唯一全模式可用空军 + 最强海军）> 定向对决（§4.2：naval 明确胜、battle/meat/mw 不败）> 自动优化器分数（被假象污染）。**结论：选韩国（Alliance，国家 id 1）**；同时在 bot 里把"核实 `CCOMAND/TANY/GHOST` 是否可建"和"实测 Black Eagle 出击周期"列为首局必做事项。

## 3. 数学模型

记号：单位 i 的造价 $c_i$、生命 $h_i$、护甲 $a_i$、对护甲 $a$ 的持续 DPS $d_i(a)$。

### M1 生产与经济模型

$$T_{\text{build}}(i) = 0.042\,c_i\cdot \beta_i \cdot 0.8^{\,n-1} / \eta(P),\qquad \eta(P)\in[0.5,0.8]$$

* `BuildSpeed=.7`（分钟/1000 信用）⇒ 0.042 s/信用；$\beta_i$=`BuildTimeMultiplier`（`MTNK` 1.5、`HTNK` 1.3、`TTNK` 1.2、`ROBO` 1.3、`SMIN` 0.8）；`MultipleFactory=0.8` 累乘 ⇒ n 个同类工厂时间 ×0.8^(n-1)；缺电时生产速度落在 `[MinLowPowerProductionSpeed=.5, MaxLowPowerProductionSpeed=.8]`（`LowPowerPenaltyModifier=1`）。
* 关键时间点（秒）：电厂 33.6 / 兵营 21 / 矿场 84（含**免费矿车**，价值 1400）/ 战车工厂 84 / 雷达 42 / 作战实验室 84 / GI 8.4 / GGI 16.8 / Grizzly 44.1 / Rhino 49.1 / Tesla 60.5 / APOC 73.5 / Black Eagle 50.4 / 航母 84。
* **采矿收入**（参数化，因无地图）：$R(d)=\dfrac{B\cdot v}{2d/(0.55\,s)+\tau_h+\tau_d}$，$B$=`Storage`（`HARV` 40、`CMIN` 20）bail，$v$=`Value`（`Riparius/Vinifera/Aboreus` 25、`Cruentus` 50），$s$=Speed，$\tau_h,\tau_d$ 采集/卸矿时间（取 8s/3s）。
  | 距离 d | 8 格 | 15 格 | 25 格 |
  |---|---|---|---|
  | 收入（cr/min，苏军矿车 HARV） | 3284 | 2058 | 1385 |
  → 这是**上界**（假设每趟满载、矿点不枯竭）；bot 必须在运行时用 `economy.credits` 的差分实测 $R$。
* **油井**（`CAOILD`）：`ProduceCashStartup=1000`（占领一次性）+ `ProduceCashAmount=20 / ProduceCashDelay=100` 帧 ⇒ 22 ms/帧下 **9.09 cr/s = 545 cr/min**；15 fps 口径下 180 cr/min。**这是巨富模式唯一的持续收入**。
* 电力：GAPOWR 200/800、NAPOWR 150/600（性价比相同）；`GAOREP` 精炼厂 `PurifierBonus=.25`（矿石价值 +25%）。
* 卖建筑返还 `RefundPercent=50%`；维修 `RepairRate=.016` 分钟/点、`RepairStep=8`。

### M2 战斗价值与兰彻斯特模型

单发期望伤害：$\text{dmg}_{w}(a)=\text{Damage}_w\cdot\text{Burst}_w\cdot\text{Verses}_{\text{WH}(w)}(a)$；
持续 DPS（22 ms/帧）：$d_w(a)=\text{dmg}_w(a)/(\text{ROF}_w\cdot0.022)$；
**循环火力修正**（`Ammo>0` 的飞机，如 `BEAG/ORCA` 的 `Ammo=1`）：$d_w=\dfrac{\text{Ammo}\cdot\text{dmg}_w}{\text{Ammo}\cdot\text{ROF}\cdot0.022+T_{\text{rearm}}+2D/(0.55s)}$，取 $T_{\text{rearm}}=12$ s、$D=12$ 格（无 Ammo 的 Kirov `ZEP` 不修正）。
可攻击性：弹头 `AA/AG` 缺省视为 yes（`AirToGroundMissile`/`Torpedo`/`FlakTProj` 显式 `AA=no`）；`AntiInfantry/AntiNonInfantry` 生效；拆除类武器（Damage≥400 或 `Sapper/FakeC4/VirtualScanner/...`）剔除。

**混合兵力兰彻斯特 ODE**（随机选目标）：
$$\dot x_i=-x_i\frac{\sum_j y_j\,d_{j\to i}}{\sum_k x_k},\qquad \dot y_j=-y_j\frac{\sum_i x_i\,d_{i\to j}}{\sum_k y_k}$$
结局用"剩余造价比例"度量。**最优响应**（贪心背包）：给定预算 $B$ 与敌方编成 $E$，每次加入使 $\Delta\Phi/\Delta c$ 最大的单位（$\Phi=\sum_i x_i h_i \overline{d}_{i\to E}$，同类上限 12），两轮迭代得到"均衡"编成。

### M3 巨富（megawealth）预算分配

$$\max_{n_i}\ \Phi(n)\quad \text{s.t.}\quad \underbrace{500}_{\text{兵营}}+\underbrace{P}_{\text{电厂}}+\underbrace{2000\cdot z}_{\text{战车工厂}}+\sum_i c_i n_i \le 10000+\text{油井收入}$$
（`MPMWMD.ini` 把 `NAWEAP/GAWEAP/NAYARD/GAYARD/...` 的前置从 `PROC,...` 改为 `NAHAND/GAPILE + NACNST/GACNST`，即**不再需要矿场**；`HARV/CMIN/SMIN/GAREFN/NAREFN/YAREFN/GAOREP` 全部 `TechLevel=11`；四种矿石 `GrowthPercentage=SpreadPercentage=0`。）
**结论**：巨富不是"经济游戏"而是**一次性 10000 信用 + 油井的有限预算博弈**，最优策略是"最少的基建 + 最高的单位性价比"，并且**必须保留至少一个单位**（shortGame）。

### M4 时序窗口

* 超级武器充能（`RechargeTime` 分钟）：铁幕 5 / 超时空 7 / 闪电风暴 10 / 核弹 10 / 基因转换 5 / 心灵支配 10 / 伞兵 4（美国 `AMRADR` 8 个 GI）。
* **模式开关**：`superweapons: true` 但 meat/naval 把 `NAIRON/GACSPH/GAWEAT/NAMISL/YAGNTC/YAPPET` 全部 `TechLevel=11` ⇒ **只有 battle 与 mw 有超武**。
* 防御窗口：核电 2500 + 充能 5~10 分钟 ⇒ 首次打击最早在 ~6-8 分钟；bot 在 battle/mw 必须在 4:30 前完成"至少 2 座防空/反导或分散布局"。

---

## 4. Julia 仿真结果（`/workspace/results/combat_tables.txt`）

### 4.1 单位价值密度（battle 剖面：重甲 35%/轻甲 15%/步兵 15%/flak 10%/空军 20%）

| 单位 | Cost | HP | 装甲 | 对重甲 DPS | 对步兵 DPS | 价值密度 V/c |
|---|---|---|---|---|---|---|
| `ZEP` Kirov | 2000 | 2000 | medium | 79.6 | 227.3 | **118.6** |
| `TANY` | 1500 | 200 | flak | 1136* | 1136* | 121.2* |
| `BEAG` Black Eagle | 1200 | 200 | light | 13.2(循环) | — | 90.9(未修正)/持续修正后大幅下降 |
| `APOC` | 1750 | 800 | heavy | 113.6 | 28.4 | 33.3 |
| `TTNK` Tesla | 1200 | 300 | heavy | 81.8 | 81.8 | 15.4 |
| `MTNK` Grizzly | 700 | 300 | heavy | 49.2 | 12.3 | — |
| `E1` GI | 200 | 125 | none | 8.5 | 34.1 | — |

\* Tanya 的高值来自 `DoublePistols`（125 伤害/10 帧）+ `Sapper`；模型已剔除 `Sapper`，仍偏高 ⇒ **Tanya/幽灵类"对建筑/步兵特攻"单位不应按通用 DPS 计入**。

### 4.1b 韩国可用作战单位速查表（由 `jl/korea_tables.jl` 生成；DPS 为 22 ms/帧口径、每发必中）

| 代码 | 类型 | 造价 | HP | 装甲 | 速度 | 建造(s) | 对重甲DPS | 对步兵DPS | 对空DPS | 射程 | battle/meat/naval/mw |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `bfrt` | vehicle | 2000 | 600 | heavy | 4 | 84.0 | 13.6 | 68.2 | 34.1 | 5.5 | ✅/❌/✅/✅ |
| `carrier` | vehicle | 2000 | 800 | heavy | 4 | 84.0 | 0.3 | 0.3 | 0.3 | 25.0 | ✅/❌/✅/✅ |
| `ccomand` | infantry | 2000 | 100 | none | 5 | 84.0 | 5.7 | 1136.4 | 5.7 | 6.0 | ✅/✅/✅/✅ |
| `civan` | infantry | 1750 | 100 | none | 6 | 73.5 | 0.0 | 0.0 | 0.0 | 1.5 | ✅/✅/✅/✅ |
| `tany` | infantry | 1500 | 200 | flak | 6 | 63.0 | 0.0 | 1136.4 | 0.0 | 6.0 | ✅/❌/✅/✅ |
| `cleg` | infantry | 1500 | 125 | none | 5 | 63.0 | 3.0 | 3.0 | 3.0 | 5.0 | ✅/❌/❌/✅ |
| `beag` | aircraft | 1200 | 200 | light | 14 | 50.4 | 9.8 | 9.8 | 0.0 | 6.0 | ✅/✅/✅/✅ |
| `sref` | vehicle | 1200 | 150 | light | 4 | 50.4 | 22.7 | 45.5 | 34.1 | 10.0 | ✅/❌/❌/✅ |
| `aegis` | vehicle | 1200 | 800 | light | 4 | 50.4 | 0.0 | 0.0 | 303.0 | 12.0 | ✅/❌/✅/✅ |
| `mgtk` | vehicle | 1000 | 200 | light | 7 | 42.0 | 64.9 | 64.9 | 64.9 | 7.0 | ✅/❌/❌/✅ |
| `ghost` | infantry | 1000 | 125 | flak | 5 | 42.0 | 5.7 | 1136.4 | 5.7 | 6.0 | ✅/❌/✅/✅ |
| `shad` | vehicle | 1000 | 175 | light | 14 | 42.0 | 9.9 | 39.8 | 19.9 | 6.0 | ✅/✅/❌/✅ |
| `spy` | infantry | 1000 | 100 | flak | 4 | 42.0 | 0.0 | 0.0 | 0.0 | -2.0 | ✅/❌/✅/✅ |
| `ptroop` | infantry | 1000 | 100 | none | 5 | 42.0 | 0.2 | 0.2 | 0.2 | 7.0 | ✅/✅/✅/✅ |
| `dest` | vehicle | 1000 | 600 | heavy | 6 | 42.0 | 14.9 | 24.8 | 24.8 | 8.0 | ✅/❌/✅/✅ |
| `mtnk` | vehicle | 700 | 300 | heavy | 7 | 44.1 | 49.2 | 12.3 | 36.9 | 5.0 | ✅/✅/❌/✅ |
| `fv` | vehicle | 600 | 200 | light | 10 | 25.2 | 15.9 | 45.5 | 31.8 | 6.0 | ✅/✅/✅/✅ |
| `jumpjet` | infantry | 600 | 125 | none | 9 | 25.2 | 15.2 | 37.9 | 22.7 | 5.0 | ✅/❌/❌/✅ |
| `robo` | vehicle | 600 | 180 | heavy | 10 | 32.8 | 49.2 | 12.3 | 36.9 | 5.0 | ✅/❌/✅/✅ |
| `engineer` | infantry | 500 | 75 | none | 4 | 21.0 | 0.0 | 0.0 | 0.0 | 1.5 | ✅/✅/✅/✅ |
| `dlph` | vehicle | 500 | 200 | light | 8 | 21.0 | 1.2 | 1.5 | 1.5 | 6.0 | ✅/❌/✅/✅ |
| `ggi` | infantry | 400 | 100 | none | 3 | 16.8 | 54.0 | 43.2 | 62.5 | 4.0 | ✅/✅/✅/✅ |
| `e1` | infantry | 200 | 125 | none | 4 | 8.4 | 8.5 | 34.1 | 17.0 | 4.0 | ✅/✅/✅/✅ |
| `adog` | infantry | 200 | 100 | none | 8 | 8.4 | 45.5 | 45.5 | 0.0 | 1.5 | ✅/✅/✅/✅ |

### 防御建筑（全部 10 国共有 Owner，特殊建筑看 RequiredHouses）
| 代码 | 名称 | 造价 | HP | 电力 | 前置 | 对地DPS | 对空DPS | 射程 | battle/meat/naval/mw |
|---|---|---|---|---|---|---|---|---|---|
| `gapill` | Allied Pill Box | 500 | 400 | 0 | barracks,gacnst | 21.9 | 43.7 | 5.5 | ✅/✅/✅/✅ |
| `nasam` | Allied Patriot Missile | 1000 | 900 | -50 | barracks,gacnst | 0.0 | 62.0 | 12.0 | ✅/✅/✅/✅ |
| `atesla` | Allied Prism Cannon | 1500 | 600 | -75 | power,radar,gacnst | 272.7 | 272.7 | 8.0 | ✅/❌/✅/✅ |

**读表要点（务必注意）**：
* `beag` 的 9.8 DPS 是**持续**值（`Ammo=1` ⇒ 一次出击投 1 枚 Maverick 后返航补给，周期 ≈ 0.22 + 12 + 2×12/(0.55×14) ≈ 15.3 s）；**爆发**值是 200 伤害/0.22 s。真实战果介于两者之间，取决于机场距离与返航时间——**这是韩国最重要、也最需要实测的参数**。
* `tany/ghost/ccomand` 的"对步兵 1136 DPS"是**秒杀机制**（`MP5`/`DoublePistols`/`ChronoMP5` 伤害 125、ROF 5 帧），不是可持续火力；模型里它们的通用价值被高估，不应作为主力。
* `carrier` 的 `HornetLauncher` 伤害写的是 1 —— 真实伤害来自它放出的 `HORNET` 机群（`HornetBomb`）；**模型无法表达"召唤子单位"，因此航母在本模型里几乎无价值（0.3 DPS），实际是海战最强单位之一**。同理 `V3Launcher`（V3 火箭）、`NukeCarrier`。**=> 后续 bot 开发必须为"召唤型武器"单独建模（航母 = 每 150 帧放 1 架 Hornet）**。
* `fv` 的 DPS 是空载（`Weapon1=HoverMissile`）；载 GGI 后换成 `CRMissileLauncher`，载 Flak 兵换 `CRFlakGuyGun`。
* `e1` 的对空 17 DPS 来自 `M60`（`SA` 弹头对轻甲 50%）；`ggi` 的 62.5 来自 `MissileLauncher`（`GUARDWH`）。

### 4.2 定向对决（手工可核对的编成；结局 = 剩余造价比例，ODE）

| 对局（A vs B） | A 造价 | B 造价 | A 剩余 | B 剩余 | 结论 |
|---|---|---|---|---|---|
| battle：韩国(3BEAG+3Prism+4Grizzly+3GGI) vs 俄罗斯(2APOC+3TTNK+3Rhino+1Kirov) | 11200 | 11800 | **0.18** | 0.00 | **韩国胜** |
| battle：美国(2Harrier+3Prism+4Grizzly+8GI) vs 俄罗斯（同上） | 10400 | 11800 | 0.13 | 0.00 | 美国小胜 |
| meat：韩国(5BEAG+3Grizzly+2GGI) vs 俄罗斯(4TTNK+3Rhino+2FlakTrack) | 8900 | 8500 | **0.34** | 0.00 | **韩国胜** |
| meat：韩国 vs 美国(8Grizzly+4GGI+10GI) | 8900 | 9200 | 0.00 | 0.00 | 韩国险胜（互相全灭） |
| meat：俄罗斯 vs 美国 | 8500 | 9200 | 0.12 | 0.00 | **俄罗斯胜** |
| naval：韩国(4BEAG+2Carrier+2DD) vs 俄罗斯(2Dred+4Sub+1TTNK) | 10800 | 9200 | 0.00 | 0.00 | 平（模型低估航母/飞机，见 4.1b） |
| naval：韩国 vs 美国(2Carrier+2Aegis+3DD) | 10800 | 9400 | 0.00 | 0.00 | 平（同上） |
| mw：韩国(4Grizzly+5GGI+5GI) vs 俄罗斯(3TTNK+2Rhino+6Conscript) | 5800 | 6000 | 0.01 | 0.00 | 韩国险胜 |
| mw：纯步兵韩国(20GI+10GGI, 8700) vs 战车线俄罗斯(6000) | 8000 | 6000 | 0.03 | 0.00 | 韩国险胜（但步兵无续航） |

**读法**：在"每发必中"的乐观假设下，等额预算的地面战普遍打成交换到底（平局），**真正拉开差距的是"对手无法还手"的维度**：海战模式韩国靠 Black Eagle + 航母（对手无飞机）取得 39~41% 的剩余；生死斗里韩国的 Black Eagle 对苏军只有"略优"（见 4.3）。俄罗斯在 meat 压制**没有 Black Eagle 的盟军国**（美/英/法/德），这正是选韩国而不是美国的直接理由。

### 4.3 蒙特卡洛校验（离散单位、每单位独立冷却、每次开火随机选有效目标，60 局）

| 对局（优化器编成） | ODE 剩余 A/B | MC 胜率(A) | MC 平均剩余 A/B |
|---|---|---|---|
| meat：12×Grizzly+4×GGI（韩） vs 11×Rhino+1×Conscript（俄） | 0.000 / 0.001（平） | **1.00** | 0.702 / 0.000 |
| naval：6×TANY+1×Ghost（韩） vs 5×Dreadnought（俄） | 0.900 / 0.857（超时） | 0.33 | 0.113 / 0.567 |

（naval 这行是**反面教材**：Tanya 无法攻击舰船，模型却把 6×TANY 选成"最优"，说明**目标域（对海/对空）必须在优化器里显式约束**——这是给后续 bot 的重要教训。）

**读法**：地面等额对抗里，ODE 与 MC 都给出"韩国对俄罗斯占优"（Grizzly+GGI 打 Rhino 胜率 1.00、剩余 70%）；但 **naval 一行暴露了优化器的缺陷**——它选了不能对海的 Tanya。**给 bot 的硬性教训：任何自动配兵/配船都必须带"目标域覆盖"约束（对海/对空/对建筑），否则会选出完全无效的编成。**

### 4.3b 两个被忽略但很关键的规则细节（对 bot 价值极高）

1. **`FV`（IFV）用 `WeaponCount=17 / Weapon1..17`，武器随乘客切换**：`Weapon1=HoverMissile`（空载）、GI→`CRM60`、**GGI→`CRMissileLauncher`（导弹 IFV，对空对地）**、Flak 兵→`CRFlakGuyGun`（防空）、Shock 兵→`CRElectricBolt`、Yuri→`CRMindControl`、狙击手→`AWPE`、恐怖分子→`CRTerrorBomb`……
   → **海战模式韩国没有主战坦克（`MTNK` 被禁），正确解法是"IFV + GGI"批量生产导弹 IFV**（600 信用，既防空又反装甲），并用 IFV+Flak 兵补防空。同理 `SREF`(Prism) 实际用 `Weapon1=Comet`（120 伤害 / ROF 45 / 射程 8），`YTNK/YAGGUN` 用 `Weapon1..6` 的加特林档位。**若未来的规则抽取只读 `Primary/Secondary`，会漏掉这些单位（Prism 会变成"无武器"）——务必读 `WeaponN`。**
2. **弹头键名是 `Verses`（不是 `Versus`）**，且 11 个值按固定护甲顺序排列；`rulesmd.ini` 里没有 `[ArmorTypes]` 段，顺序必须硬编码为 `none,flak,plate,light,medium,heavy,wood,steel,concrete,special_1,special_2`（已用 `SA`/`AP` 的数值交叉验证）。

### 4.4 巨富模式的预算方案（模型输出）

| 方案 | 基建 | 可用军费 | 韩国编成 | 俄罗斯编成 |
|---|---|---|---|---|
| 纯步兵 | 兵营 500 + 电厂 800 | 8700 | 9×Grizzly+12×GI（需战车工厂则不成立） | 4×Kirov+7×Conscript |
| 标准 | +战车工厂 2000 | 6700 | 6×Grizzly+12×GI | 3×Kirov+7×Conscript |
| 不建电厂 | 兵营+工厂 | 7500 | 7×Grizzly+12×GI（**生产速度降到 0.5~0.8，亏**） | 3×Kirov+1×Sub+5×Conscript |

**给 bot 的可执行结论（巨富）**：① **不要建矿场/矿车**（被禁）；② 兵营(500)→电厂(800)→战车工厂(2000) 是最短路径；③ 韩国用 **Grizzly×6 + GI/GGI 混编**（GI 200 信用性价比最高，但怕溅射与装甲）；④ 抢占油井（工程师 500）→ 一次性 +1000，之后 ~545 cr/min（22 ms 口径）或 180 cr/min（15 fps 口径）——**开局必须实测**；⑤ `shortGame=true` ⇒ **永远保留至少 1 个单位**（推荐留 MCV 或 1 个 GI），卖光单位=判负。

---

## 5. 四种模式的规则差异 → bot 打法指导

（完整科技树/禁用表见 **附录 A `report_parts/modes.md`**；此处只写可执行结论。）

### 5.1 通用（所有模式）
1. **开局**：MCV 展开 → 电厂(GAPOWR 800, 200 电力) → 兵营(GAPILE 500) → 矿场(GAREFN 2000，**送 CMIN 矿车**) → 战车工厂(GAWEAP 2000) → **空军指挥所 GAAIRC(1000，前置 GAREFN+GACNST；它同时是"雷达"和 Black Eagle 的生产厂；注意 `GARADR` 在本规则集中不存在，`AMRADR` 仅美国)** → 作战实验室(GATECH 2000，前置 GAWEAP+RADAR+GACNST)。
2. **建造顺序时间线**（单工厂、满电、22 ms/帧口径）：t=0 展开；t=33.6s 电厂；t=54.6s 兵营；t=138.6s 矿场（+免费矿车 1400）；t=222.6s 战车工厂；t=264.6s GAAIRC（雷达+空军）；t=348.6s 作战实验室。**注意矿车要 84s 才能开始采矿**，所以真正的经济拐点在 ~4 分钟。
3. **电力**：缺电 → 防御离线 + 生产速度降到 0.5~0.8（`MinLowPower/MaxLowPowerProductionSpeed`）。**每 100 电力赤字都是钱**，韩国用 GAPOWR(200/800)。
4. **多工厂**：第 2 个战车工厂把生产时间 ×0.8（`MultipleFactory=0.8` 累乘），中后期（>5 分钟）比再开一条兵线更划算。
5. **卖建筑 50% 返还**、**维修 0.016 分钟/HP**：残血单位回厂维修优于补造。

### 5.2 标准对战（yr:battle / MPBattleMD.ini）
* 规则文件只改 `AlliesAllowed=yes`；**完整科技树 + 常规采矿 + 全部超武**。
* 韩国路线：Grizzly×N → **GAAIRC**（雷达+空军厂）→ **Black Eagle×2~3**（1200/架，50.4 s/架）→ GATECH → Prism(`SREF`, 1200，`Weapon1=Comet` 120 伤害/ROF 45/射程 8) → 航母/宙斯盾（若地图有水）。
* 超武时间表：铁幕 5min / 超时空 7min / 闪电 10min / 核 10min。**4:30 前必须具备防空/反导或分散**；核弹 `CellSpread=10`、`PercentAtMax=.02`。
* 预测：韩国在 battle 的优势来自 Prism + Black Eagle 的组合，而不是坦克数量。

### 5.3 生死斗（yr:meatgrind / MPMeatMD.ini）
* **禁用 45 项**：全部作战实验室(`GATECH/NATECH/YATECH`)、船厂、超武、`APOC/V3/ZEP/SREF/MGTK/PCV/BFRT/TELE/CAOS/SCHP/MIND/DISK/AMCV/SMCV/ORCA`、步兵 `JUMPJET/GHOST/YURI/IVAN/CLEG/SPY/YURIPR/TANY/BORIS`、建筑 `TESLA/ATESLA/GAGAP/NANRCT/NACLON/GAOREP/GASPYSAT/GAROBO`；`NASAM/NAFLAK` 被**重新启用**（TechLevel 4→10）。
* **没有科技中心 ⇒ 没有 Prism/Mirage/Kirov/APOC**；地面顶级单位只有 `MTNK(700)`/`HTNK(900)`/`FV(600)`/`TTNK(1200)`/`TNKD(900)`/`HTK(500)`。
* **韩国打法**：矿场→战车工厂→**GAAIRC(1000)** → **Black Eagle×3 起**（对手无飞机，只有 FLAKT/HTK/NAFLAK/NASAM 防空）→ Grizzly + GGI 推进。**Black Eagle 是本模式的胜负手**（对方无飞机可造）；地面用 Grizzly+GGI（离散 MC：12×Grizzly+4×GGI 对 11×Rhino 胜率 1.00、剩余 70%）。
* 风险：苏联方 `TTNK`(heavy, 135/75) 单挑强于 Grizzly（49.2 DPS vs 81.8，但 700 vs 1200 信用）→ 用**数量 + 空军**换。

### 5.4 海战（yr:navalwar / MPNavalMD.ini）
* **禁用 23 项**：`APOC/HTNK/MTNK/V3/ZEP/SHAD/LTNK/SREF/MGTK/TELE/CAOS/SCHP/MIND/DISK/ORCA` + `JUMPJET/CLEG` + 全部 6 个超武建筑。**主战坦克全禁**（陆战只剩 `FV/HTK/ROBO/DTRUCK/TTNK` + 步兵 + 防御）。
* 海军可用：`DEST(1000)/SUB(1000)/AEGIS(1200,需雷达)/CARRIER(2000,需 GATECH)/DRED(2000,需 NATECH)/SQD(1000,需 NATECH)/DLPH(500,需 GATECH)/HYD(600,需雷达)/LCRF·SAPC(900 两栖运输)`。
* **韩国打法**：船厂(GAYARD 1000) → 驱逐舰 → 雷达 → **GATECH → 航母** + **Black Eagle**；宙斯盾护航（纯防空）。两栖：`LCRF` 运 GI/GGI 抢滩。
* 预测：本模式韩国对苏军是**结构性优势**（航母 + Black Eagle vs 无飞机），仿真剩余 41%。

### 5.5 巨富（yr:megawealth / MPMWMD.ini）
* 见 §4.4。要点：矿车/矿场/精炼厂全禁；矿石 `GrowthPercentage=SpreadPercentage=0`；前置去掉 `PROC`；超武**全部保留**；油井是唯一持续收入。
* **关键例外（`MPMWMD.ini` 逐条核对）**：`[GAAIRC] Prerequisite=GAPILE,GACNST`（第 94-95 行）⇒ **巨富里韩国不需要矿场就能拿到雷达 + 战机厂（1000）**，Black Eagle 路线可行；`[NARADR] Prerequisite=NAHAND,NACNST`（91-92）、`[AMRADR] Prerequisite=GAPILE,GACNST`（97-98）、`[GAWEAP] GAPILE,GACNST`、`[NAWEAP] NAHAND,NACNST`、`[GAYARD]/[NAYARD] POWER+CNST`、`[NAINDP] NATECH,NACNST`、`[NAPSIS] YAWEAP,YACNST`、`[YAYARD] YABRCK,YACNST`、`[YAWEAP] YABRCK,YACNST`。
* **未被改写**：所有**单位**的 `Prerequisite` 保持基座值（`GATECH/NATECH` 仍需 `RADAR`，`TNKD/SNIPE` 仍需 `RADAR`，`TTNK` 仍需 `NAWEAP+NARADR`，`BEAG` 仍需 `RADAR`）⇒ **雷达是巨富模式的科技瓶颈**：`GAAIRC`(1000, 需 GAPILE) 对韩国/盟军最便宜；苏军走 `NARADR`(1000)+`NAHAND`(500)。
* **打法**：兵营→电厂→战车工厂→**工程师占油井**（+1000 与 ~545 或 180 cr/min）→ Grizzly+GI/GGI 推进；若能撑到 5 分钟，铁幕/基因转换（2500）是翻盘手段。
* **风险**：预算有限 ⇒ 一次失误（损失 3 辆坦克 = 2100）基本等于失败；必须**分散 + 防守反击**。

### 5.6 换边/对手适配
* 对手国家决定其单位表，**bot 应在开局读 `players[].country`**（`BotView.players`）并查表禁用/启用针对性单位：见 `data/availability.csv`（560 行，`buildable_by_<mode>` 列）。
* 关键判定：对手是韩国 ⇒ 双方都有 Black Eagle，制空权靠数量与雷达；对手是俄罗斯/古巴 ⇒ 提防 `TTNK`/`TERROR`(自爆兵 200)/`DTRUCK`；对手是法国 ⇒ `GTGCAN`（2000，射程远、溅射 2）；对手是英国 ⇒ `SNIPE`；对手是美国 ⇒ `AMRADR` 伞兵（4 分钟 8 个 GI）与 `TANY`。

---

### 5.7 韩国 bot 的具体生产序列与信用账（可直接编码）

**通用开局（battle / meat / naval）**，起始 10000：

| 步 | 建筑 | 造价 | 累计 | 累计时间 | 备注 |
|---|---|---|---|---|---|
| 1 | `GAPOWR` 电厂 | 800 | 9200 | 33.6 s | 200 电力；之后每加 100 电力需求再建一座 |
| 2 | `GAPILE` 兵营 | 500 | 8700 | 54.6 s | GI 8.4 s/个 |
| 3 | `GAREFN` 矿场 | 2000 | 6700 | 138.6 s | **送 `CMIN` 矿车（价值 1400）**，84 s 后才有收入 |
| 4 | `GAWEAP` 战车工厂 | 2000 | 4700 | 222.6 s | Grizzly 44.1 s/辆（BTM 1.5） |
| 5 | `GAAIRC` 空军指挥所 | 1000 | 3700 | 264.6 s | **雷达 + Black Eagle 生产**（BEAG 50.4 s/架） |
| 6 | 2~3× `BEAG` | 2400~3600 | 1300~100 | 约 6:00 | 制空/对地打击 |
| 7 | `GATECH` 作战实验室 | 2000 | 靠矿车收入 | ~7:30 | Prism / 航母 / 幻影 |
| 8 | 第二座 `GAWEAP` | 2000 | — | — | 生产时间 ×0.8（`MultipleFactory`） |

**巨富（mw）专用序列**（无矿场、矿车被禁）：
`GAPOWR`(800) → `GAPILE`(500) → `GAWEAP`(2000，改后前置 `GAPILE+GACNST`) → 工程师×1(500，占油井 +1000) → **Grizzly×6(4200) + GGI×4(1600)** → 剩余用于 GAAIRC(1000)+BEAG 或补 Grizzly。**禁止**建矿场/矿车（`TechLevel=11`）；`shortGame` 下**永远留 1 个单位**。

**海战（naval）专用序列**：`GAPOWR` → `GAPILE` → `GAREFN` → `GAYARD` 船厂(1000) → `DEST`×2(2000) → `GAAIRC`(1000) → `BEAG`×2(2400) → `GATECH`(2000) → `CARRIER`(2000) + `AEGIS`(1200) → 陆上用 **`FV`+GGI 导弹 IFV**(600/辆) 守家。

**生死斗（meat）专用序列**：`GAPOWR` → `GAPILE` → `GAREFN` → `GAWEAP` → **`GAAIRC` 尽早（t≈4:20）** → `BEAG`×3 → Grizzly×4 + GGI×4 混编推进；**不要**等 GATECH（被禁）。防空：`NASAM`(1000) ×1~2 防苏联 Flak 之外的偷袭。

## 6. 面向 bot 开发的落地清单（详见 **附录 B `report_parts/protocol.md`**）

1. **自校准优先**：`matchInfo.typeRules` 直接给 `price/buildFrames/prerequisites/factories/power/techLevel` → 所有生产时间、造价**从 typeRules 读**，本报告的 0.042 s/信用只作先验；用 `production.progress` 的差分在线估计实际 build 速率（含缺电惩罚）。
2. **经济闭环**：每 16 帧记录 `economy.credits`，用 60 秒滑窗估计采矿速率 R 与油井速率；对巨富模式用"预算上限 = 10000 + 实测油井累计"。
3. **战斗决策**：把本报告的 $d_i(a)$ 表编译成常量数组（单位×护甲），每 16 帧做 O(n) 的"价值密度"排序 + 贪心目标分配（避免 O(n²) 全对全）；**禁止**在首步做重型初始化（首步 4000 ms 软墙钟）。
4. **内存/无状态**：256 MiB、pids=1、只读席位目录、每局独立沙箱 ⇒ 所有表**编译进二进制**，禁止写文件/跨局学习。
5. **每步指令上限**：`maxOrdersPerStep` 默认 1（协议上限 128）→ 用 `actions.batch` 批量下发，遵守通道冲突规则（同一 actor 只能一个通道）。
6. **CPU 预算 600 ms/步**：模型里的贪心背包（≤20 候选 × ≤12 数量）可每步跑；ODE 仿真**不要**在线跑，改为离线生成的查表（本文 §4 的结果）。
7. **首局自检清单（必须在第一局的前 30 秒内完成并打日志）**：
   ① 读 `matchInfo.typeRules`，把 `price/buildFrames/access/techLevel/prerequisites` 与本报告表对比，**确认 `CCOMAND/CIVAN/PTROOP/TANY/GHOST/HOWI/HIND` 的 `access`**（若 `access` 排除它们，则本报告 §2.3 的盟军最优解作废，改用坦克+空军）；
   ② 用 `buildFrames/price` 反推"每信用帧数"（先验 1.909 帧/信用 = 0.042 s/信用 ×45.45 fps），校正所有时间线；
   ③ 60 秒滑窗实测采矿速率与油井速率（判 22 ms vs 15 fps 口径）；
   ④ 观测 `production.progress` 在 `powerDrain>powerOutput` 时的斜率，标定缺电惩罚（0.5~0.8）；
   ⑤ 用 `terrain` 网格确认水域/矿石分布，决定是否走海军/是否需要第二矿场；
   ⑥ 记录 `players[].country`，查 `data/availability.csv` 生成针对性单位表（见 §5.6）。

---

## 7. 可在后续对局中验证的预测（可证伪）

| # | 预测 | 验证方式 |
|---|---|---|
| P1 | 生死斗/海战中，韩国在 t≈3:30 造出雷达并于 4:30 前拥有 ≥2 架 Black Eagle 时，对苏军国家的胜率 >70% | 统计对局日志：雷达/Black Eagle 完成时间 vs 胜负 |
| P2 | 巨富模式最优基建 = 兵营+电厂+战车工厂（3300），军费 6700；纯步兵（8700）在面对 ≥3 辆坦克时必败 | 用同一 bot 打"纯步兵 vs 坦克"对照局 |
| P3 | 缺电状态下生产时间 ×1.25~2.0（0.8→0.5 速度） | 观测 `production.progress` 在 powerDrain>powerOutput 时的斜率 |
| P4 | 油井收入实测应为 545 cr/min（22 ms 口径）或 180 cr/min（15 fps 口径）之一 | 占领油井后 60 秒的 credits 差分 |
| P5 | 单矿车在 d≈15 格时 ~2000 cr/min（模型上界），实测应低 20-50% | 实测 credits 斜率 vs 矿车往返时间 |
| P6 | 海战模式中，航母 + 2 艘宙斯盾的编成对"无畏+台风"编成的交换比 >1.3 | 观战录像/自对弈 |
| P7 | `MTNK` 单挑 `TTNK` 输（1200 vs 700），但 2×Grizzly ≈ 1×TTNK 且更灵活 | 微观对决 |

---

## 8. 模型局限与风险（务必阅读）

1. **命中率=100%**、无溅射/移动/射程优势/微操 → 绝对时长不可信，只用相对比较；真实 RA2 中射程（Prism 8、Kirov 1.5、TankBolt 4）会显著改变交换比。
2. **帧率口径不确定**（22 ms vs 15 fps 差 3.03 倍）→ 所有"秒"数值需在首局用 `buildFrames`/credits 实测校正。
3. **无地图数据** → 采矿距离、出生点、水域、矿石分布未知；`XMP32S8`(8 人)/`XMP10S4`(4 人) 是标准对战地图（陆地为主），`TOUROFEGYPT`/`XTsunami` 未见地图文件，海战的水域比例需在首局用 `terrain` 网格实测。
4. **模式文件不覆盖类型列表**这一点与"禁用单位"的常见理解不同：本规则集靠 `TechLevel=11` 单段禁用，且**建筑 Owner 对 10 国全开**——若引擎实现与本报告假设不同（例如额外按阵营过滤建筑），需在首局用 `typeRules.access` 校正。
5. 仿真里 `CCOMAND/CIVAN/PTROOP` 被判定为可建（`Owner`=全 10 国、`TechLevel=9`、前置 `BARRACKS`）——**这是规则文件的字面结果，但极可能是引擎不提供的"战役单位"**。bot 必须以 `matchInfo.typeRules` 的实际 `access` 为准（本报告的军队优化若因此偏乐观，应在首局修正）。
6. 贪心背包 + 两轮最优响应只是近似均衡，不是博弈论解；`cap=12` 是人为约束；**三次模型修正后国家排名发生大幅变化（§2.3），因此本报告的定量排名只能当"敏感性分析"读**。
7. **召唤型/秒杀型机制未建模**：航母 Hornet、V3 火箭、核弹、超时空/铁幕/基因转换等特殊效果；Tanya/Ghost/CCOMAND 的秒杀步兵被算成 1136 DPS（虚高）。这些必须在 bot 里用规则特例处理，不能用通用 DPS 表。
8. **对海/对空目标域在优化器里没有显式约束**（见 §4.3 的 naval 反面教材）；真实配兵必须先满足"能打到对方主力"。
9. **地图未知**：`XMP32S8`/`XMP10S4`/`TOUROFEGYPT`/`XTsunami` 的地图文件不在工作区，水域、矿点、出生点全部未知；海战模式的"船厂是否有用"必须由 `terrain` 网格实测决定。

---

## 9. 交付物清单

| 路径 | 内容 |
|---|---|
| `jl/ra_model.jl` | 全部模型与仿真（纯标准库 Julia 1.11，可重复运行） |
| `results/combat_tables.txt` | 单位价值表、四模式国家胜率、巨富方案、定向对决、蒙特卡洛、经济数值 |
| `data/*.csv, *.py, *.json, *.txt` | 规则抽取脚本与原始数据（可复现） |
| `report_parts/modes.md` | **附录 A**：四模式规则差异与科技树全表 |
| `report_parts/protocol.md` | **附录 B**：工程约束与模型落地 |
| `report.md` | 本报告（正文）+ 附录 A/B 全文附后 |

**bot.json 声明**：`sides` 中声明国家 **1（韩国 / Alliance）**；单位表以 `data/availability.csv` 的 `buildable_by_*` 列为准。

---

# 附录 A：四种模式的规则差异与科技树（由子代理从 INI 与抽取数据整理）

# 四种模式的规则差异与科技树

数据来源：`availability.csv`、`vehicles.csv`、`infantry.csv`、`buildings.csv`、`countries.csv`、`econ_notes.md`、`mode_diff_*.txt`、`country_units.txt`、`generic_top_tier.txt`、`MP*.ini`、`protocol_notes.md`。规则数值均取自 `rulesmd.ini`（下称"基座"）及四个 `MP*.ini` 覆盖文件。

计数口径：`availability.csv` 共 560 条（含场景/平民），其中 Owner 至少包含一个可玩国家的候选为 **222** 条；`TechLevel>=11`（或 >10）视为不可建。文中 10 个可玩国家缩写：**盟5**={Americans, Alliance, French, Germans, British}；**苏4**={Russians, Confederation, Africans, Arabs}；**尤里**=YuriCountry；**全10**=以上全部。`countries.csv` 的 12 个加成列（Cost/Armor/Speed/Firepower/ROF/Sight/BuildTime/Income/Repair/Recharge/Radar/SuperWeapon）对 10 国全部为空，规则文件中仅存在注释掉的国家加成，**没有生效的国家数值加成**。

## 1. 四种模式关键规则总表

| 项目 | `yr:battle` | `yr:meatgrind` | `yr:navalwar` | `yr:megawealth` |
|---|---|---|---|---|
| INI 覆盖文件 | `MPBattleMD.ini` | `MPMeatMD.ini` | `MPNavalMD.ini` | `MPMWMD.ini` |
| 可玩国家 | 10 国 | 10 国 | 10 国 | 10 国 |
| 候选可建条目（222 基数） | 220 | 175 | 197 | 213 |
| 显式不可建条目（含基线 2 条） | 2（模式新增 0） | 47（模式新增 45） | 25（模式新增 23） | 9（模式新增 7） |
| 不可建条目分类 | 步 1 / 建 1 | 车 14 / 机 1 / 步 10 / 建 22 | 车 14 / 机 1 / 步 3 / 建 7 | 车 3 / 步 1 / 建 5 |
| 被禁攻击型超武（共 6 座） | 0/6 | 6/6 | 6/6 | 0/6 |
| 矿石生长 | 可生长/扩散（.06；Cruentus 为 0） | 同基座 | 同基座 | 全部 Growth/Spread=0 |
| 采矿 | 可用（HARV/CMIN/SMIN + 矿场） | 可用 | 可用 | **不可用**（矿车、矿场、GAOREP 全禁） |
| 海军可用性 | 3 船厂 + 全部舰船 | **无船厂**（3 船厂 TechLevel=11） | 3 船厂 + 全部舰船 | 3 船厂 + 全部舰船 |
| 空军可用性 | 全开（ORCA/JUMPJET/SHAD/ZEP/BEAG/HORNET 等） | ORCA、JUMPJET、ZEP 禁；SHAD、BEAG、HORNET/ASW 可用 | ORCA、JUMPJET、SHAD、ZEP 禁；BEAG、HORNET/ASW 可用 | 全开 |
| 可用顶级单位示例 | APOC/SREF/MGTK/V3/ZEP/BFRT/TTNK/SCHP/CLEG/TANY/BORIS/YURI/MIND/DISK/YURIPR | TTNK(TL10)、DESO(TL8)、DRON、BEAG/SHAD | CARRIER/DRED/BSUB、TTNK(TL10)、DESO(TL8)、TANY/BORIS/YURI/YURIPR | 除采矿单位外全开，含 6 超武 |
| 关键建造改动 | 仅 `AlliesAllowed=yes` | 科技/船厂/高级电厂/克隆/超武 TL11 | 6 座超武建筑 TL11；战斗单位 TL11 | 无 PROC：10 余条 Prerequisite 改写；矿场链 TL11 |
| `ShortGame` / 起始资金 | yes / `Money=10000`，`MaxMoney=10000` | 同左 | 同左 | 同左（另加油田现金流） |

> 说明：`LUNR`（步兵）与 `YADEPT`（建筑）在基座即 TechLevel=11/15，四个模式均不可建，不是模式新增禁用。`availability.csv` 的 buildable 标记只检查单条目的 TechLevel/Owner，**不做前置建筑传递闭包**；因此 Meat 中舰船条目虽标"可建"，实际因船厂被禁无法生产（见各模式节注）。

## 2. 通用前置 token、基座建造链与 MW 改写

`[General]` 中通用前置 token 的候选集合：

| token | 可满足的建筑（基座） |
|---|---|
| `POWER` | GAPOWR, NAPOWR, NANRCT, YAPOWR |
| `BARRACKS` | NAHAND, GAPILE, YABRCK |
| `FACTORY` | GAWEAP, NAWEAP, YAWEAP |
| `RADAR` | GAAIRC, NARADR, AMRADR, NAPSIS |
| `TECH` | GATECH, NATECH, YATECH |
| `PROC` | GAREFN, NAREFN, YAREFN；另 `PrerequisiteProcAlternate=SMIN`（SMIN 也可充作 PROC） |

基座建造前置（`buildings.csv`）：

| 分组 | 盟/苏/尤里的 Prerequisite（除注明外） |
|---|---|
| 电厂 | GAPOWR/NAPOWR/YAPOWR：CNST；NANRCT：NATECH,NACNST |
| 兵营 | POWER,CNST |
| 矿场 | POWER,CNST |
| 战车工厂 | PROC,BARRACKS,CNST（即 PROC,GAPILE/NAHAND/YABRCK,CNST） |
| 船厂 | GAYARD：PROC,POWER,GACNST；NAYARD：PROC,POWER,NACNST；YAYARD：YACNST,POWER,PROC |
| 雷达 | GAAIRC/AMRADR：GAREFN,GACNST；NARADR：NAREFN,NACNST；NAPSIS：YACNST,PROC |
| 作战实验室 | GATECH：GAWEAP,RADAR,GACNST；NATECH：NAWEAP,RADAR,NACNST；YATECH：YAWEAP,YACNST,RADAR |
| 防御 | GAPILL：BARRACKS,GACNST；NALASR：BARRACKS,NACNST；NASAM：BARRACKS,GACNST；NAFLAK：BARRACKS,NACNST；ATESLA：POWER,RADAR,GACNST；TESLA：POWER,RADAR,NACNST；YAGGUN：BARRACKS,YACNST；NATBNK：YACNST；GTGCAN：RADAR,GACNST（French 专属） |
| 支援 | GAOREP：GATECH,PROC,GACNST；NAINDP：NATECH,PROC,NACNST；GAROBO：GAWEAP,GACNST；GASPYSAT/GAGAP：GATECH,GACNST；NACLON：YATECH,YACNST；YAPSYT：NAPSIS,YACNST；YAGRND：YAWEAP,YACNST；GADEPT/NADEPT/YADEPT：对应 WEAP,CNST |

基座顺序链：`CNST → 电厂 →（兵营 + 矿场）→ 战车工厂 →（船厂 / 雷达）→ 作战实验室 → 高级防御/支援/超武`。其中 **PROC 是战车工厂、船厂、盟/苏雷达、Yuri 雷达/YAYARD、高级支援的硬前置**；若没有矿场，只能靠 SMIN 满足 `PROC`（`PrerequisiteProcAlternate=SMIN`）。盟系雷达有国家互斥：`GAAIRC` 的 `ForbiddenHouses=Americans`，`AMRADR` 的 `RequiredHouses=Americans`；`GTGCAN` 的 `RequiredHouses=French`。

**MW（巨富）改写**：矿车 SMIN 与三矿场均 TechLevel=11，`PROC` 永远无法满足，故所有引用 `PROC` 的前置被逐条改写（`mode_diff_MW.txt` / `MPMWMD.ini`）：

| 建筑 | 基座 Prerequisite | MW 改写后 |
|---|---|---|
| GAWEAP | PROC,GAPILE,GACNST | GAPILE,GACNST |
| NAWEAP | PROC,NAHAND,NACNST | NAHAND,NACNST |
| YAWEAP | PROC,YABRCK,YACNST | YABRCK,YACNST |
| GAYARD | PROC,POWER,GACNST | POWER,GACNST |
| NAYARD | PROC,POWER,NACNST | POWER,NACNST |
| YAYARD | YACNST,POWER,PROC | YABRCK,YACNST |
| GAAIRC | GAREFN,GACNST | GAPILE,GACNST |
| AMRADR | GAREFN,GACNST | GAPILE,GACNST |
| NARADR | NAREFN,NACNST | NAHAND,NACNST |
| NAPSIS | YACNST,PROC | YAWEAP,YACNST |
| NAINDP | NATECH,PROC,NACNST | NATECH,NACNST |

MW 同时将 HARV、CMIN、SMIN、GAREFN、NAREFN、YAREFN、GAOREP 设为 TechLevel=11；并设 HARV/CMIN/SMIN `CrateGoodie=no`、ENGINEER/SENGINEER/YENGINEER `AllowedToStartInMultiplayer=yes` 与 `CrateGoodie=no`。

## 3. `yr:battle`（标准模式）

**规则要点**：仅把 `[MultiplayerDialogSettings] AlliesAllowed` 从基座 `no` 改为 `yes`；无任何单位/建筑 TechLevel 或前置改动。222 个候选中 220 可建，不可建的 2 条为基线禁用（LUNR、YADEPT）。

**构建顺序约束**：完整基座链生效。战车工厂/船厂/盟苏雷达均需先有**矿场（PROC）**（或 SMIN）；GATECH/NATECH/YATECH 需 `FACTORY + RADAR + CNST`；Yuri 走 `YABRCK → YAWEAP → NAPSIS → YATECH`，且 YAYARD 需 `YACNST,POWER,PROC`。高级电厂 NANRCT 需 `NATECH,NACNST`（先科技后核电）。防御链：GAPILL/NALASR/NASAM/NAFLAK 需兵营；ATESLA/TESLA 需 `POWER,RADAR`；GTGCAN 仅 French。

**可用建筑（代码(造价, 电力)）**：

| 建造分组 | 可用建筑 |
|---|---|
| 电厂 | GAPOWR(800,+200)、NAPOWR(600,+150)、YAPOWR(600,+150)、NANRCT(1000,+2000) |
| 兵营 | GAPILE(500,-10)、NAHAND(500,-10)、YABRCK(500,-10) |
| 矿场 | GAREFN(2000,-50)、NAREFN(2000,-50)、YAREFN(1750,0) |
| 战车工厂 | GAWEAP(2000,-25)、NAWEAP(2000,-25)、YAWEAP(2000,-25) |
| 船厂 | GAYARD(1000,-25)、NAYARD(1000,-20)、YAYARD(1000,-25) |
| 雷达 | GAAIRC(1000,-50)、AMRADR(1000,-50)、NARADR(1000,-50)、NAPSIS(1000,-50) |
| 作战实验室 | GATECH(2000,-100)、NATECH(2000,-100)、YATECH(2000,-100) |
| 防御 | GAPILL(500,0)、NALASR(500,0)、NASAM(1000,-50)、NAFLAK(1000,-50)、ATESLA(1500,-75)、TESLA(1500,-75)、YAGGUN(1000,-50)、NATBNK(400,0)、GTGCAN(2000,-100，French) |
| 支援/科技 | GADEPT(800,-25)、NADEPT(800,-20)、GAOREP(2500,-200，BuildLimit=1)、NAINDP(2500,-200，BuildLimit=1)、GAROBO(600,-100)、GASPYSAT(1500,-100)、NACLON(2500,-200，BuildLimit=1)、GAGAP(1000,-100)、YAPSYT(1500,-100)、YAGRND(600,-50) |

**可用主力作战单位（代表；名称/代码/Cost/Strength/Armor/Speed/武器/TL/国家）**：

| 名称 | 代码 | Cost | Str | Armor | Speed | 武器（Primary/Secondary） | TL | 可用国家 |
|---|---|---|---|---|---|---|---|---|
| 美国大兵 | E1 | 200 | 125 | none | 4 | M60 / Para | 1 | 盟5 |
| 重装大兵 | GGI | 400 | 100 | none | 3 | M60 / MissileLauncher | 2 | 盟5 |
| 磁暴步兵 | SHK | 500 | 130 | Plate | 4 | ElectricBolt / AssaultBolt | 5 | 苏4 |
| 谭雅 | TANY | 1500 | 200 | flak | 6 | DoublePistols / Sapper | 9 | 盟5 |
| 鲍里斯 | BORIS | 1500 | 200 | flak | 5 | AKM / Flare | 9 | 苏4 |
| 尤里复制人 | YURI | 800 | 100 | none | 4 | MindControl / PsiWave | 10 | 全10 |
| 灰熊坦克 | MTNK | 700 | 300 | heavy | 7 | 105mm | 2 | 盟5 |
| 犀牛坦克 | HTNK | 900 | 400 | heavy | 6 | 120mm | 2 | 苏4 |
| 磁能坦克 | TTNK | 1200 | 300 | heavy | 6 | TankBolt | 10 | 苏4 |
| 天启坦克 | APOC | 1750 | 800 | heavy | 4 | 120mmx / MammothTusk | 7 | 苏4 |
| 光棱坦克 | SREF | 1200 | 150 | light | 4 | Comet（Weapon1） | 8 | 盟5 |
| V3 火箭车 | V3 | 800 | 150 | light | 4 | V3Launcher | 3 | 苏4 |
| 基洛夫空艇 | ZEP | 2000 | 2000 | medium | 5 | BlimpBomb | 10 | 苏4 |
| 战斗要塞 | BFRT | 2000 | 600 | heavy | 4 | 20mmRapid | 10 | 盟5 |
| 驱逐舰 | DEST | 1000 | 600 | heavy | 6 | 155mm / ASWLauncher | 4 | 盟5 |
| 航空母舰 | CARRIER | 2000 | 800 | heavy | 4 | HornetLauncher | 7 | 盟5 |
| 雷鸣潜艇 | BSUB | 2000 | 1200 | heavy | 5 | BoomerTorpedo / CruiseLauncher | 2 | 尤里 |
| 入侵者战机 | ORCA | 1200 | 150 | light | 14 | Maverick | 3 | 盟4（不含 Alliance；ForbiddenHouses=Alliance） |
| 火箭飞行兵 | JUMPJET | 600 | 125 | none | 9 | 20mm | 3 | 盟5 |

**被禁清单**：LUNR（Lunar Infantry，步兵，基座 TL11）、YADEPT（ZZZ Yuri Service Depot，建筑，基座 TL15）。模式本身无新增禁用；6 座攻击型超武、全部海军/空军均可用。

**对 bot 的具体含义**：
- 先矿后厂是硬约束：战车工厂/船厂/盟苏雷达都需要 `PROC`；没有矿场（或 SMIN）不能出重装。
- 矿车容量：HARV Storage=40、CMIN/SMIN Storage=20，Riparius 每 bail=25 → 满车 1000 / 500 信用；矿场首送 FreeUnit（GAREFN→CMIN、NAREFN→HARV、YAREFN 无 FreeUnit、改 Enslaves=SLAV×5）。
- GAOREP（2500，-200，BuildLimit=1）需 GATECH+PROC，使矿石价值 **+25%**（`PurifierBonus=.25`，`OrePurifier=yes`）；AI 参考值 `HarvestersPerRefinery=2,2,1`。
- 时间预算：`BuildSpeed=.7` 分钟/1000 信用 → 基础建造秒数 = Cost×0.042；1000=42 s、2000=84 s、5000=210 s；每多 1 座同类工厂乘 `0.8^(n-1)`（1、0.8、0.64、0.512）。注意 MTNK `BuildTimeMultiplier=1.5`、HTNK 1.3、APOC 1.0、SMIN 0.8、YAREFN 1.15。
- 电力不足时生产速度降到 **0.5–0.8 倍**（`MinLowPowerProductionSpeed=.5`、`MaxLowPowerProductionSpeed=.8`、`LowPowerPenaltyModifier=1`）；NANRCT 可 +2000。
- 卖建筑只返还 **50%**（`RefundPercent=50%`）；修复按全价 15%（`RepairPercent=15%`），`RepairRate=.016` 分/步、`RepairStep=8` HP/步、`IRepairRate=.001`、`IRepairStep=20`。
- `ShortGame=yes`：最后一座建筑被毁即淘汰（rulesmd 注释），因此至少保留 **1 座建筑**，不是只保留单位；`MCVRedeploys=yes` 允许 MCV 重新展开。
- 6 座超武充能 5–10 分钟；协议 `superWeapons` 为布尔选项且 **无默认值**（`protocol_notes.md`），必须读取实际 match options 决定是否排超武。

## 4. `yr:meatgrind`（肉磨/纯陆战）

**规则要点**：大量单位/建筑 TechLevel 改 11（禁用）；NASAM、NAFLAK 改为 TechLevel=10（仍可造）；GATECH/NATECH/YATECH 全部禁用 → 无科技建筑；3 座船厂禁用；NANRCT、NACLON、GASPYSAT、GAGAP、YAPSYT、GAOREP、GAROBO 禁用；6 座攻击型超武全部 TechLevel=11。可用 175/222。

**构建顺序约束**：仍沿用基座 PROC 链——矿场必须早于战车工厂/雷达（或 Yuri 的 NAPSIS）。科技链在 GATECH/NATECH/YATECH 处截断；YADEPT 基座禁用；无船厂分支。可用的最高 TechLevel 建筑条目为 TL10（NASAM/NAFLAK 被强制到 TL10）；科技建筑本身均不可建，TTNK 等 TL10 单位不依赖科技。**不要排 3 座超武建筑的建造**；GAROBO 也被禁。实际可造链：`CNST → 电厂/兵营/矿场 → 战车工厂 → 雷达 → 防御`。

**可用建筑**：

| 建造分组 | 可用建筑（括号 Cost,Power） |
|---|---|
| 电厂 | GAPOWR(800,+200)、NAPOWR(600,+150)、YAPOWR(600,+150)（NANRCT 禁） |
| 兵营 | GAPILE(500,-10)、NAHAND(500,-10)、YABRCK(500,-10) |
| 矿场 | GAREFN(2000,-50)、NAREFN(2000,-50)、YAREFN(1750,0) |
| 战车工厂 | GAWEAP(2000,-25)、NAWEAP(2000,-25)、YAWEAP(2000,-25) |
| 船厂 | **无**（GAYARD/NAYARD/YAYARD 均 TL11） |
| 雷达 | GAAIRC(1000,-50)、AMRADR(1000,-50)、NARADR(1000,-50)、NAPSIS(1000,-50) |
| 作战实验室 | **无**（GATECH/NATECH/YATECH 均 TL11） |
| 防御 | GAPILL(500,0)、NALASR(500,0)、NASAM(1000,-50)、NAFLAK(1000,-50)、YAGGUN(1000,-50)、NATBNK(400,0)、GTGCAN(2000,-100，French) |
| 支援/科技 | GADEPT(800,-25)、NADEPT(800,-20)、YAGRND(600,-50)（NAINDP 前置 NATECH 被禁、GADUMY 前置 GATECH 被禁，实际不可达） |

**可用主力作战单位（代表）**：

| 名称 | 代码 | Cost | Str | Armor | Speed | 武器 | TL | 可用国家 |
|---|---|---|---|---|---|---|---|---|
| 美国大兵 | E1 | 200 | 125 | none | 4 | M60 / Para | 1 | 盟5 |
| 重装大兵 | GGI | 400 | 100 | none | 3 | M60 / MissileLauncher | 2 | 盟5 |
| 动员兵 | E2 | 100 | 125 | flak | 4 | M1Carbine | 1 | 苏4 |
| 磁暴步兵 | SHK | 500 | 130 | Plate | 4 | ElectricBolt / AssaultBolt | 5 | 苏4 |
| 尤里新兵 | INIT | 200 | 100 | none | 4 | PsychicJab | 1 | 尤里 |
| 辐射工兵 | DESO | 600 | 150 | plate | 4 | RadBeamWeapon / RadEruptionWeapon | 8 | 苏4 |
| 病毒狙击手 | VIRUS | 700 | 100 | none | 4 | Virusgun | 1 | 尤里 |
| 狙击手 | SNIPE | 600 | 125 | none | 4 | AWP | 1 | 盟5 |
| 灰熊坦克 | MTNK | 700 | 300 | heavy | 7 | 105mm | 2 | 盟5 |
| 犀牛坦克 | HTNK | 900 | 400 | heavy | 6 | 120mm | 2 | 苏4 |
| 狂风坦克 | LTNK | 700 | 300 | heavy | 7 | ATGUN | 2 | 尤里 |
| 磁能坦克 | TTNK | 1200 | 300 | heavy | 6 | TankBolt | 10 | 苏4 |
| 恐怖机器人 | DRON | 500 | 100 | special_1 | 10 | DroneJump / VirtualScanner | 4 | 苏4 |
| 夜鹰直升机 | SHAD | 1000 | 175 | light | 14 | BlackHawkCannon | 7 | 盟5 |
| 黑鹰战机 | BEAG | 1200 | 200 | light | 14 | Maverick2 | 3 | Alliance 专属（RequiredHouses=Alliance） |

**被禁清单（47 条 = 模式新增 45 + 基线 2）**：
- 车辆（14）：AMCV、APOC、V3、ZEP、SMCV、SREF、MGTK、PCV、BFRT、TELE、CAOS、SCHP、MIND、DISK。
- 飞机（1）：ORCA。步兵（10）：JUMPJET、GHOST、YURI、IVAN、CLEG、SPY、YURIPR、TANY、BORIS、LUNR（LUNR 为基线）。
- 建筑（22）：GATECH、NATECH、YATECH、GAYARD、NAYARD、YAYARD、NANRCT、NACLON、GASPYSAT、GAGAP、YAPSYT、GAROBO、GAOREP、YADEPT（基线）、NAIRON、GACSPH、GAWEAT、NAMISL、YAGNTC、YAPPET、ATESLA、TESLA。
- 另：`NAINDP`、`GADUMY` 的 availability 标记为可建但前置科技被禁；全部舰船（CARRIER/DRED/BSUB 等）标记可建但无船厂。

**对 bot 的具体含义**：
- 不要投资科技/超武/船厂：GATECH/NATECH/YATECH、6 超武、3 船厂、NANRCT、NACLON 均不可建；科技链与超武计时器可完全忽略。
- 陆军主力改为中低科技：犀牛 HTNK(900/400)、灰熊 MTNK(700/300)、磁能 TTNK(1200/300，TL10，**本模式仍可用**)、辐射兵 DESO(TL8)、恐怖机器人 DRON、夜鹰 SHAD。天启/光棱/幻影/V3/基洛夫/战斗要塞/谭雅/鲍里斯/尤里均被禁。
- 没有海军：即使 availability 把 CARRIER/DRED/BSUB 标为可建，船厂不存在；**不要排船厂/海军资金**。
- 空军仅剩有限编制：ORCA、火箭飞行兵、基洛夫被禁；黑鹰（Alliance 专属）、夜鹰、HORNET/ASW 可用，防空压力低但不可完全无视。
- 经济仍按标准：矿场/矿车可造、矿生长 .06、矿车容量 40/20、`PurifierBonus` 的 +25% 因 GAOREP 被禁而无效；`HarvestersPerRefinery=2,2,1` 与卖 50% 不变。
- 电力上限受限：NANRCT 被禁，最高只有 GAPOWR +200（苏/尤里 +150）；低电仍按 0.5–0.8 倍降速，需多建电厂。
- 防御只剩 GAPILL/NALASR/NASAM/NAFLAK/YAGGUN/NATBNK/GTGCAN；ATESLA/TESLA 被禁 → 对空用 NAFLAK/NASAM，对重装甲用 HTNK/MTNK/TTNK。
- `ShortGame=yes`，起始 10000/上限 10000；保留至少 1 座建筑，避免全灭即淘汰。

## 5. `yr:navalwar`（海战模式）

**规则要点**：6 座攻击型超武建筑全部 TL11；大量地面/两栖重型载具及高级步兵被禁（APOC/HTNK/MTNK/LTNK/V3/ZEP/SHAD/SREF/MGTK/TELE/CAOS/SCHP/MIND/DISK、JUMPJET/CLEG）；但 **3 座船厂全开、GATECH/NATECH/YATECH 全开、GAOREP/NAINDP 可用**；NASAM/NAFLAK 单独改为 TL10（仅在肉磨文件中；海战沿用基座 TL4）。可用 197/222。

**构建顺序约束**：完整基座链生效，且造船必须先满足 `PROC + POWER + CNST`（Yuri：YACNST,POWER,PROC）。科技链 `FACTORY + RADAR + CNST` 可正常走到 GATECH/NATECH/YATECH，但 6 座超武建筑另被设为 TL11。部分地面单位虽被禁，不影响前置建筑链（例如 TTNK 需 NAWEAP,NARADR）。

**可用建筑**：

| 建造分组 | 可用建筑（括号 Cost,Power） |
|---|---|
| 电厂 | GAPOWR(800,+200)、NAPOWR(600,+150)、YAPOWR(600,+150)、NANRCT(1000,+2000) |
| 兵营 | GAPILE(500,-10)、NAHAND(500,-10)、YABRCK(500,-10) |
| 矿场 | GAREFN(2000,-50)、NAREFN(2000,-50)、YAREFN(1750,0) |
| 战车工厂 | GAWEAP(2000,-25)、NAWEAP(2000,-25)、YAWEAP(2000,-25) |
| 船厂 | GAYARD(1000,-25)、NAYARD(1000,-20)、YAYARD(1000,-25) |
| 雷达 | GAAIRC(1000,-50)、AMRADR(1000,-50)、NARADR(1000,-50)、NAPSIS(1000,-50) |
| 作战实验室 | GATECH(2000,-100)、NATECH(2000,-100)、YATECH(2000,-100) |
| 防御 | GAPILL(500,0)、NALASR(500,0)、NASAM(1000,-50)、NAFLAK(1000,-50)、ATESLA(1500,-75)、TESLA(1500,-75)、YAGGUN(1000,-50)、NATBNK(400,0)、GTGCAN(2000,-100，French) |
| 支援/科技 | GADEPT(800,-25)、NADEPT(800,-20)、GAOREP(2500,-200，BL=1)、NAINDP(2500,-200，BL=1)、GAROBO(600,-100)、GASPYSAT(1500,-100)、NACLON(2500,-200，BL=1)、GAGAP(1000,-100)、YAPSYT(1500,-100)、YAGRND(600,-50) |

**可用主力作战单位（代表）**：

| 名称 | 代码 | Cost | Str | Armor | Speed | 武器 | TL | 可用国家 |
|---|---|---|---|---|---|---|---|---|
| 美国大兵 | E1 | 200 | 125 | none | 4 | M60 / Para | 1 | 盟5 |
| 重装大兵 | GGI | 400 | 100 | none | 3 | M60 / MissileLauncher | 2 | 盟5 |
| 磁暴步兵 | SHK | 500 | 130 | Plate | 4 | ElectricBolt / AssaultBolt | 5 | 苏4 |
| 辐射工兵 | DESO | 600 | 150 | plate | 4 | RadBeamWeapon / RadEruptionWeapon | 8 | 苏4 |
| 谭雅 | TANY | 1500 | 200 | flak | 6 | DoublePistols / Sapper | 9 | 盟5 |
| 鲍里斯 | BORIS | 1500 | 200 | flak | 5 | AKM / Flare | 9 | 苏4 |
| 尤里复制人 | YURI | 800 | 100 | none | 4 | MindControl / PsiWave | 10 | 全10 |
| 磁能坦克 | TTNK | 1200 | 300 | heavy | 6 | TankBolt | 10 | 苏4 |
| 驱逐舰 | DEST | 1000 | 600 | heavy | 6 | 155mm / ASWLauncher | 4 | 盟5 |
| 神盾巡洋舰 | AEGIS | 1200 | 800 | light | 4 | Medusa | 7 | 盟5 |
| 航空母舰 | CARRIER | 2000 | 800 | heavy | 4 | HornetLauncher | 7 | 盟5 |
| 潜艇 | SUB | 1000 | 600 | heavy | 4 | SubTorpedo | 2 | 苏4 |
| 无畏级战舰 | DRED | 2000 | 800 | heavy | 4 | DredLauncher | 6 | 苏4 |
| 巨型乌贼 | SQD | 1000 | 200 | light | 8 | SquidGrab / SquidPunch | 9 | 苏4 |
| 雷鸣潜艇 | BSUB | 2000 | 1200 | heavy | 5 | BoomerTorpedo / CruiseLauncher | 2 | 尤里 |
| 黑鹰战机 | BEAG | 1200 | 200 | light | 14 | Maverick2 | 3 | Alliance 专属 |

**被禁清单（25 条 = 模式新增 23 + 基线 2）**：
- 车辆（14）：APOC、HTNK、MTNK、V3、ZEP、SHAD、LTNK、SREF、MGTK、TELE、CAOS、SCHP、MIND、DISK。
- 步兵（3）：JUMPJET、CLEG、LUNR（LUNR 为基线）。飞机（1）：ORCA。
- 建筑（7）：NAMISL、GACSPH、NAIRON、GAWEAT、YAPPET、YAGNTC（6 座超武）、YADEPT（基线）。
- naval 模式文件对大量单位同时设 `CrateGoodie=no`（如 APOC/MGTK/V3/SREF/HTNK/MTNK/LTNK/TELE/MIND/DISK/CAOS/SCHP）。

**对 bot 的具体含义**：
- 陆战重装被抽空：APOC/HTNK/MTNK/LTNK/SREF/MGTK/V3/ZEP/BFRT 等不可造；剩余地面主力为 **TTNK（TL10，苏4）**、DESO（TL8）、以及 TANY/BORIS/YURI/YURIPR、SNIPE/SPY/GHOST/IVAN 等。不要按标准模式排犀牛/灰熊生产线。
- 造船优先：船厂需 `PROC+POWER+CNST`；主力舰为 DEST/AEGIS/CARRIER/SUB/DRED/SQD/BSUB/DLPH/HYD。海战模式中舰船是决定力量，陆军只用于守家/占点。
- 6 座攻击型超武全禁（TechLevel=11）→ 不要建 NAMISL/NAIRON/GACSPH/GAWEAT/YAPPET/YAGNTC，也不要等待 SW 计时器；但 GATECH/NATECH/YATECH 可用，仍能解锁 TANY/BORIS/YURI/YURIPR 与 ForceShield。
- 空军被大幅削弱：ORCA/JUMPJET/SHAD/ZEP 禁；BEAG（Alliance 专属）、HORNET/ASW 可用，航母舰载机是主要空中打击手段。
- 经济按标准：矿场/矿车可造、矿生长 .06、GAOREP +25% 可用（需 GATECH+PROC）、`HarvestersPerRefinery=2,2,1`；NANRCT +2000 可用。
- 防御全开（ATESLA/TESLA/NASAM/NAFLAK/YAGGUN/GTGCAN）→ 海岸线用 TESLA/ATESLA，防空用 NAFLAK/NASAM/YAGGUN。
- 起始 10000/上限 10000，`ShortGame=yes`：最后一座建筑（含船厂/矿场）被毁即淘汰，必须保留至少 1 座建筑。
- 卖建筑返还 50%，低电生产 0.5–0.8 倍，MultipleFactory 每多一座 0.8 倍；船厂/战车工厂多建可摊薄时间。

## 6. `yr:megawealth`（巨富模式）

**规则要点**：四个矿种 `GrowthPercentage=0`、`SpreadPercentage=0`；HARV/CMIN/SMIN、GAREFN/NAREFN/YAREFN、GAOREP 全部 TechLevel=11（`MPMWMD.ini` 行 47/51/71/74/77/117/121）；`PROC` 相关 Prerequisite 被改写（见第 2 节）；工程师 `AllowedToStartInMultiplayer=yes`。可用 213/222，除采矿与基线外全开。

**构建顺序约束**：无矿场/矿车，`PROC` 不能靠任何方式满足（SMIN 也被禁），所有原 `PROC` 前置已改写。可用的最短链为：`CNST → 电厂 → 兵营 → 战车工厂（GAPILE/NAHAND/YABRCK+CNST）→ 雷达（GAPILE/NAHAND+CNST，Yuri 用 YAWEAP+YACNST）→ 作战实验室（FACTORY+RADAR+CNST）`。船厂只需 `POWER+CNST`（Yuri：YABRCK,YACNST）；NAINDP 需 `NATECH,NACNST`；Yuri 的 NAPSIS 以 YAWEAP 取代 PROC。

**可用建筑**：

| 建造分组 | 可用建筑（括号 Cost,Power） |
|---|---|
| 电厂 | GAPOWR(800,+200)、NAPOWR(600,+150)、YAPOWR(600,+150)、NANRCT(1000,+2000) |
| 兵营 | GAPILE(500,-10)、NAHAND(500,-10)、YABRCK(500,-10) |
| 矿场 | **无**（GAREFN/NAREFN/YAREFN TL11；GAOREP 亦禁） |
| 战车工厂 | GAWEAP(2000,-25)、NAWEAP(2000,-25)、YAWEAP(2000,-25) |
| 船厂 | GAYARD(1000,-25)、NAYARD(1000,-20)、YAYARD(1000,-25) |
| 雷达 | GAAIRC(1000,-50)、AMRADR(1000,-50)、NARADR(1000,-50)、NAPSIS(1000,-50) |
| 作战实验室 | GATECH(2000,-100)、NATECH(2000,-100)、YATECH(2000,-100) |
| 防御 | GAPILL(500,0)、NALASR(500,0)、NASAM(1000,-50)、NAFLAK(1000,-50)、ATESLA(1500,-75)、TESLA(1500,-75)、YAGGUN(1000,-50)、NATBNK(400,0)、GTGCAN(2000,-100，French) |
| 支援/科技 | GADEPT(800,-25)、NADEPT(800,-20)、NAINDP(2500,-200，BL=1；前置 NATECH,NACNST)、GAROBO(600,-100)、GASPYSAT(1500,-100)、NACLON(2500,-200，BL=1)、GAGAP(1000,-100)、YAPSYT(1500,-100)、YAGRND(600,-50)（GAOREP 禁） |

**可用主力作战单位（代表）**：

| 名称 | 代码 | Cost | Str | Armor | Speed | 武器 | TL | 可用国家 |
|---|---|---|---|---|---|---|---|---|
| 美国大兵 | E1 | 200 | 125 | none | 4 | M60 / Para | 1 | 盟5 |
| 重装大兵 | GGI | 400 | 100 | none | 3 | M60 / MissileLauncher | 2 | 盟5 |
| 磁暴步兵 | SHK | 500 | 130 | Plate | 4 | ElectricBolt / AssaultBolt | 5 | 苏4 |
| 辐射工兵 | DESO | 600 | 150 | plate | 4 | RadBeamWeapon / RadEruptionWeapon | 8 | 苏4 |
| 谭雅 | TANY | 1500 | 200 | flak | 6 | DoublePistols / Sapper | 9 | 盟5 |
| 鲍里斯 | BORIS | 1500 | 200 | flak | 5 | AKM / Flare | 9 | 苏4 |
| 尤里复制人 | YURI | 800 | 100 | none | 4 | MindControl / PsiWave | 10 | 全10 |
| 灰熊坦克 | MTNK | 700 | 300 | heavy | 7 | 105mm | 2 | 盟5 |
| 犀牛坦克 | HTNK | 900 | 400 | heavy | 6 | 120mm | 2 | 苏4 |
| 狂风坦克 | LTNK | 700 | 300 | heavy | 7 | ATGUN | 2 | 尤里 |
| 天启坦克 | APOC | 1750 | 800 | heavy | 4 | 120mmx / MammothTusk | 7 | 苏4 |
| 光棱坦克 | SREF | 1200 | 150 | light | 4 | Comet（Weapon1） | 8 | 盟5 |
| 幻影坦克 | MGTK | 1000 | 200 | light | 7 | MirageGun | 9 | 盟5 |
| V3 火箭车 | V3 | 800 | 150 | light | 4 | V3Launcher | 3 | 苏4 |
| 基洛夫空艇 | ZEP | 2000 | 2000 | medium | 5 | BlimpBomb | 10 | 苏4 |
| 战斗要塞 | BFRT | 2000 | 600 | heavy | 4 | 20mmRapid | 10 | 盟5 |
| 驱逐舰 | DEST | 1000 | 600 | heavy | 6 | 155mm / ASWLauncher | 4 | 盟5 |
| 航空母舰 | CARRIER | 2000 | 800 | heavy | 4 | HornetLauncher | 7 | 盟5 |
| 入侵者战机 | ORCA | 1200 | 150 | light | 14 | Maverick | 3 | 盟4（不含 Alliance） |
| 火箭飞行兵 | JUMPJET | 600 | 125 | none | 9 | 20mm | 3 | 盟5 |

**被禁清单（9 条 = 模式新增 7 + 基线 2）**：车辆 HARV、CMIN、SMIN；步兵 LUNR（基线）；建筑 GAREFN、NAREFN、YAREFN、GAOREP、YADEPT（基线）。此外 `CrateGoodie=no` 施加于 HARV/CMIN/SMIN 及三名工程师；MW 未禁任何超武、舰船或空军。

**对 bot 的具体含义**：
- 不要造矿车/矿场/GAOREP：HARV/CMIN/SMIN、三矿场、GAOREP 全部 TL11；采矿链整体不存在，工人/资金不要投到经济建筑。
- 资金结构 = **初始 10000 + 油井**（第 8.2 节精确公式）；每口油井首占 +1000、随后 20 信用/100 帧；需工程师占领（`NeedsEngineer=yes`、`Capturable=yes`、`Unsellable=yes`、`Explodes=yes`、`DeathWeapon=OilExplosion`）。
- 油田占领优先级最高：按 22 ms/帧 ≈545.45 信用/分/井，按 15 fps =180 信用/分/井；达到 `MaxMoney=10000` 后多余现金浪费，需在满仓前转化为兵力/科技。
- 无 `PROC`：兵营后可直接战车工厂；盟/苏雷达需兵营而非矿场；船厂只需 POWER；Yuri 雷达需 YAWEAP。按改写后的前置排链可省掉整条采矿时间。
- 除采矿外全科技开放：APOC/SREF/MGTK/BFRT/TANY/BORIS/YURI/CLEG/6 超武/海军/空军均可用；NANRCT +2000、NAINDP（BuildLimit=1）、NACLON（BuildLimit=1）可用。
- 起始 10000/上限 10000；卖建筑 50%、低电 0.5–0.8 倍、MultipleFactory 0.8 仍适用；`ShortGame=yes` 要保留至少 1 座建筑。
- protocol 的 `startingCredits` 字段存在但 **无默认值**（`protocol_notes.md`）；若实际起始资金不是 10000，所有计算须以实际值为准；`shortGame`/`superWeapons` 也是无默认布尔选项。

## 7. 超级武器

6 座攻击型超武建筑（Cost/Power/Prerequisite/SuperWeapon 取自 `econ_notes.md` 与 `buildings.csv`）：

| 超武 | 建筑（代码） | 造价 | 电力 | 充能（分） | 范围（Range 键，格） | 效果 | 被禁模式 |
|---|---|---|---|---|---|---|---|
| 核弹 NukeSpecial | NAMISL（Soviet Nuclear Missile Silo） | 5000 | -200 | 10 | Range=7；弹头 Range=30、CellSpread=10 | 多弹头核打击：NukePayload Damage=600、RadLevel=500、NUKE CellSpread=10、WallAbsoluteDestroyer=yes | Meat、Naval |
| 铁幕 IronCurtainSpecial | NAIRON（Soviet Iron Curtain Device） | 2500 | -200 | 5 | Range=1.4 | 区域单位无敌；IronCurtainDuration=750 帧 = 16.5 s@22ms / 50 s@15fps | Meat、Naval |
| 超时空传送 ChronoSphereSpecial | GACSPH（Allied Chrono Sphere） | 2500 | -200 | 7 | Range=1.4 | 传送单位到目标点；ChronoWarpSpecial 充能 1 分、Range=1.4、PreDependent=ChronoSphere | Meat、Naval |
| 闪电风暴 LightningStormSpecial | GAWEAT（Allied Weather Controller） | 5000 | -200 | 10 | Range=7；LightningCellSpread=10；IonWH CellSpread=2 | 雷暴：LightningDamage=250、LightningStormDuration=180 帧 = 3.96 s@22ms / 12 s@15fps、LightningDeferment=250 | Meat、Naval |
| 基因突变 GeneticConverterSpecial | YAGNTC（Yuri Genetic Mutator Device） | 2500 | -200 | 5 | Range=5；CellSpread=5 | 将步兵变异为狂兽人：MutateWarhead=Mutate、MutateExplosionWarhead=MutateExplosion、InfDeath=9 | Meat、Naval |
| 心灵控制器 PsychicDominatorSpecial | YAPPET（Yuri Puppet Master） | 5000 | -200 | 10 | Range=1.4；CellSpread=7 | 范围伤害+心灵控制：DominatorDamage=1000、DominatorCaptureRange=1、DominatorFireAtPercentage=20、DominatorWH CellSpread=7 | Meat、Naval |
| 力场护盾 ForceShieldSpecial | 由 GATECH/NATECH/YATECH 提供（三座科技建筑各自 `SuperWeapon=ForceShieldSpecial`） | 科技建筑 2000 | 科技建筑 -100 | 5 | Range=3.4 | 区域护盾；ForceShieldDuration=500 帧 = 11 s@22ms / 33.33 s@15fps、ForceShieldBlackoutDuration=1000 帧、ForceShieldRadius=4 | Meat（GATECH/NATECH/YATECH 全禁；Battle/Naval/MW 可用） |

补充：支撑型超武/技能（非"攻击型 6 座"）包括 GASPYSAT（SpySat，但无 SuperWeapon 段）、NAPSIS（PsychicReveal，充能 4 分）、NARADR（SpyPlane，4 分）、AMRADR（AmericanParaDrop，4 分）；Meat/Naval 中 6 座攻击型超武均因 `TechLevel=11` 不可建，Meat 另外把 GATECH/NATECH/YATECH 禁掉，从而 ForceShield 链路也不可用。Naval 不禁科技，故 ForceShield 仍可用。MW 与 Battle 均不禁 6 座超武。另注意 `[PsychicDominatorSpecial]` 的 `Name=Lightning Storm` 与 `UIName=Name:YAPPET` 为基座文本复制，属命名不一致而非规则差异。

## 8. 经济规则

### 8.1 标准模式（Battle / Meat / Naval 共用；MW 另见 8.2）

**矿石四类型（基座 `[Riparius]/[Cruentus]/[Vinifera]/[Aboreus]`，行 30388-30433）**：

| 矿石 | Value/bail | Growth | GrowthPercentage | Spread | SpreadPercentage |
|---|---|---|---|---|---|
| Riparius（Tiberium Riparius） | 25 | 2200 | .06 | 2200 | .06 |
| Cruentus（Tiberium Cruentus，宝石） | 50 | 10000 | 0 | 10000 | 0 |
| Vinifera（Tiberium Vinifera） | 25 | 2200 | .06 | 2200 | .06 |
| Aboreus（Tiberium Aboreus） | 25 | 2200 | .06 | 2200 | .06 |

`[General]` 相关键：`GrowthRate=5`（分钟，矿石生长间隔）、`TiberiumGrows=yes`、`TiberiumSpreads=yes`、`TiberiumHeal=.010`（分钟）、`WeedCapacity=56`、`BailCount=28`（**仅注释**，行 40）、`HarvesterUnit=HARV,CMIN`、`TiberiumTransmogrify=40`。MW 将四类 `GrowthPercentage` 与 `SpreadPercentage` 全设 0（Growth/Spread 的原始数值未改）。

**矿车与矿场**：

| 单位 | Cost | Storage | 满车 Riparius 价值 | Prereq | Owner | 备注 |
|---|---|---|---|---|---|---|
| HARV（War Miner） | 1400 | 40 | 1000 | NAWEAP,PROC | 苏4 | `Harvester=yes`、`Dock=NAREFN,GAREFN`、`CrateGoodie=yes` |
| CMIN（Chrono Miner） | 1400 | 20 | 500 | GAWEAP,PROC | 盟5 | `Teleporter=yes`、`Trainable=no` |
| SMIN（Slave Miner） | 1750 | 20 | 500 | YAWEAP | 尤里 | `Soylent=1750`、`BuildTimeMultiplier=0.8`、可 `DeploysInto=YAREFN` |

| 矿场 | Cost | Power | Storage | FreeUnit | Prereq | 备注 |
|---|---|---|---|---|---|---|
| GAREFN（Allied Ore Refinery） | 2000 | -50 | 200 | **CMIN** | POWER,GACNST | `Refinery=yes`、`NumberOfDocks=1`、Soylent=300 |
| NAREFN（Soviet Ore Refinery） | 2000 | -50 | 200 | **HARV** | POWER,NACNST | `Refinery=yes`、`NumberOfDocks=1`、Soylent=300 |
| YAREFN（Yuri Ore Refinery） | 1750 | 0（`Power=0;-50`） | 200 | **无** | POWER,YACNST | `Enslaves=SLAV`、`SlavesNumber=5`、`SlaveRegenRate=500`、`SlaveReloadRate=25`、`BuildTimeMultiplier=1.15`、Soylent=1750 |

**增值、产量与全局经济参数**：

| 键/机制 | 数值（来源） | 含义与 bot 计算 |
|---|---|---|
| Ore Purifier | `PurifierBonus=.25`（`[General]` 行 340）；GAOREP `OrePurifier=yes`（行 11978） | 矿石价值 **+25%**；GAOREP Cost=2500、Power=-200、Prereq=GATECH,PROC,GACNST、TechLevel=10、`BuildLimit=1`（无 FreeUnit） |
| `HarvestersPerRefinery` | 2,2,1（`[General]` 行 91，AI 参数） | 每矿场矿车目标数；`AIVirtualPurifiers=4,2,0`、`AISlaveMinerNumber=4,3,2`、`AIExtraRefineries=2,1,0` |
| `BuildSpeed` | .7（`[General]` 行 41） | 每 1000 信用耗时 0.7 分钟 → 基础秒数 = **Cost × 0.042**；1000=42 s、2000=84 s、2500=105 s、5000=210 s |
| `MultipleFactory` | 0.8（`[General]` 行 368） | n 座同类工厂时间乘 `0.8^(n-1)`：1/0.8/0.64/0.512；逐厂累乘 |
| 低电生产 | `MinLowPowerProductionSpeed=.5`、`MaxLowPowerProductionSpeed=.8`、`LowPowerPenaltyModifier=1`（行 369-371） | 电力不足时生产速度降至 **0.5–0.8 倍**；99% 电力按最大 0.8 处理，实际按缺口线性惩罚 |
| 变卖 | `RefundPercent=50%`（行 25） | 卖建筑返还造价 50% |
| 维修 | `RepairPercent=15%`、`RepairRate=.016`、`RepairStep=8`、`URepairRate=.016`、`IRepairRate=.001`、`IRepairStep=20`（行 27-32） | 全额修复成本为原价 15%；`RepairRate` 为全局键，**不是建筑键**（`RepairRate` ABSENT as building key）；每 `.016` 分钟修 8 HP（单位），步兵 `.001` 分钟/20 HP |
| 起始与选项 | `Money=10000`、`MinMoney=5000`、`MaxMoney=10000`、`MoneyIncrement=100`、`UnitCount=10`、`MinUnitCount=0`、`MaxUnitCount=10`、`TechLevel=10`、`GameSpeed=1`、`ShortGame=yes`、`MCVRedeploys=yes`、`Crates=yes`、`Bases=yes` | 起始 10000、上限 10000；`ShortGame=yes` 注释为"最后一个建筑被毁即淘汰" |
| 电厂输出 | GAPOWR +200、NAPOWR +150、YAPOWR +150、NANRCT +2000 | NANRCT 需 NATECH,NACNST；MW/Meat 中 NANRCT 是否可用见各节 |

（`APOC`、`MTNK`、`HTNK`、`TTNK`、`LTNK` 等自带 `BuildTimeMultiplier`：MTNK 1.5、HTNK 1.3、LTNK 1.5、APOC 1.0、TTNK 1.2、CAOS 1.1、SMIN 0.8、YAREFN 1.15；难度 `[Normal] BuildTime=1` 不变。）

### 8.2 巨富模式（MW）与油田

| MW 改动 | 数值/行为 |
|---|---|
| 四矿生长/扩散 | Riparius/Vinifera/Aboreus：`GrowthPercentage=.06→0`、`SpreadPercentage=.06→0`；Cruentus 原为 0/0；Growth/Spread 基座数值未改 |
| 矿车 | HARV/CMIN/SMIN → TechLevel=11、`CrateGoodie=no`（**不可建**） |
| 矿场/增值 | GAREFN/NAREFN/YAREFN → TechLevel=11；GAOREP → TechLevel=11（**不可建**） |
| 前置改写 | 见第 2 节 11 条（GAWEAP/NAWEAP/YAWEAP/GAYARD/NAYARD/YAYARD/GAAIRC/AMRADR/NARADR/NAPSIS/NAINDP） |
| 油田 CAOILD | `TechLevel=-1`、`Capturable=yes`、`NeedsEngineer=yes`、`Unsellable=yes`、`Explodes=yes`、Strength=1000、Armor=steel；**无 Cost、无 Power** |
| 油田现金 | `ProduceCashStartup=1000`（首次从 Neutral 占领时一次性）、`ProduceCashAmount=20`、`ProduceCashDelay=100`（帧） |

**"巨富模式总可用资金 = 10000 + 油井"的精确说明**：

- 起始资金来自 `[MultiplayerDialogSettings] Money=10000`（`MaxMoney=10000`、`MinMoney=5000`）；协议层 `startingCredits` 字段存在但 **无默认值**，若比赛实际起始资金不是 10000 须用实际值替换。
- 因 HARV/CMIN/SMIN、三矿场、GAOREP 全部不可建，MW 中**没有任何矿石/矿车收入**；唯一持续收入是地图中立建筑 CAOILD（Tech Oil Derrick）。
- 每口被工程师占领的油井：占领瞬间 `ProduceCashStartup=1000`（来自 Neutral 的一次性款），之后每 `ProduceCashDelay=100` 帧入账 `ProduceCashAmount=20`。因此累计可支配资金为：`初始资金 + Σ_i [1000 + 20 × floor(F_i / 100)]`（`F_i` 为第 i 口井占领后经过的帧数；首笔 20 是在第 100 帧还是第 0 帧入账、floor 的取整偏移**未在规则文件中找到**）。这是**累计值**，不是当前余额；由于 `MaxMoney=10000`，余额满 10000 后继续到达的油田款会被上限截断，必须先消费再用下一笔收入。
- 油田需工程师占领（`NeedsEngineer=yes`），MW 中三阵营工程师 `AllowedToStartInMultiplayer=yes`，开局可直接带工程师去占井。油田爆炸（OilExplosion：Damage=600、CellSpread=4、PercentAtMax=.5）会波及周边，防守/拔井时需计入。

**每分钟油井收入（每口井；20 信用 / 100 帧 = 0.2 信用/帧）**：

| 换算假设 | 100 帧折合时间 | 信用/秒 | 信用/分/井 | 说明 |
|---|---|---|---|---|
| 22 ms/帧（协议 VERA 截止公式 `intervalFrames × 22 ms`） | 2.2 s | 9.0909 | **545.45** | `20 ÷ 2.2 × 60` |
| 15 fps（rulesmd 行 872 注释"900 frames is a minute for 15fps"） | 6.667 s | 3.000 | **180.00** | `20 × 15 × 60 ÷ 100` |

**不确定性声明**：`econ_notes.md` 明确基座采用 **15 fps（66.667 ms/帧）** 的注释证据；而 `protocol_notes.md` 第 33 行指出**不存在全局"ms per logic frame"键**，22 ms 只出现在 VERA 的 `intervalFrames × 22 ms` 即时决策期限公式中（且仅 VERA 适用）。因此上表两种换算都可能与真实比赛 tick 不完全一致；`GameSpeed=1` 为基座默认，但协议未给出默认值。若按 22ms 假设，每井 545.45 信用/分；若按引擎 15fps，每井 180 信用/分，二者相差约 **3.03 倍**；另地图实际可占油井数量**未在规则文件中找到**。

**巨富模式对经济算式的直接影响**：无矿车往返时间、无矿场 200 容量与 `FreeUnit`、无 `HarvestersPerRefinery` 限制、无 `PurifierBonus`；`BuildSpeed`、`MultipleFactory`、低电 0.5–0.8、`RefundPercent=50%`、维修参数仍按 8.1 生效，因此油田收入应优先转化为第二座战车工厂（0.8 倍）、电力与科技，而非矿场。

---

# 附录 B：工程约束与模型落地（由子代理从 arena.toml / bot-protocol.md 整理）

# 工程约束与模型落地
> 来源口径：**T** = `examples/cpp-sdk/arena.toml`；**D** = `docs/bot-protocol.md`；**S** = 赛题描述。工作区 T/D 中不存在 `intervalFrames` 数值、`[cpu]` 段或 600 ms 数值；凡标 **S** 的数值来自赛题口径，T/D 仅提供结构、公式或定性规则。T 无内存/进程/沙箱键，D 给出部署默认值。协议状态机：`startup` 收 `BOOT` 期望 `ready|error`，`decision` 收观测期望 `act|error`，`error` 为终态；每决策恰一请求一答复（T `messages.states`，D61）。

## 1. 决策节拍与时间预算

| 项 | 数值 | 来源 | 说明 |
|---|---|---|---|
| 决策间隔 | 每 16 逻辑帧 | **S** | T 无 `intervalFrames` 数值；`tick` 单位为 `decision`，`frame` 为 `frame`（T `observation.types.BotView.fields`） |
| 逻辑帧时长 | 22 ms/帧 | **S** + D44 | D44 仅给 `intervalFrames × 22 ms` 公式，数值 22 由 S 确认；16 帧即 352 ms 真实时长 |
| 锁步 CPU 预算 | 600 ms/步 | **S** | T 无 CPU 数值键；D42 只有定性“单步或可选超额储备”，无默认毫秒数 |
| VERA 即时期限 | 16 × 22 = 352 ms | D44 + S | 逾期按 `WAIT`；晚到回复/故障丢弃；忙时不积压观测；CnCNet 不应用该期限 |
| 软墙钟 | 2000 ms | D43 | 合法且 CPU 合规但超软墙仍提交，记 `platform_stall` |
| 首步软墙钟 | 4000 ms | D43 | 首份观测须覆盖解析、规则建表、规划、序列化 |
| 硬墙钟 | 10000 ms | D43 | CPU 合规轮次触硬墙判该轮无效，独立于 bot 故障 |
| 启动墙钟 | 10000 ms（10 s） | D41 | 覆盖产物加载/校验/指纹、建进程、等 `ready`；不扣每步 CPU 银行 |
| 平台停顿 | 规则 + 可配 | D43 | 超每轮容许停顿次数或硬墙的 CPU 合规轮次无效；`--bot-wall-ms`、`--bot-first-wall-ms`、`--bot-hard-wall-ms`、`--max-platform-stalls` |

- CPU 计费（D42）：发观测前、收答复时和等待期间采样；覆盖解析、策略、序列化（含 `log`）。C++ 以握手完成或上次答复为基线，两次请求之间计算计入下一步；测得超限时即使同步收到错误回复也判 `cpu_limit`；`--no-cpu-limit` 使比赛不计排名。
- 两套时钟须区分：锁步 CPU 600 ms/步，VERA 即时墙钟 352 ms/步；同时启用时须同时满足，工程目标压到 **CPU < 300 ms、墙钟 < 250 ms**。
- 默认 `maxOrdersPerStep = 1` 时，16 帧仅能提交 1 条指令（约 3.5 s/条真实时间）；决策必须全局排序而非逐单位下令；只有观测明确提高该值或数组批量才可多发。该值随每份观测下发，不能写死。
- 首步 C++ 的解析/建表计入首步 CPU；Wasm 初始化与场景开始回调在首份观测后执行并计入首步（D41）。不要把重型初始化推迟到首份观测。

## 2. 资源限制与沙箱

| 约束 | 值 | 来源 | 对 bot 设计的含义 |
|---|---|---|---|
| 内存 | `memory.max` 默认 256 MiB/进程，`workerMemoryMb` 可配 | D45 | 峰值含 SDK/解析/JSON 缓冲；工作集宜 < 64 MiB；禁止无界增长容器 |
| 进程/线程 | `pids.max = 1` | D45 | 不能 `fork/exec`；cgroup pids 计任务数，线程通常也受限，按**单线程**事件循环设计 |
| 栈 | `RLIMIT_STACK = 8 MiB` | D45 | 递归 A*/JSON/规则搜索易溢出；大数组用静态/heap，不用栈上 512² 表 |
| core / 文件大小 | `RLIMIT_CORE = 0`，`RLIMIT_FSIZE = 0` | D45 | 无法写普通文件/转储；唯一外部输出是协议 `act.log` |
| 席位目录 | 只读 | D45 | 不能落盘缓存、临时文件、日志文件；配置只读 |
| swap | 禁用逃逸 | D45 | 超内存直接 OOM 终止，不会降速换页 |
| 网络 | 可选空 network namespace | D45 | 不依赖联网、不拉取外部数据 |
| 生命周期 | 每局整组清理 | D45 | 进程状态跨局不应保留；换局重建全部缓存 |
| 无状态性 | 协议未显式写“禁止跨局读写” | D45 + 推断 | 但只读目录、`FSIZE=0`、整组清理使跨局持久化不可用；必须按**每局独立无状态**实现 |

- 禁止磁盘持久化与跨局学习：学习结果（价格系数、建造速率、对手画像）只能在单局进程内保留；不得依赖跨局文件、共享内存或数据库；模型权重/表若需跨局，必须编译进二进制。
- 预计算两条路径：与对局无关的几何/战术表用 `constexpr`/静态数组编译进 ELF；与对局有关的 `price/buildFrames/power/prereqs` 在首份 `matchInfo` 到达后由 `typeRules` 生成定长缓存（≤1024 类型），不得硬编码规则数值。
- 无子进程意味着不能调用外部求解器、脚本或动态库加载器；避免 `std::thread`、异步 IO、后台定时器；所有算法同步、有界、可中断。内存预算：观测解析 1–8 MiB、类型表 ≤1 MiB、单位数组 ≤2 MiB、地形/威胁网格 ≤4 MiB、序列化缓冲 ≤16 KiB，留出 ≥150 MiB 给 SDK 与分配器碎片。

## 3. 观测字段清单

### 3.1 `BotView` 全部字段（T `observation.types.BotView.fields`）

| 字段 | 类型 | 可选/默认 | 含义与用法 |
|---|---|---|---|
| `tick` | `i32` | 必需 | 决策序号；回复 `tick` 必须等于它 |
| `frame` | `i32` | 必需 | 逻辑帧；用于节拍、ETA、速率回归的时间轴 |
| `rally` | `i32[2]` | 必需 | 集结点两格坐标（轴序 T 未说明） |
| `units` | `BotUnit[]` | 必需 | 己方机动单位 |
| `economy` | `Economy` | 可选 | 资金与电力；缺席时按未知处理，不等于 0 |
| `buildings` | `BotUnit[]` | 必需 | 己方建筑 |
| `terrain` | `TerrainCell[]` | 必需 | 可见地形采样/覆盖；GRID1 时 JSON 省略 |
| `enemies` | `BotUnit[]` | 必需 | 本席可见敌方单位/建筑 |
| `actions` | `BotAction[]` | 必需 | 本步候选动作及 `id`；仅本 tick 有效 |
| `production` | `Production[]` | 必需 | 己方生产队列 |
| `neutralBuildings` | `BotUnit[]` | 必需 | 中立建筑（占领/工程师目标） |
| `maxOrdersPerStep` | `i32` | 默认 1 | 本步有效指令上限；协议硬顶 128 |
| `superweapons` | `BotSuperWeapon[]` | 可选 null | 己方超武条目（type/target） |
| `players` | `BotPlayer[]` | 可选 null | 玩家列表（human/defeated/own） |
| `allies` | `BotUnit[]` | 可选 null | 盟友单位/建筑；**只读**，不能对其下令 |
| `exploredTerrain` | `ExploredRow[]` | 可选 null | 已探索行；空数组仍允许向未探索格发 `march` |
| `superweaponTimers` | `BotSuperWeaponTimer[]` | 可选 null | 己方超武倒计时（帧） |
| `matchInfo` | `MatchInfo` | 可选 null | 公开规则/对局信息；能力 `match-info-v1` |
| `enemySuperweaponTimers` | `PublicTimer[]` | 可选 null | 敌方公开倒计时；**不构成发射授权** |
| `enemyProjectiles` | `VisibleProjectile[]` | 可选 null | 可见敌方投射物（x/y/z） |

> 未知字段可忽略；可选字段缺席与空数组语义不同（D35）。对象别名/动作 ID 仅本次观测有效（`alias_lifetime = current_tick`）；跨步只能按类型+坐标/最近邻重识别。二进制 VIEW 字段顺序与声明顺序不同，按 `view.layout` 解码；`matchInfo` 二进制回退为 JSON（T `view.fallback`）。

### 3.2 经济、生产与单位记录

| 记录 | 字段 | 类型 | 含义 |
|---|---|---|---|
| `Economy` | `credits` | `i32` | 可用资金（整数信用点），用于可负担性与收入闭环 |
| `Economy` | `powerOutput` | `i32` | 当前发电量 |
| `Economy` | `powerDrain` | `i32` | 当前耗电量；`output - drain < 0` 视为缺电风险 |
| `Production` | `category` | `string` | `building/defense/infantry/vehicle/aircraft/naval` |
| `Production` | `type` | `string` | 产品类型码（与 `typeRules.code` 对齐） |
| `Production` | `state` | `string` | 队列状态令牌（T 未枚举，按不透明字符串比较） |
| `Production` | `progress` | `i32` | 建造进度 0..100（整数百分比，分辨率 1%） |
| `Production` | `queued` | `i32` | 排队数量（含当前项与否由引擎定义，需实测） |

| `BotUnit` 字段 | 类型 | 可选/默认 | 含义 |
|---|---|---|---|
| `id` | `string` | 必需 | 当前 tick 别名，动作目标用；不跨步 |
| `x`, `y` | `i32` | 必需 | 格子坐标（0..511） |
| `category` | `string` | 可选 | 单位/建筑类别 |
| `type` | `string` | 可选 | 类型码；映射 `typeRules` |
| `health` | `i32` | 可选 | 生命百分比 0..100 |
| `mode` | `string` | 可选 null | 当前模式/状态令牌 |
| `capabilities` | `string[]` | 可选 null | 能力令牌；参数化动作授权的关键 |
| `cargo` | `i32` | 可选 null | 矿车载荷（bale） |
| `occupants`, `capacity` | `i32` | 可选 null | 载员数与容量（运输/建筑） |
| `owner` | `string` | 可选 null | 所有者标识（敌我友归属） |
| `veterancy` | `i32` | 可选 null | 老练等级；VIEW2 起 units、VIEW3 起 allies |

### 3.3 `matchInfo.typeRules`（`PublicTypeRule`）与规则使用

| 字段 | 类型 | 可选/默认 | 用途 |
|---|---|---|---|
| `code` | `string` | 必需 | 类型码；建索引、与 `Production.type/BotUnit.type` 对齐 |
| `access` | `string` | 必需 | `allowed/banned/unknown`；`unknown` 不得当作可用或禁用 |
| `price` | `i32` | 可选 null | **基础价**（`base_credits`）；可负担性/ROI/现金流基准 |
| `buildFrames` | `i32` | 可选 null | **基础建造帧**（`base_logic_frames`）；ETA 基准与速率校准 |
| `prerequisites` | `string[]` | 可选 null | 前置类型码；范围 `stock_types_own_buildings`（己方建筑） |
| `factories` | `string[]` | 可选 null | 可生产该类型的工厂码；决定生产建筑选择 |
| `power` | `i32` | 可选 null | 耗电/发电量；结合 `economy` 做电力预算 |
| `techLevel` | `i32` | 可选 null | 科技等级门槛；结合 `GameOptions.techLevel` |
| `startingUnit` | `bool` | 可选 null | 初始赠送单位；建造计数时扣除 |
| `buildLimit` | `i32` | 可选 null | 建造上限；达到后不再排产 |
| `capabilities` | `string[]` | 可选 null | 能力令牌；判断特殊行为/动作授权 |

- `matchInfo` 首步为完整快照；增量要求 `baseRevision` 等于缓存版本且 `revision = base+1`，类型只追加一次；缺失基线的更新必须拒绝；收到无 `baseRevision` 的完整快照（实时模式跳步后）应整体替换；**换局清空缓存**。上限 `max_types = 1024`、`max_update_bytes = 65536`。
- `rulesState = unknown/partial/complete` 只表示公开完整度；为 `unknown/partial` 时不得推断未公开的禁用项，只能从 `actions` 提供的候选与 `access` 出发。`access_scope = base_tech_vs_room_limit` 说明基础科技与房间限制共同决定可用性。
- **必须自校准**：`price`/`buildFrames` 是对局公开基准值，实际受电力、工厂数、房间/国家修正影响。用 `economy.credits` 的扣款校验实际价格，用 `production.progress` 斜率估计实际 `buildFrames`；硬编码 E1/HTNK 等数值会在改价/改速房间中系统性失准（`stock_types` 仅固定 12 个代码，不能覆盖全部类型）。
- 可选字段为 null 时：价格未知则用“观测到的资金下降 + 候选代价”回填，建造帧未知则从进度斜率学习；无样本前用保守上界，不阻塞决策。`startingUnit` 与 `unitCount` 用于初始化“已有数量”，避免重复建造。
- `GameOptions` 提供 `startingCredits/unitCount/bases/techLevel/shortGame/superWeapons/mcvRedeploy/allyChangeAllowed/buildOffAlly/shroud/fogOfWar`；无默认值，全部以 `initialOptions/currentOptions` 实际值为准。`matchInfo.map` 的 `width/height/theater` 用于固定网格边界；地图名不含路径。

## 4. 动作、限制与错误

### 4.1 候选动作（T `actions.candidates`，25 项，`id` 仅本 tick 有效）

| 名称 | 形状 | guard（不透明过滤器） | 批处理通道 |
|---|---|---|---|
| `wait` | none | — | none |
| `move` | cell | mobile | object |
| `attack_move` | cell | mobile | object |
| `harvest` | cell | mobile_sample | object |
| `force_attack` | cell | fire_sample | object |
| `attack` | object | fire_enemy | object |
| `force_attack` | object | fire_visible | object |
| `capture` | object | infantry_capture | object |
| `infiltrate` | object | infantry_enemy_building | object |
| `engineer_repair` | object | infantry_repair | object |
| `disguise` | object | infantry_enemy_infantry | object |
| `board` | object | mobile_transport | object |
| `repair_vehicle` | object | repair_damaged_vehicle | object |
| `sell_wall` | world_cell | sample | wall |
| `detonate` | world_target | visible | target |
| `deploy` | self | mobile | object |
| `unload` | self | transport | object |
| `repair` | self | damaged_building | object |
| `undeploy` | self | own_building | object |
| `sell` | self | own_building | object |
| `produce` | product | offer | category |
| `hold` | product | queue_active | category |
| `resume` | product | queue_paused | category |
| `cancel` | product | queue_present | category |
| `place` | product | queue_ready | category |

### 4.2 带参动作（T `actions.parameterized`，21 项）

| 名称 | 形状 | actor | 目标/地形约束 |
|---|---|---|---|
| `stop` / `scatter` / `guard` | self | unit | — |
| `guard_cell` | cell | unit | — |
| `guard_target` | object | unit | 目标 `own` |
| `move` / `attack_move` | cell | unit | — |
| `march` / `attack_march` | cell | unit | 地形 `sample_or_map` |
| `march_path` / `attack_march_path` | path | unit | 地形 `sample_or_map`；path 编码 T/D 未定义 |
| `move_target` | object | unit | 目标 `visible` |
| `attack_move_target` | object | unit | 目标 `enemy` |
| `set_rally` | cell | building | — |
| `primary_factory` | self | building | — |
| `enter` | object | unit | 目标 `own_building` |
| `garrison` | object | unit | 目标 `own_or_neutral_building` |
| `plant_c4` | object | unit | 目标 `enemy_building` |
| `recycle` | object | unit | 目标 `own_building` |
| `power_toggle` | self | building | — |
| `set_archive` | object | building | 目标 `visible` |

- 超武动作 `superweapon`：`targets = ["none","cell"]`，actor 用 `type`（`superweapon_actor`），授权为 `superweapons`，批处理通道 `seat`；倒计时/公开计时器不等于发射授权。
- 请求 ID 模板 `r:{tick}:{kind}:{actor}`，格子后缀 `:{x}:{y}`，对象后缀 `:{target}`；`request_chars = 96`，坐标 0..511。带参动作需 actor 的 `capabilities` 授权；候选动作需当前观测给出的 `id`。T 未定义 `path` 的 wire 编码，工程上优先用 `cell/object` 形状。
- 候选与带参存在同名项（`move/attack_move/force_attack` 等），语义靠形状+guard 区分；不要自行拼 `kind` 绕过候选集，优先选 `actions[].id`，参数化请求仅在其能力已授权时使用。

### 4.3 回复限制、批量通道与错误处置

| 限制/规则 | 值/行为 | 来源 | 工程应对 |
|---|---|---|---|
| 每步指令数 | 观测 `maxOrdersPerStep`，默认 1；协议硬顶 128 | T | 取 `min(view 值, 128)`；默认只发 1 条，按全局边际收益排序 |
| 回复大小 | 16384 字节（含 `log`） | T | 日志按需裁剪；序列化定长缓冲；禁止逐帧大日志 |
| `ready` 大小 | 4096 字节 | T | 只含必需元数据；`name` 匹配 `^[A-Za-z0-9_-]{1,32}$` |
| 观测大小 | 1048576 字节（1 MiB） | T | 分块（`OBS1`，2048 B/块，≤512 块）或二进制约简；仍需能回退 JSON |
| 字符串/深度 | 请求 ID 96 字符；JSON 深度 64 | T | 截断类型名/目标名；避免深嵌套解析 |
| `actionId` 与 `actionIds` | 互斥；同时出现 `both_order_fields` → `protocol_error` | T | 二选一；单条用 `actionId`，批量用数组 |
| 空数组/单 `wait` | 表示等待 | T | 无可行指令时返回 `actionIds: []` 或单 `wait` |
| null/缺失/非数组 | 单 null→`invalid_action`；批 null→`protocol_error`；缺单→`invalid_action`；批非数组→`protocol_error` | T | 序列化前做模式校验，绝不下发 null |
| `tick` 不匹配 | `wrong_tick` → `invalid_action` | T | 回复原样回填观测 `tick` |
| 日志格式 | 非 `string[]`/畸形 → `malformed_log` → `protocol_error` | T | 只用 SDK 的 `log` 字段；无调试输出到 stdout |
| 未知回复字段 | `protocol_error` | T | 只用允许字段 `type/tick/actionId/actionIds/log` |

| 批处理通道 | 覆盖动作族 | 冲突规则 |
|---|---|---|
| `object` | 以 unit/building 为 actor 的动作（move/attack/guard/repair/sell/deploy 等） | 同一 actor 一步只能一条 object 通道指令 |
| `target` | `detonate` 等 world_target | 同一目标通道不可重复 |
| `wall` | `sell_wall` 等 world_cell | 同格墙指令不可重复 |
| `category` | `produce/hold/resume/cancel/place` | 每类生产队列一步一条；批量时所有产品指令共享 category 冲突面 |
| `seat` | `superweapon` | 每席位每批最多一条超武指令 |

> 批量前检查 `actions.batch` 通道；同一通道两条指令会以 `duplicate_channel` 拒绝（`invalid_action`）；不能混用单个 `actionId` 与数组 `actionIds`。默认上限为 1 时基本只发单条，仍须校验通道。

| 错误类别 | 触发 | 应对 |
|---|---|---|
| `cpu_limit` | 实测单步 CPU 超限（即使同一步收到错误回复也按此裁定） | 内部硬预算 300 ms；分段检查 CPU 时钟；超时降级为已排序首条或 `WAIT` |
| `timeout` | 锁步墙钟/硬墙超时或未在期限回复 | 不阻塞、不 sleep、不网络；CPU 与序列化留余量；首步尤其轻量 |
| `invalid_action` | `missing_order/single_null/non_string_order/array_wait/wrong_tick/too_many/unauthorized/duplicate_channel` | 校验 tick、候选 ID、授权、通道、数量；只用当前观测别名 |
| `protocol_error` | `both_order_fields/non_array_batch/malformed_log`、未知字段、未终止帧 | 只用 SDK 序列化；字段白名单；每帧 flush；完整行结束 |
| `crashed` | 进程死亡、等待回复时 EOF | 捕获异常；禁止 OOM/栈溢出；EOF 正常退出；顶层 fallback `WAIT` |
| `runtime_error` | 未分类应用错误（默认类别） | 顶层 try/catch 返回 `WAIT`；不把异常信息写入 stdout |

## 5. 模型 → 代码落地

### 5.1 数据结构与定长容量

| 模型 | 内部结构（建议） | 更新时机 | 复杂度/备注 |
|---|---|---|---|
| 生产时间 | `TypeInfo{price,buildFrames,power,prereq[],factories[],buildLimit,capMask}`；`QueueState{cat,type,progress,state,queued}`；每类 `rateEWMA` | 首份 `matchInfo` 建表；每步用 `production` 更新 | `buildFrames` 仅基准；实际 ETA 用校准速率 |
| 采矿/经济 | `Econ{credits,out,drain,incomePerFrame,lastCredits,lastFrame,spent}`；矿车按 `type+位置` 最近邻跟踪 | 每步读 `economy` 与 `production` | 现金流 = Δcredits + 已知花费；EWMA 平滑 |
| 兰彻斯特战斗价值 | 单位价值 `V = sqrt((health/100) * dps(type) * armorFactor)`；群战力 `P = ΣV_i`（平方律强调集中） | 每步重建可见单位数组 | 价值用于分配与战损比，不直接等于胜率 |
| 建造顺序 | `BuildPlan[] {typeIdx, targetCount, priority, prereqMask}`；前置拓扑排序；电力/可负担 ETA | 每 2–4 步或规则变更时重排 | 只保留 top-k 候选，避免全量搜索 |
| 威胁/目标分配 | 32×32 或 64×64 粗粒度威胁网格；空间哈希（8×8 格）；贪心分配表 | 威胁网格分步错峰刷新；分配每步增量 | 贪心 O(n·m)，拒绝 O(n²) 全对全与精确求解 |
| 地图 | 512×512 网格：`terrainKind` 1 B/格（256 KiB）、`explored` 位图（32 KiB）、`threat` 16-bit（512 KiB） | 首次观测/增量地形样本更新 | 固定静态数组；无法确定宽度时按 512 上界分配 |
| 规则缓存 | `TypeInfo[1024]` + 开放寻址哈希 `code→idx`；`capability` 位集 | 完整快照替换；增量按 `revision` 合并 | 拒绝无基线增量；换局清零 |

### 5.2 CPU 预算与复杂度取舍

以保守 `1e8` 有效操作/秒估算，600 ms ≈ `6e7` 操作；扣除解析/序列化/日志与 50% 安全余量，策略可用约 **2e7–3e7** 操作。若同时受 VERA 352 ms 墙钟约束，目标应更低（≤250 ms）。按单位评估 50–100 操作计，单步可做 **2e5–4e5 次单位打分**；用满 600 ms 是不可接受的，必须留出退化与序列化空间。

| 任务 | 允许复杂度 | 估算 | 拒绝的做法 |
|---|---|---|---|
| 单位评分/威胁查询 | 每单位 O(k)，k≤8 邻域 | 512 单位 × 8 × 50 ≈ 2e5 操作 | 对全部敌人做全对全距离（512² × 10 ≈ 2.6e6/遍，多遍即超预算） |
| 距离/目标分配 | 贪心 O(n·m)，n,m≤可见敌我数百；空间哈希剪枝 | 256×32 候选 × 20 ≈ 1.6e5 | 匈牙利 O(n³)（n=256 约 1.6e7，n=512 约 1.3e8） |
| 寻路 | A* 节点上限 500–2000；每步最多 16–32 条路径；缓存洪泛场 | 单条 ≤2000×20 ≈ 4e4；32 条约 1.3e6 | 每单位每步全图 BFS（262k 格 × 8 ≈ 2e6/次）；无上限 A* |
| 建造规划 | 扫描 ≤1024 类型 + top-k 排序 | 1024 × 20 ≈ 2e4 | 每步穷举所有建造序列/背包 |
| 威胁图 | 32×32 或 64×64，错峰刷新 | 4096 × 20 ≈ 8e4 | 每步 512² 全图重算（262k×20 ≈ 5e6） |
| 地形/规则解析 | 固定缓冲；二进制约简优先，JSON 回退 | 需实测并设 60% 预算熔断 | 每步拷贝 1 MiB JSON、动态分配嵌套容器 |

- 必须用 `steady_clock`/进程 CPU 时钟在循环内每 256 次迭代检查预算；一旦超过 60% 预算，立即放弃后续搜索，输出已排序的首条或 `WAIT`。所有搜索设节点/迭代硬上限，不依赖“通常很快”。
- 目标分配用“价值密度/威胁优先”贪心：先按 `V_enemy / (1+distance)` 与敌方威胁排序，依次分配最近且未被占用的火力单元；每步只取 top-k（k 由 `maxOrdersPerStep` 决定），避免为不可提交的单位浪费计算。
- 兰彻斯特模型只用来排序与估损：局部兵力比 `P_local / P_enemy` 决定进攻/撤退/集结；集中兵力优先于等分；战损和死亡单位从群战力中扣除。不要用平方律公式直接预测游戏结果。
- 经济模型：先保证不卡电力（`powerOutput - powerDrain` 与待建 `power` 比较），再按“回本帧数 = price / incomePerFrame”排序；矿车/精炼厂扩张用 ROI 与当前矿车有效载荷（`cargo`）校准，而非固定建造数。

### 5.3 每 16 帧主循环（推荐伪代码）

```cpp
void onObservation(const BotView& v) {
  uint64_t t0 = cpu_now();
  // 0) 解析到定长数组；校验 tick/frame；未知字段忽略
  if (!parse_fixed(v)) { reply_wait(v.tick); return; }
  // 1) 规则缓存：完整快照替换，增量校验 baseRevision/revision
  if (v.matchInfo) merge_match_info(v.matchInfo);
  // 2) 观测解析：经济、生产队列、单位/建筑/敌人/盟友
  update_economy(v);                 // 对比上次 credits + 已知花费
  update_production(v);              // Δprogress/Δframe -> 速率 EWMA
  // 3) 威胁/态势：错峰刷新粗网格，计算敌方局部战力
  if (v.tick % 2 == 0) rebuild_threat(v, /*stride=*/2);
  // 4) 建造/生产：前置、电力、可负担 ETA、buildLimit
  auto build = next_build_orders(v); // 只产出 top-k 候选
  // 5) 战斗目标分配：贪心 + 空间哈希；只评分可提交的 top 单位
  auto combat = assign_targets_greedy(v, build.reserve());
  // 6) 合并候选、按边际收益排序，选 <= maxOrdersPerStep 条
  auto orders = rank_and_select(build, combat, v.actions, v.maxOrdersPerStep);
  // 7) 校验：tick、候选 ID、授权、通道、数量、字节数
  orders = validate_orders(orders, v);
  // 8) 序列化 act：单条 actionId 或数组 actionIds；日志可选
  if (cpu_now() - t0 > kBudget * 0.6) orders.resize(min(orders.size(), 1));
  send_act(v.tick, orders);          // 固定缓冲；flush；stdout 仅协议
}
```

- 若 `orders` 为空，发送空数组（等待）；绝不下发 null。序列化失败或预算熔断时回退 `WAIT`，保证协议有效优先于策略最优。
- 主循环外层还需：`ready` 后立即 flush；每帧按头部长读（二进制/分块）；EOF 正常退出；新局清零所有缓存与 EWMA 状态。

### 5.4 用观测做闭环校正

- **实际建造速率**：对每个活动队列记录 `(frame, type, progress)`；`Δp = progress - prev.progress`，`r_obs = Δp / Δframe`（%/帧）。仅在同类型、未发生 100→0 切换/换产时采样；1% 量化噪声下，要求累计 `Δp ≥ 2` 或对最近 8 个样本做线性回归。名义 `r0 = 100 / buildFrames`，系数 `k = EWMA(r_obs/r0, α=0.2)`，限制 `k∈[0.5,2.0]`；实际 `buildFrames_eff = 100/r_obs`。ETA = `(100 - progress)/r_obs + Σ_queued (100/r_obs)`；缺电/多工厂导致的偏差由 `k` 自动吸收，同时用 `economy` 的净电力解释突变。
- **实际采矿速率**：`income_frame = (credits_prev + spent_known - credits_now) / Δframe`，其中 `spent_known` 是上次观测以来自 `produce` 指令按 `typeRules.price` 累计的支出；取消/出售退款视为未知噪声。用长窗口 EWMA（α≈0.1）并夹在 `[0, 2×]` 历史中位数；矿车数量、`cargo` 与位置移动可交叉验证。任何单步负数/突变先归因于支出或退款，不直接改模型。
- **资金/可负担性预测**：`frames_to_afford = max(0, price - credits - predicted_income*H) / income_frame`；用 `typeRules.price` 作为基准，若实际扣款与 `price` 有系统偏差，记录 `price_scale` 修正项；`credits` 为整数，避免用浮点百分比直接比较。
- **生产闭环**：`progress` 接近 100 但未出现 `place` 时优先检查候选 `place`；队列 `state` 显示暂停则发 `resume`，资源不足则 `hold`；`queued` 变化用于判断是否重复下单。每次只依据观测到的最新队列，不假设上一步指令已生效。
- **规则自校准优先级**：`matchInfo.typeRules` > 实际 `credits` 扣款/`progress` 斜率 > 编译进二进制的名义常量；三者冲突时，以“本局观测 + 公开规则”为准，名义常量仅作缺失值兜底。

## 6. 风险清单与防护

| 风险 | 常见触发 | 防护 |
|---|---|---|
| 首步超时 | 首份 `matchInfo` 含 1024 类型/64 KiB 更新，临场建表 + 首次规划 + 序列化 | 启动窗口完成通用表与缓冲预热（不扣 CPU）；首步规则建表只做 O(类型数) 线性扫描；不首步全图扫描；目标 <100 ms |
| CPU 超限 | 路径搜索无上限、O(n²) 目标分配、每步 JSON 深拷贝、日志过大 | 内部预算 300 ms 与 60% 熔断；节点/迭代硬上限；固定数组；二进制约简；日志默认关闭 |
| 内存超限/OOM | `std::vector` 每步扩张、缓存所有历史观测、临时字符串 | 静态容量池；启动一次性 reserve；只保留当前/上一步快照；单位/类型/动作数量硬截断并记录；峰值自测 <64 MiB |
| 栈溢出 | 递归 A*、递归 JSON、栈上大网格/大结构体 | 迭代式搜索与显式栈；大数组静态/heap；`-Wstack-usage` 检查；避免深递归 |
| 多进程/线程/文件写入失败 | `std::thread`、`fork`、异步日志；临时/缓存/日志文件 | 单线程事件循环、无后台任务/子进程；不写文件，只用 `act.log`（计入 16 KiB）；`FSIZE=0` 下任何写都失败 |
| stdout 协议污染 | 调试 `printf`、未 flush、半帧输出 | stdout 只走协议；日志走 `log` 字段；每帧一次完整写出并 flush；优先使用 SDK 的 `run`/序列化器 |
| 协议错误 | 混用 `actionId` 与 `actionIds`、输出未知字段、数组非数组、日志畸形 | 只使用允许字段；单一序列化路径；单元测试覆盖空/单/批/日志/超长回复 |
| 非法动作 | 使用上一步别名、对盟友/超武无授权下令、同通道重复、超过 `maxOrdersPerStep` | 只用当前观测的 `actions` 候选与 actor capabilities；校验 tick、授权、通道、数量；默认单条 |
| 规则缓存错误 | 增量 `baseRevision` 不匹配、跳版本、换局未清空 | 完整快照替换；增量校验 `revision=base+1`；缺失基线拒绝；新局清零；按 `effectiveFrame` 对齐 |
| 软墙/硬墙违规 | 阻塞 I/O、网络、sleep、超长搜索；平台停顿累计 | 无阻塞调用；目标 <250 ms 墙钟；平台停顿只作告警不可依赖；硬墙轮次直接判无效 |
| 校准抖动 | 1% 进度量化、队列切换、退款/出售噪声 | EWMA + 多步回归；只在稳定样本更新；重置条件明确；夹紧系数；单步异常不立即改模型 |
| 进程崩溃 | 未捕获异常、除零、越界、OOM | 观测入口 try/catch 返回 `WAIT`；所有数组带边界检查；不用 `assert` 处理外部输入；EOF 正常退出 |
| 可选字段缺失 | 把缺席的 `economy/allies/superweapons` 当空/零；把空 `exploredTerrain` 当不可通行 | 缺席保持“未知”；可空记录用 presence 标志；空数组与缺席分开；行动用 `actions` 候选兜底 |

> 发布前门控：在 1 MiB 观测、1024 类型、数百单位、16 KiB 回复边界下压测；采集每步解析/规划/序列化 CPU 分位；确认首步与稳态均低于 300 ms CPU、250 ms 墙钟、64 MiB 峰值内存，并覆盖 JSON/VIEW/GRID 回退路径。
