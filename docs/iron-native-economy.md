# Iron × 原版残酷 AI 经济解剖：yr-brutal-vs-iron-dune-01

证据对象：`runs/yr-brutal-vs-iron-dune-01`（YR-1.001 原版引擎、dotnet-lua、native-brutal、little-piece-of-dune.map、种子 498121141）。帧号一律引用 trace `frame`；manifest `matchLimits.engineFps = 60`，换算时间用 **帧/60**，本文不作其他 fps 假设。

**本局没有结果**：`results.jsonl` 为空，trace 在 step 1689 / f34720 截断，末尾无 `type:"result"`。不能作为胜负证据。native log 在 f34683 正常截止（最后一批 `batch ack=2791 count=5`），syringe.log 无崩溃记录；中断原因未确认。

## 配置字段矛盾（观测事实，不推断原因）

- `manifest.json` 两处矛盾：`settings.maxOrdersPerStep = 128`，而顶层 `maxOrdersPerStep = 128` 同值；但 **trace header `maxOrdersPerStep = 1`**，且每步 `observation.maxOrdersPerStep = 1`。
- 实际发送/回执不按 1 条/步：outcomes 每步数量分布为 0×1106、1×115、2-9 条共数百步、峰值单步 14 条；native log 也记录 `batch ack=2786 count=9`、`batch ack=2791 count=5`（f34582-34683）。**"每步只能出一条指令"的说法不成立**；真实限额的判定需要另行实验，本文不下结论。

## 阵营与前提（rulesmd.ini 核对）

spawn.ini：`Side=2`、`HouseCountries Multi2=3`。按 rulesmd `[Countries]` 索引：2=French（法国）、3=Germans（德国）。旁证：Iron 造出 GTGCAN（`RequiredHouses=French`），敌方出现 TNKD（坦克杀手，`RequiredHouses=Germans`）。盟军内战镜像。

rulesmd 关键值（规则文本，非本局实测）：

- `MultipleFactory = 0.8` —— 注释自述为**时间折扣乘数**（第 n 个同类工厂乘 0.8^(n-1)）。本局 Iron 只有一重，不涉及。
- `BuildSpeed = .7` —— 注释为"造一个 1000 元物品所需分钟数"。
- 前提链：GATECH（2000）需 `GAWEAP,RADAR,GACNST`；SREF（光棱坦克 1200）/MGTK（幻影 1000）需 `GAWEAP,GATECH`；ATESLA（光棱塔 1500）仅需 `POWER,RADAR,GACNST`；CMIN（1400）需 `GAWEAP,PROC`；GAREFN（2000）需 `POWER,GACNST`。
- 观测到的开放顺序与规则一致：GAAIRC 在首座 GAREFN 放置后可下单；GATECH/ATESLA/ORCA 在雷达放置后开放；SREF/MGTK/BFRT/GAOREP 在实验室放置后开放。**未发现开放逻辑错误**。

## 时间线（帧号；敌方为首次可见，≠建成时间）

| 事件 | Iron | 敌方首次可见 |
| --- | --- | --- |
| 兵营 GAPILE | 放置 f841 | f1355 |
| 第 1 座矿厂 GAREFN | 放置 f2140 | f2428 |
| 雷达 GAAIRC | 下单 f5604，放置 f6218 | f9721 |
| 光棱塔 ATESLA | 放置 f7437 | f10629 |
| 实验室 GATECH | 下单 f7207，放置 f8486 | f20893 |
| 巨炮 GTGCAN | 放置 f18501，f19342 后消失且未再出现 | — |
| TNKD（坦克杀手） | — | f5584，可见峰值 4 |
| 灰熊 MTNK | — | f8424，可见峰值 10（f16107） |
| 光棱 SREF | — | f11101，可见峰值 1 |

**可见≠存在**：`arena_visibility.h` 只投影当前可见对象。敌方 CMIN 可见峰值 4、后期灰熊可见数从 10 跌到 1、敌建筑数 f24446 的 38 在 f24549 跌到 19 —— 这些都受视野/黑幕影响（敌方 GAGAP 缝隙产生器 f24426 上线），**不能记为击杀或敌军规模**。

## 油井（观测事实 + 严格受限的推论）

- 全图 4 口中立 CAOILD；Iron 工程师自 f1644 起连续夺取，f2695-f4158 间四口全部在己方建筑列表出现（u12/u13/u16/u22）。
- u12 (68,55)：f11574 后不再出现，直至终局未重现。u13 (86,73)：f23640 后同样永久消失。u16/u22 持有到终局。
- 己方建筑在本 trace 中**从不闪断**（单位会闪断，建筑不会）：12 例建筑消失全部持续至终局。**因此"消失=永久损失"在本局成立，但无法分辨摧毁/占领/间谍**；全局没有 `sell` 指令回执（sell outcomes = 0）只排除"自己卖掉"，不能排除其他 removal 方式。
- 油井收入数值未在本局标定，不引用任何推算值。

## 生产纪律（本局核心观测）

### 暂停归因：指令计数 + 现金轨迹

- `hold` 指令 **41 条全部 executed**（MTNK 18、ORCA 9、JUMPJET 5、GGI 3、ENGINEER 2、MGTK 2、E1/ADOG 各 1）；`resume` **35 条全部 executed**。存在长间隔未恢复：MTNK f14332 hold → f17056 resume（2724 帧）；f20229 hold → f22295 resume；f31576 hold 后 trace 内无对应 resume。
- 但大部分车辆 paused 时段**没有未决 hold**：例如 f14400-15300 与 f18000-18900 两段 MTNK 全程 paused（44/44 采样），现金区间分别为 318-726 与 12-642；endgame f33713-34245 之间 paused/building 以约 30-100 帧粒度来回翻转，现金在 3-30 反复触底。**这些翻转与"引擎在现金耗尽时自动停付、收入进账后自动续建"的表现一致，但本 trace 无法区分引擎自动暂停与 Iron 手动暂停**——只能确定 Iron 额外发出了 41 条手动 hold。
- 对照窗口 f4322-f5604：车辆行 63/63 采样连续 building、现金 2636-3682，期间 MTNK 从 prog 1 到完成（f5604 交付）。**现金不断粮时产线不停**。f27000-27900 的 100%-paused 桶现金同样触底（该窗口 cash 样本低至 12）。

### 单位交付延迟（注意：同型号 FIFO 配对不可证）

出厂用"该型号新 id 首次出现"计量，**同型号多份在造时无法证明哪份订单对应哪次交付**，以下只给"无干扰近似基线"与"受阻窗口"两端：

- 近似基线（现金充裕、无暂停窗口）：GGI 226-229 帧，E1 119-310，ADOG 62-123，MTNK 在 f4322-f5604 连续 building 窗口约 1282 帧。
- 受阻窗口：f6300-9900 车辆行 paused 占比 81-90%；f13632 至 f22377 之间 MTNK 交付间隔 8745 帧；f30000 后交付间隔回到 840-4235。**交付缓慢与 paused 占比、现金触底高度相关，但不能全部归因于手动 hold。**

### 终局未完成订单（不下 FIFO 结论）

f30134-f34580 之间有 8 条 MTNK、1 条 JUMPJET、1 条 ORCA、1 条 GGI 的 produce 回执 `executed`，而对应新车出厂稀少。但同窗口车辆行大部分时间在 building（228 采样中 179 building），**且终局 f34720 截断时正有一条 MTNK prog=1 在造**。"executed"按桥语义是入队/分派确认而非建造完成（见 native/PRODUCTION.md），后期灰熊也确有交付（u96 f31455 前可见、f32530/f33090 等新车出现）。**这只能证明"订单确认 ≠ 交付"，不能证明这些订单永远无法完成。**

## 收入与矿脉（仅观测）

- 矿车构成：终局存活 8 辆 CMIN；其中至少 5 辆的出现帧与矿厂放置帧吻合（矿厂附送），produce 下单的 CMIN 仅 3 条（f3438/f8569/f10875）。u58 一辆在 f27392 后永久消失。具体"第几辆属于哪座矿厂"不一一绑定。
- 矿脉：可见范围 kind=5 矿格从峰值 280（f8238）降至 48（f34720）；彩矿格 32 → f24734 起为 0。视野受限，该计数只是已探区域。
- 现金流：f8900-10500 现金连续低于 153；多个窗口触底 0-30。毛收入/净收入**未标定**（正向现金流求和受暂停与花费时点污染，本文不引用数值）。
- 建筑车道 idle 段长：f14400-15300、f18900-20700、f24300-25200 等桶建筑行 100% none（无在造建筑），与扩张/补重工厂机会成本相关，但因果不定。

## 外部资料的准确适用范围

### ra2.com《细谈盟军牛与苏军牛的区别》(2022-02)

可引用事实：盟军牛一车金矿 500/宝石 1000、苏牛翻倍，造价同 1400；无手动倒矿时盟军牛因倒矿频繁而效率偏低；多矿车少矿厂时会"乱交矿"降效。该文是玩家经验文，未区分版本与速度细节；本局双方皆盟军牛，苏牛对比不适用。

### bilibili 红警经济学（亲民版 cv38426410 / 基础版 cv7733814，2024-09）

- 基础版核心：灰熊/狂风生产速度 = 价格×1.5，单重工连续出灰熊约需 1.6 牛（只算坦克线）；每多一座同类工厂 +25% 速度（与 rulesmd `MultipleFactory=0.8` 时间折扣互为近似倒数，方向一致）；单位有重工数上限（犀牛/灰熊 10 重、幻影 9 重）。
- 亲民版口径含全部开销：尤复盟军单基地出灰熊 4 牛一重、5 牛两重（实测值 4 / 4.4）；非矿柱群图需按下一阶高估牛数。
- **版本/速度适用性**：作者声明公式基于"原版以及尤复版本普速"，并以 4 速（30fps）为官方标准、5 速（55fps）为平台习惯；在 5 速下存在"犀牛七重八重同速"等帧取整塌缩，卡顿下帧率不稳，公式仅供参考。本 arena 的帧计费同理：比值类结论（几牛养几重）与速度无关，**但任何"每分钟"换算必须使用本局实际的 engineFps=60，不能套用文章默认速度**。
- 其余额法（现金高出维持线 2000-3000 才可花）与 Iron 的 savingsGoal 思路同向；Iron 的实现差异在于**冻结在造行**（41 条 hold），文章只讨论"买不买"，不讨论"停不停在造行"。

## 可防守的结论（按置信度排序）

1. 本局无结果，一切归因限于过程证据。
2. 产线停顿与现金触底强相关；现金充裕窗口产线连续。Iron 还叠加了 41 条手动 hold（含 2724 帧未恢复段），手动与自动暂停的贡献比例无法从 trace 分离。
3. 全程单重工；按亲民版口径 6 牛已够两重，Iron f10000 起有 6+ 牛但从未加第二座 GAWEAP——这是事实层级的产能天花板（不证明加二重一定正确）。
4. 4 井全夺、2 井永久损失（原因不可分辨）、2 井持有到终局。
5. 矿脉在已探区域接近枯竭（彩矿 f24734 归零），后期无矿区迁移的观测证据。
6. 敌方规模/损失一律不可从 enemies 计数推断（fog + GAGAP）。
7. 订单语义：`executed` ≠ 交付；同型号 FIFO 配对不可证。
8. manifest/trace 的 `maxOrdersPerStep` 字段矛盾（128 vs 1），且实际每步回执可达 9-14 条；真实限额需专项实验。

## 复现

```powershell
$arena = '.\dotnet\Arena\bin\Release\net8.0\RaArena.exe'
& $arena trace summary runs/yr-brutal-vs-iron-dune-01 --json
& $arena trace query runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl --kind produce --chosen
& $arena trace show runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl --step 700 --context 2
```
