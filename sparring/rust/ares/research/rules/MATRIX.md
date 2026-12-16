# P0 有序交换矩阵

从 RA Arena 根目录运行。P0 读取本机完整单层 INI，写入新的本机目录。默认保留同名输出，复跑需换目录。旧工具入口及原 pairs.csv 保留。

```
python -B sparring/rust/ares/research/rules/rules_model.py legacy-primary ini/rulesmd.ini --pair HTNK MTNK
python -B sparring/rust/ares/research/rules/rules_model.py matrix --ini ini/rulesmd.ini --out runtime/ares/rules/p0-repeat
python -B sparring/rust/ares/research/rules/audit_matrix.py runtime/ares/rules/p0-repeat
python -B -m unittest discover -s sparring/rust/ares/research/rules
```

## 范围和实测

原版三项结果共同绑定 rulesmd.ini 的 SHA-256，3d341ef8a13a4b5ab24af2eef48ac94931ac2bb87d950fe3330a07e2d25672ef。所有组合含自身和反向。登记全表 559×559，人数不是实际可购买数。国家按 Owner、TechLevel 非负、RequiredHouses 和 ForbiddenHouses 的旧筛法复现；未过滤科技链、扩展模式、间谍解锁、船厂、地图、水域或裁判候选。尤其尤里的跨阵营隐藏科技不可直接排进队列。

|范围|组合数|旧 Primary 双向资金比|当前双向名义资金比|新增|剔除|有至少一个旧 / 新比值的发起类型|
|---|---:|---:|---:|---:|---:|---:|
|全登记|312481|5164|3327|272|2109|75 / 73|
|十国非建筑并集|5476|1653|968|92|777|42 / 41|
|Americans、Alliance、French 各 28×74|2072|625|371|46|300|16 / 16|
|Germans 29×74|2146|665|400|48|313|17 / 17|
|British 29×74|2146|667|401|47|313|17 / 17|
|Africans、Confederation 各 27×74|1998|571|351|18|238|14 / 15|
|Arabs 27×74|1998|609|377|19|251|15 / 16|
|Russians 27×74|1998|611|380|20|251|15 / 16|
|YuriCountry 22×74|1628|383|228|25|180|10 / 9|

十国非建筑双向比值覆盖从 30.19% 降到 17.68%。其余 4508 对中 1995 对至少一方无槽或在代表状态受限且没有其他特殊机制，2513 对需另计机制。被撤下的 777 对中，372 对仅单向普通，154 对双向均被门槛排除，92 对受限与特殊并存，66 对遇阶段，48 对遇子实体且另一向受限。保留完整分类和余项。新增 92 对包括 29 对发起方 SREF 和 16 对 BRUTE。全登记的 309154 个空比值拆成 275416 个封闭或无槽、26342 个条件、6672 个未定义或缺资料、724 个普通双向但无正价分母等。空值禁止视为零，尤其不能按此统计评价某阵营强弱。

尤里自身 22×22 中有 53 个名义比值。对并集的 74 种目标，YURI、PTROOP、YURIPR、MIND 各有 45 个满足初始控制条件，29 个被阻断；YTNK 70 个阶段分支；BSUB 12 个水面或水下普通、54 个陆地子实体、8 个空中受限。YAPSYT 和 YAGGUN 属于建筑，另查完整矩阵。

## 数据契约

- matrix.csv 每个有序组合一行。a 与 b 各自有 mode、slot、reason、cycle_hp。普通对普通才从实际槽复用旧 exchange 计算同步首击到首次击毁时两边损失。ratio_b_over_a 是 b 的 HP 折算资产损失除以 a 的相同损失。legacy_primary_ratio 是独立保留的旧值。普通只表示预设同帧满足射程、静止、正面无遮挡、满血、全电、现有目标可见、无援军，且忽略弹道延迟和修理的局部近似。阶段只给当前周期，不能长期外推。一次性或条件动作无直接交换比。
- mechanisms.json 按 ID 给可查槽、状态、基础属性、证据、专项分支和缺口。effects 以槽引用的 ID 连接对甲向量、弹体适用域、分光引用及非普通标记。variants 对 69 种有变体的对象做 108 条附加分支，每条含全部 559 个目标，按 mode|slot|reason 分组，共 60372 次方向判定。FV 以 IFVMode+1 找槽，仅表达已上车后的射击渠道。乘客名单按模式映射，尚需容量和登车许可。SREF 的 Weapon1 与精英槽分开。YAGGUN、YTNK 在阶段 i 取 Weapon(2i+1) 或高飞时 Weapon(2i+2)。阈值由阶段状态决定，不从下令帧猜。
- coverage.json 含 all_ids、candidate_units、countries；各国有 vs_all_candidates 和 within。modes 是方向状态，na 是双向比值空缺互斥分类，retired 是因新分支撤下的旧数值。一个目标是否可受影响必须按方向查。
- Python 接口 Model(raw).evaluate(a,b,State(...)) 可明确传海面 water、潜航 submerged、陆地 land、高空 air，另有乘客、部署、距离、控制容量、铁幕替代门 protected、目标销售/建造、供电、已有寄生等。默认用登记类别及 Naval、Underwater、HoverAttack、BalloonHover 推测，未辨识悬停高度、滩涂、桥下、弹道、掩体和可视检测。缺少射程上下文不代表实际可行动。

## 规则依据与验收

槽选择参考 [VERA20K 普通对象选择链](../../../../../third_party/vera20k/src/sim/combat/combat_weapon.rs#L846) 和 [对水门槛](../../../../../third_party/vera20k/src/sim/combat/combat_weapon.rs#L718)，随后对甲、免疫、子实体分流。保留精确 section 名，只对缺失的弹体引用查唯一忽略大小写候选，并在 aliases 留痕，原版修正 Invisiblelow 对 InvisibleLow。该步骤没有复刻注册顺序和 CRC。此处未模拟整个 GetFireError，不保证合法订单。混乱、时间、部署能力、城市驻军及乘员等另读专项；仍可能低估零散伤害或高估巡航火力。

* V3、DRED、BSUB 读 General、CombatDamage、Spawns 和每个子实体。普通/精英中心原始值分别 200/400、300/600、200/250。CARRIER 三个 HORNET 与 DEST 对潜的一个 ASW 按各自子机槽记录，原版单机 Ammo=1。不得将母体触发数字或碰撞槽算入普通射击。详见 [V3 条件与反例](V3.md)。
* [控制和过载](INTERACTIONS.md) 独立于 HP。control_ledger 以控制时间占比计算临时单边资产服务差，替换时减旧对象，现金变化为零，返还后不留永久价值。击毁控制者、断电塔和受控单位卖出不能累加重复收益。
* [寄生和运输](CARRIER.md) 的 DRON 解除分支不能套在 SQD。SQD 对 DLPH 走 Secondary，对普通 DEST 尝试附着；已安装进地堡、已感染、非适用宿主和保护状态另计。原版海军宿主是否位于 WaterSet 需看具体地格。
* [人类技巧核验](TECHNIQUES.md) 单列来源和实测。合成单测验证四种表面、序号、乘客、阶段、现金空缺、免疫、控制、归还、子实体、寄生、覆盖与防覆盖写入。真实观测和原生用例按专项说明，不把覆盖统计视作实战准确率。
