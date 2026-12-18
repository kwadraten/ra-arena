# Ares 原版规则交换模型

新版先读 [P0 有序主矩阵与国家拆分](MATRIX.md)、[P1 条件渠道和玩家线索验证](TECHNIQUES.md)、[P2 资产、服务和间谍经济](SERVICES.md)及 [V3 同预算替代与防空边际](V3.md)。全登记的 559×559 组合与 74×74 十国非建筑候选均有旧值和条件化分类。主矩阵覆盖只表示逐项判定，不等于每个组合都有可靠交换比。

以下为兼容保留的旧 Primary 模型。另可在旧命令的脚本名后加 `legacy-primary` 明确选择旧版。

另见[地图与十国开局对照](ATLAS.md)、[占地、地面阻挡与遮挡](SPATIAL.md)。

[建筑顺序、科技建筑、出售概率与免疫](BUILDINGS.md) 说明情景对照与证据边界。索引 schema 2 新增 immunities 和 damage_channels，请重新生成旧索引。明确免疫的直接伤害记零，击杀时间留空。

另见[动态经济与原生对照](ECONOMY.md)、[速度、部署、移动攻击](MOBILITY.md)、[碾压与心灵控制](INTERACTIONS.md)及[实局曲线复验](../verification/README.md)。这些工具均可单独运行，原生样本只用于复验。

仅处理 RA Arena 虚构游戏的静态数值。唯一输入为本地原版 rulesmd.ini，不读取玩家资料、对局、其他陪练或手调优先级。Python 标准库工具离线运行，不进入 Cargo 构建图。原版字段可查并不表示所有字段已经有数学解释。

## 复现

从仓库根目录执行。所有导出物仅保存在本机，JSON 内含原版数据，禁止提交或分发。重复执行会覆盖指定输出。

```powershell
python -B -m unittest discover -s sparring/rust/ares/research/rules -v
python -B sparring/rust/ares/research/rules/rules_model.py ini/rulesmd.ini --pair HTNK MTNK
python -B sparring/rust/ares/research/rules/rules_model.py legacy-primary ini/rulesmd.ini --index runtime/ares/rules/legacy-index.json --matrix runtime/ares/rules/legacy-pairs.csv
python -B sparring/rust/ares/research/rules/rules_model.py ini/rulesmd.ini --pair MTNK HTNK --a-slot ElitePrimary --b-slot Primary
```

不指定输出时只显示摘要和可选配对。索引生成按文件大小、登记数和国家数增长。矩阵按有序对逐行输出，时间和磁盘为 O(N²)。输入上限为 8 MiB、256 个国家和 4096 个登记项。只读受信任的 UTF-8 规则文件。

## 规则字段和国家

- `attributes` 保存每节的有序三元组（行号、原键名、去分号注释后的值），包括空值、重复赋值和非经济字段。分析视图忽略键名大小写，同节重复键最后一次生效。节名严格区分大小写，避免把 [VIRUS] 与 [Virus] 合并。缺失引用保留未知。原版第 2508、2509 行非标准赋值只记录行号，第 24431 行重复 Report 有两条来源记录。
- `country_ids` 包含全部国家登记。对 Multiplay 开启的国家逐一求静态候选集。实体需有非负 TechLevel，Owner 包含本国，RequiredHouses 为空或包含本国，ForbiddenHouses 不包含本国。缺失关键输入返回 unknown。这里只讨论初始本国科技的粗筛，未考虑建造厂来源、占领、科技前置、生产队列、场景覆盖和特殊解锁。实际生产资格由引擎确认。
- `entities` 保存原始登记与类型、HP、价格、名义队列占用、每资金 HP、每国筛选结果和槽位。相同 ID 只计算一次，保留每个登记位置。本版十国没有启用注释中的国家价格修正，故按 ID 共享数值矩阵。对任意国家 A、B 在矩阵两端分别按静态候选集筛选即可。自定义国家倍率需重新建模。
- `profiles` 分解普通、副、精英、驻军及编号槽位，按原版第 26380 行附近的 11 类 Armor 顺序解释 Verses。默认只评估 Primary。可指定已登记的显式槽位。ElitePrimary 仅替换数值槽，未模拟升星附加属性、自动选槽或乘员状态。

## 可检验的数值假设

对游戏对象 i 定义生命 H、资金 C、基础建造队列分钟 Q。Q = C × General.BuildSpeed × BuildTimeMultiplier / 1000，个体倍率未写时取 1。这个名义时间衡量单工厂条件下的生产机会成本，未使用实际帧数。并行工厂、免费随附单位、电力、矿车往返、维修、残值和可逆部署都需要引擎事件才能算实际经济变化。

假定双方同时处于可交互状态，位置固定、满血、同一帧首次生效。用游戏字段得到单周期 HP 变化 d(i,j) = Damage × Burst × Verses[Armor(j)]。把同周期事件视为同时生效，忽略伤害取整、动画、飞行、范围、弹药、地形、目标合法性、移动和其他对象。单向 first_hp = min(d,Hj)，first_credits = first_hp × Cj / Hj。后者除以 Ci 可比较单位资金带来的名义影响，即使对方为被动建筑也能单独报告。

双向均可计算时，耗尽对方 HP 的名义时刻为 T(i,j) = (ceil(Hj/d) − 1) × ROF。按 t = min(T(a,b), T(b,a)) 截止，同时刻事件一起计入。此时对象 j 的损失比例为 f(j) = min(1, d(i,j) × (1 + floor(t / ROF(i))) / Hj)。分别计算以下三个独立维度。

| 输出 | 对象 i 损失 | 含义 |
|---|---|---|
| hp | f(i) × Hi | 消耗生命 |
| credits | f(i) × Ci | 按剩余 HP 线性折算的资产损耗 |
| queue_minutes | f(i) × Qi | 按比例折算的队列损耗 |

各维 `b_over_a` 为 B 损失除以 A 损失，`net_for_a` 为 B 损失减 A 损失。保留向量，不用人工权重折成单分。分母为零或不可求时输出 JSON null / CSV 空值。另列 `replacement_credits`，仅在对象完全损失时计全额重购成本，幸存对象计 0。两种资金口径不能相加，也不能直接解释成银行余额变化。

例如 HTNK 对 MTNK，模型给出 HP 损失 260 对 300，资产损耗 585 对 700，折算队列 0.53235 对 0.735，重购支出 0 对 700。对应交换比分别约 1.154、1.197、1.381。可见只比较 HP 会遗漏价格和生产时间差异。此例是离线推导，未实测引擎结果。

## 覆盖与缺口

本地输入 SHA-256 为 `3d341ef8a13a4b5ab24af2eef48ac94931ac2bb87d950fe3330a07e2d25672ef`。

| 项目 | 输出 |
|---|---|
| 节与属性赋值 | 1478 节，23390 条 |
| 国家 | 14 条，10 个可选 |
| 步兵 / 载具 / 飞机 / 建筑 | 65 / 80 / 12 / 403 条 |
| 按 ID 去重 | 559 个，NAPSYA 登记两次 |
| 缺节 | YDUM、APACHE、CASYDN01、CATIME、CALA02、CALOND02 |
| 正生命 / 有价格含零 / 正价格且正生命 | 552 / 219 / 192 |
| 槽位引用代码 / 可生成数值向量 | 201 / 156 |
| 全部有序对（含自身） | 312481 |
| 默认槽单向 HP / 资金 | 42522 / 17282 |
| 默认槽双向 HP / 资金 / 队列可求比值 | 6324 / 5164 / 5164 |

缺少槽位或数值、零系数、伪装、寄生、心控、时空效果、一次性事件等返回状态原因。不会将特殊行为的占位数值当成常规收益，也不会给没有价格的建筑强行赋零价。其他特殊机制仍可能产生假阳性。双向数值稀疏，禁止将空白当零或作为淘汰技能的依据。

下一步由单独的引擎对照场景记录合法槽位、HP、实际资金、占用队列帧数、控制权、附带对象与恢复情况。对未知机制分层统计覆盖率与误差。应用到 Ares 之前必须按生效规则、地图、开局参数和引擎版本校验，保留未验证状态。
